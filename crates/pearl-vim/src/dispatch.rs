//! The dispatcher: one key becomes one outcome. The wrapper that watches for
//! `.` changes, the two-key sequences, and the table of host commands all meet
//! here; the verbs themselves are in [`super::edit`] and [`super::query`].
use crate::motion::Motion;
use crate::query::parse_pair;
use crate::text::{hold_on_line, pair_for};
use crate::*;

impl Vim {
    /// Answer one key. The wrapper watches what the key did to the buffer so
    /// `.` can play back the last change; keys arriving from a replay answer
    /// through `handle_one` below and never become a change of their own.
    pub fn handle(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        self.remember_visual(buffer);
        let nested = self.repeating || self.depth > 0;
        let direct = nested
            || self.query.is_some()
            // A `.` in Normal manages `last_change` itself; in Insert it is a
            // full stop like any other letter.
            || (self.mode == Mode::Normal
                && !key.ctrl
                && !key.alt
                && key.code == Code::Char('.'));
        let before_rev = buffer.revision();
        let from_insert = matches!(self.mode, Mode::Insert | Mode::Replace);
        let extent = if !direct && matches!(map.on(key), Some(Command::Yank | Command::PasteBefore))
        {
            self.put_extent(buffer)
        } else {
            None
        };
        // A top-level key belongs to one undo step: its own command in
        // Normal or Visual, or the Insert/Replace session it started. A
        // replay stays inside the group of the key that asked for it.
        let already_open = self.session_open;
        let was_insert_once = self.insert_once;
        if !nested && !already_open {
            buffer.begin_group();
        }
        let outcome = self.handle_one(key, buffer, map);
        // `C-o` in Insert: the Normal command that just ran is finished when
        // no sequence or count is still waiting; go back to writing. The key
        // that pressed C-o itself only enters the one-shot Normal state.
        if self.insert_once && was_insert_once {
            if key.code == Code::Escape {
                self.insert_once = false;
            } else if self.mode == Mode::Insert {
                self.insert_once = false;
            } else if self.pending.is_none() && self.count == 0 {
                self.mode = Mode::Insert;
                self.insert_once = false;
            }
        }
        if !nested {
            let after_typing = matches!(self.mode, Mode::Insert | Mode::Replace)
                || matches!(self.pending, Some(Pending::BlockInsert { .. }));
            if after_typing {
                self.session_open = true;
            } else {
                self.session_open = false;
                buffer.end_group();
            }
        }
        if !direct {
            self.track(key, before_rev, from_insert, buffer, map, &outcome);
            if extent.is_some() && self.mode == Mode::Normal && buffer.revision() != before_rev {
                self.last_put = extent;
            }
        }
        // The bar in Insert may stand after the last word. A block covers a
        // character, so in Normal a motion that reached a break or the end of
        // the draft is brought back onto the last character of its line.
        if self.mode == Mode::Normal {
            let held = hold_on_line(buffer.text(), buffer.caret());
            if held != buffer.caret() {
                let mark = buffer.mark();
                buffer.set_caret(held);
                if let Some(mark) = mark {
                    buffer.set_mark(mark);
                }
            }
        }
        outcome
    }
    /// Decide whether a key belongs to the change being typed and commit the
    /// change when it is finished: a completed command in Normal, or the
    /// escape that leaves Insert. A motion, a host command, an undo and a
    /// stray find leave the last change alone.
    pub(crate) fn track(
        &mut self,
        key: Key,
        before_rev: u64,
        from_insert: bool,
        buffer: &Buffer,
        map: &KeyMap,
        outcome: &Outcome,
    ) {
        if matches!(outcome, Outcome::Host(_))
            || matches!(map.on(key), Some(Command::Undo | Command::Redo))
        {
            self.change.clear();
            return;
        }
        // A draft can start in Insert without a recorded mode key. Replay
        // its edits in Insert too, or Ctrl-v would start a rectangle.
        if from_insert && self.mode == Mode::Insert {
            if map.on(key) == Some(Command::CopySelection) {
                return;
            }
            if self.change.is_empty() {
                if buffer.revision() == before_rev {
                    return;
                }
                self.change.push(Key::ch('i'));
            }
        }
        self.change.push(key);
        if from_insert {
            if self.mode == Mode::Normal {
                // The escape that leaves Insert or Replace finishes the
                // change only when something was written; a bare escape
                // changes nothing.
                if self.change.len() > 1 {
                    self.commit(buffer.caret());
                } else {
                    self.change.clear();
                }
            }
            return;
        }
        if matches!(self.mode, Mode::Insert | Mode::Replace) {
            return;
        }
        // A number or a prefix is only the beginning of a command.
        if self.pending.is_some() || self.count > 0 {
            return;
        }
        if buffer.revision() != before_rev {
            self.commit(buffer.caret());
        } else {
            self.change.clear();
        }
    }
    /// Keep the keys just tracked as the change `.` will repeat.
    pub(crate) fn commit(&mut self, at: usize) {
        if !self.change.is_empty() {
            self.last_put = None;
            self.last_change = std::mem::take(&mut self.change);
            if self.change_at < self.change_marks.len() {
                self.change_marks.truncate(self.change_at);
            }
            self.change_marks.push(at);
            if self.change_marks.len() > 100 {
                self.change_marks.remove(0);
            }
            self.change_at = self.change_marks.len();
        }
    }
    pub(crate) fn handle_one(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        let vertical_key = !key.ctrl
            && !key.alt
            && matches!(
                key.code,
                Code::Up | Code::Down | Code::Char('j' | 'k' | 'g')
            );
        let count_key = !key.ctrl && !key.alt && matches!(key.code, Code::Char('0'..='9'));
        if !vertical_key && !count_key {
            self.desired_col = None;
            self.desired_visual = None;
        }
        if self.substitute_confirm.is_some() {
            return self.confirm_substitute_key(key, buffer);
        }
        if self.query.is_some() {
            return self.query_key(key, buffer);
        }
        // Escape first cancels what the editor itself is half-way through:
        // a pending sequence, a count, or a live Visual mark. Only a bare
        // Escape in Normal reaches the key table and becomes the host's
        // Cancel. Insert handles its own Escape below, leaving the mode.
        if key.code == Code::Escape {
            if let Some(pending) = self.pending.take() {
                if matches!(pending, Pending::BlockInsert { .. }) {
                    self.mode = Mode::Normal;
                }
                self.count = 0;
                return Outcome::Handled;
            }
            if matches!(
                self.mode,
                Mode::Visual | Mode::VisualLine | Mode::VisualBlock
            ) {
                self.mode = Mode::Normal;
                buffer.clear_mark();
                self.leave_lines();
                self.count = 0;
                return Outcome::Handled;
            }
            if self.count > 0 {
                self.count = 0;
                return Outcome::Handled;
            }
        }
        // The `q` that stops a recording is not part of it, and neither is
        // anything typed while a sequence is half-done: those keys are
        // recorded below, in the order they were pressed.
        if self.recording.is_some()
            && self.pending.is_none()
            && self.mode == Mode::Normal
            && key.code == Code::Char('q')
            && !key.ctrl
            && !key.alt
        {
            return self.stop_recording();
        }
        // A replay is not a key the hand pressed: it must not be written into
        // a macro that is being recorded at the same time.
        if !self.repeating {
            if let Some((_, keys)) = self.recording.as_mut() {
                keys.push(key);
            }
        }
        if let Some(pending) = self.pending.take() {
            let outcome = self.resume(pending, key, buffer, map);
            if self.pending.is_none() {
                self.count = 0;
            }
            return outcome;
        }
        if self.mode == Mode::Insert {
            if key.code == Code::Escape {
                if !self.insert_run.is_empty() {
                    self.last_insert = std::mem::take(&mut self.insert_run);
                }
                let end = buffer.caret();
                self.last_insert_pos = Some(end);
                let (line_start, _) = buffer.line_range(end);
                if end > line_start {
                    buffer.left();
                }
                self.mode = Mode::Normal;
                self.insert_completion = None;
                return Outcome::Handled;
            }
            let cycling = key.ctrl && !key.alt && matches!(key.code, Code::Char('n' | 'p'));
            if !cycling {
                self.insert_completion = None;
            }
            if key.ctrl && !key.alt {
                match key.code {
                    Code::Char('n') => return self.complete_insert(false, buffer),
                    Code::Char('p') => return self.complete_insert(true, buffer),
                    Code::Char('y') => return self.insert_line_char(buffer, true),
                    Code::Char('e') => return self.insert_line_char(buffer, false),
                    Code::Char('a') => return self.insert_last_text(buffer),
                    Code::Char('w') => return self.insert_kill_word(buffer),
                    Code::Char('u') => return self.insert_kill_to_start(buffer),
                    Code::Char('t') => return self.insert_indent(buffer, true),
                    Code::Char('d') => return self.insert_indent(buffer, false),
                    Code::Char('o') => {
                        self.mode = Mode::Normal;
                        self.insert_once = true;
                        return Outcome::Handled;
                    }
                    Code::Char('r') => {
                        self.pending = Some(Pending::InsertRegister);
                        return Outcome::Handled;
                    }
                    _ => {}
                }
            }
            if let Some(command) = map.on(key) {
                return self.run(command, buffer, None);
            }
            return match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => {
                    buffer.insert(&c.to_string());
                    self.insert_run.push(c);
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            };
        }
        if self.mode == Mode::Replace {
            return self.replace_key(key, buffer, map);
        }
        self.command(key, buffer, map, None)
    }

    fn count_digit(&mut self, key: Key) -> bool {
        let Code::Char(digit @ '0'..='9') = key.code else {
            return false;
        };
        if key.ctrl || key.alt || (digit == '0' && self.count == 0) {
            return false;
        }
        let value = digit.to_digit(10).unwrap_or(0);
        self.count = self.count.saturating_mul(10).saturating_add(value as usize);
        true
    }
    /// The number typed before a command, and clear it. Nothing typed is one.
    pub(crate) fn take_count(&mut self) -> usize {
        std::mem::take(&mut self.count).max(1)
    }
    /// The key that completes what `"` or a two-key verb started.
    pub(crate) fn resume(
        &mut self,
        pending: Pending,
        key: Key,
        buffer: &mut Buffer,
        map: &KeyMap,
    ) -> Outcome {
        match pending {
            Pending::BlockInsert { mut positions } => match key.code {
                Code::Escape => {
                    self.mode = Mode::Normal;
                    Outcome::Handled
                }
                Code::Char(c) if !key.ctrl && !key.alt => {
                    let piece = c.to_string();
                    for i in 0..positions.len() {
                        let at = positions[i];
                        buffer.set_caret(at);
                        buffer.insert(&piece);
                        positions[i] = at + 1;
                        for (j, pos) in positions.iter_mut().enumerate() {
                            if j != i && *pos > at {
                                *pos += 1;
                            }
                        }
                    }
                    self.pending = Some(Pending::BlockInsert { positions });
                    Outcome::Handled
                }
                _ => {
                    self.pending = Some(Pending::BlockInsert { positions });
                    Outcome::Ignored
                }
            },
            Pending::Prefix {
                key: prefix,
                named,
                multiplier,
            } => self.finish(prefix, named, multiplier, key, buffer),
            Pending::Object { verb, named, inner } => match key.code {
                Code::Char(object) if !key.ctrl && !key.alt => {
                    if verb == 'q' {
                        let _ = named;
                        self.reflow_object(buffer, inner, object)
                    } else {
                        self.take_object(verb, buffer, named, inner, object)
                    }
                }
                _ => Outcome::Ignored,
            },
            Pending::Find { backwards, till } => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => {
                    self.last_find = Some((c, backwards, till));
                    self.find(c, backwards, till, buffer)
                }
                _ => Outcome::Ignored,
            },
            Pending::Mark => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => {
                    self.marks.insert(name, buffer.caret());
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            },
            Pending::Jump { line } => match key.code {
                // A second quote is not a mark name: `''` and `` `` `` go
                // back to the last jump, the way the jump list does.
                Code::Char('\'' | '`') if !key.ctrl && !key.alt => self.jump_older(buffer),
                Code::Char(name) if !key.ctrl && !key.alt => match self.marks.get(&name).copied() {
                    Some(at) => {
                        let at = if line { buffer.line_range(at).0 } else { at };
                        self.push_jump(buffer.caret());
                        buffer.set_caret(at);
                        Outcome::Handled
                    }
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            Pending::Name => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => {
                    self.pending = Some(Pending::Named(name));
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            },
            Pending::Named(name) => self.command(key, buffer, map, Some(name)),
            Pending::Replace => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => self.replace(c, buffer),
                _ => Outcome::Ignored,
            },
            Pending::Record => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => self.record(name),
                _ => Outcome::Ignored,
            },
            Pending::Play => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => self.play(name, buffer),
                _ => Outcome::Ignored,
            },
            Pending::AfterG { verb, named } => match key.code {
                Code::Char('n') if !key.ctrl && !key.alt => {
                    self.take_next_match(verb, buffer, named)
                }
                _ => Outcome::Ignored,
            },
            Pending::InsertRegister => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => self.insert_register(name, buffer),
                _ => Outcome::Ignored,
            },
            Pending::SurroundAdd { named } => match key.code {
                Code::Char(c @ ('i' | 'a')) if !key.ctrl && !key.alt => {
                    self.pending = Some(Pending::SurroundObject {
                        named,
                        inner: c == 'i',
                    });
                    Outcome::Handled
                }
                Code::Char(c) if !key.ctrl && !key.alt => {
                    match self.surround_motion_span(c, buffer) {
                        Some((from, to)) => {
                            self.pending = Some(Pending::SurroundWith { from, to });
                            Outcome::Handled
                        }
                        None => Outcome::Ignored,
                    }
                }
                _ => Outcome::Ignored,
            },
            Pending::SurroundObject { inner, .. } => match key.code {
                Code::Char(object) if !key.ctrl && !key.alt => {
                    match self.surround_object_span(object, inner, buffer) {
                        Some((from, to)) => {
                            self.pending = Some(Pending::SurroundWith { from, to });
                            Outcome::Handled
                        }
                        None => Outcome::Ignored,
                    }
                }
                _ => Outcome::Ignored,
            },
            Pending::SurroundWith { from, to } => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => match pair_for(c) {
                    Some(pair) => self.surround_add(from, to, pair, buffer),
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            Pending::SurroundDelete => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => match pair_for(c) {
                    Some(pair) => self.surround_delete(pair, buffer),
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            Pending::SurroundChangeOld => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => match pair_for(c) {
                    Some(old) => {
                        self.pending = Some(Pending::SurroundChangeNew { old });
                        Outcome::Handled
                    }
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            Pending::SurroundChangeNew { old } => match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => match pair_for(c) {
                    Some(new) => self.surround_change(old, new, buffer),
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            Pending::Ex(mut typed) => match key.code {
                Code::Up => {
                    typed = self.recall_ex(true);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Down => {
                    typed = self.recall_ex(false);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Backspace => {
                    if typed.pop().is_some() {
                        self.ex_history_at = self.ex_history.len();
                        self.pending = Some(Pending::Ex(typed));
                    } else {
                        self.pending = None;
                    }
                    Outcome::Handled
                }
                Code::Enter => self.execute_ex_line(&typed, buffer),
                Code::Char('/') if !key.ctrl && !key.alt => {
                    let spec = match typed.as_str() {
                        "s" => Some((false, None)),
                        "%s" => Some((true, None)),
                        _ => typed
                            .strip_suffix('s')
                            .and_then(parse_pair)
                            .map(|pair| (false, Some(pair))),
                    };
                    let Some((all, lines)) = spec else {
                        return Outcome::Ignored;
                    };
                    self.begin_substitute(all, lines, buffer)
                }
                Code::Char(c @ ('d' | 'y'))
                    if !key.ctrl
                        && !key.alt
                        && (typed.is_empty()
                            || typed == "%"
                            || parse_pair(&typed).is_some()
                            || (typed.chars().all(|x| x.is_ascii_digit())
                                && !typed.is_empty())) =>
                {
                    typed.push(c);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Char(c)
                    if !key.ctrl
                        && !key.alt
                        && typed.len() < 16
                        && (typed.is_empty() || typed.chars().all(|x| x.is_ascii_alphabetic()))
                        && c.is_ascii_alphabetic() =>
                {
                    typed.push(c);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Char('%') if !key.ctrl && !key.alt && typed.is_empty() => {
                    typed.push('%');
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Char('s')
                    if !key.ctrl
                        && !key.alt
                        && (typed.is_empty() || typed == "%" || parse_pair(&typed).is_some()) =>
                {
                    typed.push('s');
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                Code::Char(c @ ('0'..='9' | ','))
                    if !key.ctrl
                        && !key.alt
                        && typed.len() < 12
                        && typed.bytes().all(|b| b.is_ascii_digit() || b == b',')
                        && (c != ',' || (!typed.is_empty() && !typed.contains(','))) =>
                {
                    typed.push(c);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            },
        }
    }
    /// A key that is neither a mode nor the second half of a sequence: `"`
    /// names a register, the operators wait for theirs, then the table.
    /// `named` is the register a leading `"a` chose.
    pub(crate) fn command(
        &mut self,
        key: Key,
        buffer: &mut Buffer,
        map: &KeyMap,
        named: Option<char>,
    ) -> Outcome {
        if self.count_digit(key) {
            self.pending = named.map(Pending::Named);
            return Outcome::Handled;
        }
        // A line mark must still span whole lines when a clipboard key runs.
        if let Some(
            command @ (Command::CopySelection
            | Command::KillSelection
            | Command::Yank
            | Command::PasteBefore),
        ) = map.on(key)
        {
            return self.run(command, buffer, named);
        }
        // `C-v` is vim's block mark. It is caught before the table because
        // the buffer's key map has no name for a rectangle.
        if key.ctrl && !key.alt && key.code == Code::Char('v') {
            return self.toggle_block(buffer);
        }
        // `C-o` and `C-i` walk the jump list. A terminal sends `C-i` as Tab,
        // which is free in Normal; Insert still spends Tab on leaving words.
        if key.ctrl && !key.alt && key.code == Code::Char('o') {
            return self.jump_older(buffer);
        }
        if (key.ctrl && !key.alt && key.code == Code::Char('i'))
            || (!key.ctrl && !key.alt && key.code == Code::Tab)
        {
            return self.jump_newer(buffer);
        }
        // `C-a` and `C-x` add to and take from the number under the caret.
        if key.ctrl && !key.alt && matches!(key.code, Code::Char('a' | 'x')) {
            let amount = self.take_count() as isize;
            let signed = if key.code == Code::Char('x') {
                -amount
            } else {
                amount
            };
            return self.increment(buffer, signed);
        }
        if !key.ctrl && !key.alt {
            if let Code::Char(':') = key.code {
                self.ex_history_at = self.ex_history.len();
                self.pending = Some(Pending::Ex(String::new()));
                return Outcome::Handled;
            }
            if let Code::Char(c @ ('/' | '?')) = key.code {
                self.highlight = true;
                self.query = Some(Query::new(if c == '/' { "/" } else { "?" }, c == '?'));
                self.query_origin = buffer.caret();
                self.history_at = self.history.len();
                return Outcome::Handled;
            }
            if let Code::Char(c @ ('n' | 'N')) = key.code {
                return self.repeat_query(c == 'n', buffer);
            }
            if let Code::Char('"') = key.code {
                self.pending = Some(Pending::Name);
                return Outcome::Handled;
            }
            if let Code::Char('q') = key.code {
                self.pending = Some(Pending::Record);
                return Outcome::Handled;
            }
            if let Code::Char('@') = key.code {
                self.pending = Some(Pending::Play);
                return Outcome::Handled;
            }
            if let Code::Char(c @ ('f' | 'F' | 't' | 'T')) = key.code {
                self.pending = Some(Pending::Find {
                    backwards: matches!(c, 'F' | 'T'),
                    till: matches!(c, 't' | 'T'),
                });
                return Outcome::Handled;
            }
            if let Code::Char('m') = key.code {
                self.pending = Some(Pending::Mark);
                return Outcome::Handled;
            }
            if let Code::Char('`') = key.code {
                self.pending = Some(Pending::Jump { line: false });
                return Outcome::Handled;
            }
            if let Code::Char('\'') = key.code {
                self.pending = Some(Pending::Jump { line: true });
                return Outcome::Handled;
            }
            if let Code::Char(c) = key.code {
                if self.mode == Mode::Visual && matches!(c, 'i' | 'a') {
                    self.pending = Some(Pending::Object {
                        verb: 'v',
                        named,
                        inner: c == 'i',
                    });
                    return Outcome::Handled;
                }
                if self.mode != Mode::Normal && matches!(c, 'U' | 'u' | '~' | 'x') {
                    let verb = if c == 'x' { 'd' } else { c };
                    return if self.mode == Mode::VisualBlock {
                        self.take_block(verb, buffer, named)
                    } else {
                        self.take_line(verb, buffer, named)
                    };
                }
            }
            if let Code::Char(prefix @ ('g' | 'd' | 'c' | 'y' | '>' | '<')) = key.code {
                if self.mode == Mode::VisualBlock && matches!(prefix, 'd' | 'c' | 'y') {
                    return self.take_block(prefix, buffer, named);
                }
                if matches!(prefix, 'd' | 'c' | 'y') && self.mode != Mode::Normal {
                    return self.take_line(prefix, buffer, named);
                }
                if matches!(prefix, '>' | '<') && self.mode != Mode::Normal {
                    return self.shift_lines(prefix, buffer);
                }
                return self.begin_prefix(prefix, named);
            }
        }
        // A line mark puts the anchor and the caret at the ends of the lines,
        // so the caret the human is moving is put back before every motion:
        // `j` from the end of a line is the wrong line.
        if self.mode == Mode::VisualLine {
            if let Some(cursor) = self.cursor {
                buffer.set_caret(cursor);
            }
        }
        if self.mode == Mode::VisualLine && !key.ctrl && !key.alt && key.code == Code::Char('o') {
            if let (Some(cursor), Some(anchor)) = (self.cursor, self.line_anchor) {
                self.cursor = Some(anchor);
                self.line_anchor = Some(cursor);
                self.mark_lines(buffer);
                return Outcome::Handled;
            }
        }
        // Vim's own verbs and motions: `w`, `b` and `e` count words the way
        // vim counts them, not the way the plain field does, and `J`, `r`,
        // `~`, `s`, `D` and `C` are verbs the buffer's vocabulary has no name
        // for. They are answered here, in the style that means them.
        if let Some(outcome) = self.own(key, buffer, named) {
            if self.mode == Mode::VisualLine {
                self.cursor = Some(buffer.caret());
                self.mark_lines(buffer);
            }
            return outcome;
        }
        if let Some(command) = map.on(key) {
            let outcome = if matches!(command, Command::Up | Command::Down)
                && matches!(
                    self.mode,
                    Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock
                ) {
                let times = self.take_count();
                let mut outcome = Outcome::Ignored;
                for _ in 0..times {
                    outcome = self.vertical_move(command == Command::Down, buffer);
                    if matches!(outcome, Outcome::Ignored) {
                        break;
                    }
                }
                outcome
            } else {
                self.run(command, buffer, named)
            };
            if self.mode == Mode::VisualLine
                && !matches!(
                    command,
                    Command::Visual | Command::VisualLine | Command::Normal | Command::Cancel
                )
            {
                self.cursor = Some(buffer.caret());
                self.mark_lines(buffer);
            }
            return outcome;
        }
        Outcome::Ignored
    }
    fn begin_prefix(&mut self, key: char, named: Option<char>) -> Outcome {
        let multiplier = self.take_count();
        self.pending = Some(Pending::Prefix {
            key,
            named,
            multiplier,
        });
        Outcome::Handled
    }

    /// The second key of a sequence.
    pub(crate) fn finish(
        &mut self,
        prefix: char,
        named: Option<char>,
        multiplier: usize,
        key: Key,
        buffer: &mut Buffer,
    ) -> Outcome {
        // 2d3w is six words, not twenty-three. A leading zero is a motion.
        if self.count_digit(key) {
            self.pending = Some(Pending::Prefix {
                key: prefix,
                named,
                multiplier,
            });
            return Outcome::Handled;
        }
        let count = multiplier.saturating_mul(self.take_count());
        if count > 1 {
            self.count = count;
        }
        match (prefix, key.code) {
            ('y', Code::Char('s')) => {
                self.pending = Some(Pending::SurroundAdd { named });
                Outcome::Handled
            }
            ('d', Code::Char('s')) => {
                self.pending = Some(Pending::SurroundDelete);
                Outcome::Handled
            }
            ('c', Code::Char('s')) => {
                self.pending = Some(Pending::SurroundChangeOld);
                Outcome::Handled
            }
            ('g', Code::Char('g')) => {
                self.push_jump(buffer.caret());
                buffer.first();
                Outcome::Handled
            }
            ('g', Code::Char('v')) => self.reselect(buffer),
            ('g', Code::Char('J')) if self.mode == Mode::Normal && !key.ctrl && !key.alt => {
                self.join_raw(buffer)
            }
            ('g', Code::Char('*')) if !key.ctrl && !key.alt => {
                self.search_word(false, false, buffer)
            }
            ('g', Code::Char('#')) if !key.ctrl && !key.alt => {
                self.search_word(true, false, buffer)
            }
            ('g', Code::Char('n')) if !key.ctrl && !key.alt => self.goto_next_match(buffer),
            ('g', Code::Char('i')) if !key.ctrl && !key.alt => {
                let Some(at) = self.last_insert_pos else {
                    return Outcome::Ignored;
                };
                self.push_jump(buffer.caret());
                buffer.set_caret(at.min(buffer.len_chars()));
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            ('g', Code::Char(';')) if !key.ctrl && !key.alt => self.change_jump(false, buffer),
            ('g', Code::Char(',')) if !key.ctrl && !key.alt => self.change_jump(true, buffer),
            ('g', Code::Char('j')) if !key.ctrl && !key.alt => self.display_move(true, buffer),
            ('g', Code::Char('k')) if !key.ctrl && !key.alt => self.display_move(false, buffer),
            ('g', Code::Char('&')) if self.mode == Mode::Normal && !key.ctrl && !key.alt => {
                self.repeat_substitute(true, buffer)
            }
            // `gq`: a reflow operator. The next key is its target -- another
            // `q` for this line, an object, or a motion.
            ('g', Code::Char('q')) => self.begin_prefix('q', named),
            ('q', Code::Char('q')) => self.reflow_lines(buffer),
            ('q', Code::Char(c @ ('i' | 'a'))) => {
                self.pending = Some(Pending::Object {
                    verb: 'q',
                    named,
                    inner: c == 'i',
                });
                Outcome::Handled
            }
            ('q', Code::Char(c)) => {
                let motion = Motion::target(c);
                match motion {
                    Some(motion) => self.reflow_motion(buffer, motion),
                    None => Outcome::Ignored,
                }
            }
            ('g', Code::Char(c @ ('U' | 'u' | '~'))) => {
                // In visual mode `gU` needs no third key: the mark is the
                // target. Otherwise wait for the motion or object to take.
                if self.mode == Mode::VisualBlock {
                    self.take_block(c, buffer, named)
                } else if self.mode != Mode::Normal {
                    self.take_line(c, buffer, named)
                } else {
                    self.begin_prefix(c, named)
                }
            }
            (prefix @ ('d' | 'c' | 'y' | 'U' | 'u' | '~'), Code::Char(c)) if c == prefix => {
                self.take_line(prefix, buffer, named)
            }
            (prefix @ ('>' | '<'), Code::Char(c)) if c == prefix => {
                self.shift_lines(prefix, buffer)
            }
            (verb @ ('d' | 'c' | 'y' | 'U' | 'u' | '~'), Code::Char(c @ ('i' | 'a'))) => {
                self.pending = Some(Pending::Object {
                    verb,
                    named,
                    inner: c == 'i',
                });
                Outcome::Handled
            }
            (verb @ ('d' | 'c' | 'y' | 'U' | 'u' | '~'), Code::Char('g'))
                if !key.ctrl && !key.alt =>
            {
                self.pending = Some(Pending::AfterG { verb, named });
                Outcome::Handled
            }
            (verb @ ('d' | 'c' | 'y' | 'U' | 'u' | '~'), Code::Char(c)) => {
                let motion = Motion::target(c);
                match motion {
                    Some(motion) => self.take_motion(verb, buffer, named, motion),
                    None if self.mode == Mode::Visual => self.take_line(verb, buffer, named),
                    None => Outcome::Ignored,
                }
            }
            _ => Outcome::Ignored,
        }
    }
    /// The keys vim answers that the buffer's vocabulary does not name.
    pub(crate) fn own(
        &mut self,
        key: Key,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Option<Outcome> {
        if key.ctrl || key.alt {
            return None;
        }
        let Code::Char(c) = key.code else {
            return None;
        };
        if self.mode == Mode::VisualBlock {
            match c {
                'I' | 'A' => return Some(self.begin_block_insert(c, buffer)),
                'o' => return Some(self.swap_block_corner(buffer)),
                _ => {}
            }
        }
        if self.mode == Mode::Visual && c == 'o' {
            return Some(self.swap_block_corner(buffer));
        }
        if c == 'G' {
            self.push_jump(buffer.caret());
            return Some(self.run(Command::End, buffer, named));
        }
        if c == '%' {
            return Some(self.jump_pair(buffer));
        }
        if matches!(c, '*' | '#') {
            return Some(self.search_word(c == '#', true, buffer));
        }
        if c == '&' && self.mode == Mode::Normal {
            return Some(self.repeat_substitute(false, buffer));
        }
        let motion = match c {
            'h' | 'l' | '0' | '$' => None, // supplied by the host's table
            _ => Motion::target(c),
        };
        if matches!(c, '{' | '}') && self.mode == Mode::Normal {
            self.push_jump(buffer.caret());
        }
        if let Some(motion) = motion {
            let times = self.take_count();
            // Setting the caret by hand drops a mark, and a motion in visual
            // mode is the mark's other end: it is put back where it was. The
            // mark itself, not the selection: a mark just made has no range
            // yet, and `v` then `w` is what gives it one.
            let mark = buffer.mark();
            let mut at = buffer.caret();
            let chars = buffer.chars_snapshot();
            for _ in 0..times {
                let next = motion.at(&chars, at);
                if next == at {
                    break;
                }
                at = next;
            }
            if self.mode == Mode::Visual && matches!(motion, Motion::WordEnd | Motion::BigWordEnd) {
                at = (at + 1).min(chars.len());
            }
            buffer.set_caret(at);
            if let Some(mark) = mark {
                buffer.set_mark(mark);
            }
            return Some(Outcome::Handled);
        }
        if matches!(c, ';' | ',') {
            return Some(self.repeat_find(c == ';', buffer));
        }
        if c == '.' {
            return Some(self.repeat_change(buffer));
        }
        Some(match c {
            'J' => self.join(buffer),
            '~' => self.toggle_case(buffer),
            's' => self.substitute(buffer, named),
            'D' => self.take_to_line_end(buffer, named, false),
            'C' => self.take_to_line_end(buffer, named, true),
            'r' => {
                self.pending = Some(Pending::Replace);
                Outcome::Handled
            }
            'R' => {
                self.mode = Mode::Replace;
                Outcome::Handled
            }
            _ => return None,
        })
    }
    /// A counted deletion is one cut and one register entry. Other table
    /// commands run once for each repetition.
    pub(crate) fn run(
        &mut self,
        command: Command,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        if matches!(command, Command::Yank | Command::PasteBefore) {
            return self.put(command == Command::PasteBefore, named, buffer);
        }
        let times = self.take_count();
        if self.mode == Mode::Normal && !buffer.has_mark() {
            match command {
                Command::Delete => return self.erase(buffer, named, times, false),
                Command::Backspace => return self.erase(buffer, named, times, true),
                _ => {}
            }
        }
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.run_once(command, buffer, named);
            if matches!(outcome, Outcome::Host(_)) {
                break;
            }
        }
        outcome
    }
    pub(crate) fn run_once(
        &mut self,
        command: Command,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        match command {
            Command::Submit | Command::Leave | Command::ExternalEditor => Outcome::Host(command),
            Command::Cancel => {
                buffer.clear_mark();
                self.leave_lines();
                Outcome::Host(Command::Cancel)
            }
            Command::Normal => {
                self.mode = Mode::Normal;
                buffer.clear_mark();
                self.leave_lines();
                Outcome::Handled
            }
            Command::InsertMode => {
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::Append => {
                buffer.right();
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::InsertLineStart => {
                buffer.line_start();
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::AppendLineEnd => {
                buffer.line_end();
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::OpenBelow => {
                buffer.line_end();
                buffer.break_line();
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::OpenAbove => {
                buffer.line_start();
                buffer.break_line();
                buffer.up();
                self.mode = Mode::Insert;
                Outcome::Handled
            }
            Command::Visual => {
                match self.mode {
                    Mode::Visual => {
                        buffer.clear_mark();
                        self.mode = Mode::Normal;
                    }
                    Mode::VisualLine => {
                        // The mark becomes a run of characters from the line's
                        // start to wherever the caret really is.
                        buffer.clear_mark();
                        self.mode = Mode::Visual;
                        if let Some(cursor) = self.cursor.take() {
                            buffer.set_caret(cursor);
                            buffer.set_mark(cursor);
                        }
                        self.line_anchor = None;
                    }
                    Mode::VisualBlock => {
                        // A block keeps both corners; only its kind changes.
                        self.mode = Mode::Visual;
                    }
                    _ => {
                        buffer.toggle_mark();
                        self.mode = Mode::Visual;
                    }
                }
                Outcome::Handled
            }
            Command::VisualLine => {
                if self.mode == Mode::VisualLine {
                    buffer.clear_mark();
                    self.mode = Mode::Normal;
                    self.leave_lines();
                } else if self.mode == Mode::VisualBlock {
                    let caret = buffer.caret();
                    self.mode = Mode::VisualLine;
                    self.cursor = Some(caret);
                    self.line_anchor = Some(buffer.line_range(caret).0);
                    self.mark_lines(buffer);
                } else {
                    self.mode = Mode::VisualLine;
                    self.cursor = Some(buffer.caret());
                    self.line_anchor = Some(buffer.line_range(buffer.caret()).0);
                    self.mark_lines(buffer);
                }
                Outcome::Handled
            }
            Command::CopySelection | Command::KillSelection => {
                self.clipboard_selection(command, buffer, named)
            }
            Command::KillLine => self.take_line('d', buffer, named),
            Command::CopyLine => self.take_line('y', buffer, named),
            Command::ChangeLine => self.take_line('c', buffer, named),
            other => {
                let before = self.ring.clone();
                let outcome =
                    pearl_text::execute(other, buffer, &mut self.ring).unwrap_or(Outcome::Ignored);
                // A motion's kill (`x`, `dw`) is words the unnamed register
                // keeps, or `p` after `x` would put back the line before it.
                if self.ring != before {
                    self.registers.insert(
                        UNNAMED,
                        Register::Words {
                            text: self.ring.clone(),
                            linewise: false,
                            block: false,
                        },
                    );
                }
                outcome
            }
        }
    }
}
