//! vim --- Normal, Insert and Visual, and the verbs a paragraph is written
//! with, as a state machine.
//!
//! Not the whole of Vim: the text objects are `iw`/`aw`, `ip`/`ap` and the
//! common pairs (`i"`/`a"`, `i(`/`a(`, and the same for `'`, `[` and `{`);
//! tags are not here. `%` hops to the other half of a pair, `*`/`#` search
//! the word under the caret, and `>>`/`<<` indent whole lines. `C-v` marks a
//! rectangle, which a verb takes a column at a time and which `I`/`A` write
//! on every line. `:s/old/new`
//! replaces every match on the current line, `:%s/old/new` in the whole
//! draft. What is here is the shape -- a mode decides what a key means, an
//! operator takes a target, a count repeats it, `.` does the last change
//! again -- because that shape is what a person's hands remember.
//!
//! `q{register}` records the keys that follow into a register and
//! `@{register}` plays them back; `@@` plays the one played last. A replay
//! ends where a command is meant for the host, and a register that plays
//! itself stops instead of running away: a macro that submits a task is a
//! task nobody asked for.
//!
//! A register holds words and says whether they came from whole lines,
//! because the two paste differently: `yy` then `p` opens a line, and `v`
//! then `y` then `p` puts the words in at the caret. `"` names the register a
//! verb writes to or pastes from; the unnamed one is `"`.
//!
//! The tables are the host's to rewrite (`pearl_vim::insert()` and
//! `normal()` are defaults). The keys that *begin* a sequence (`g`, `d`, `c`,
//! `y`, `>`, `<`) are the editor's: a two-key verb cannot be rebound one half
//! at a time, and pretending otherwise would leave a table that lies.

use std::collections::BTreeMap;

use pearl_text::{
    Buffer, Code, Command, Encoding, Key, KeyMap, Outcome, Query, Unreachable, find, find_all,
};

/// The register a verb uses when no `"` named one.
const UNNAMED: char = '"';

/// How deep a replay may nest. A macro that plays itself is a hang, and a
/// stack the human did not ask for; vim reaches this by pressing `@a` inside
/// `@a`, and so do we, once per turn of the recursion.
const REPLAY_LIMIT: usize = 32;

/// What one `>` adds and one `<` takes away.
const SHIFT: &str = "    ";

/// Which set of meanings the keys have.
///
/// Replace is vim's next mode and arrives as a variant here; a host that
/// matches this writes a `_` arm for the modes it does not draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    Normal,
    Insert,
    /// Characters from the anchor to the caret (`v`).
    Visual,
    /// Whole lines from the anchor's line to the caret's (`V`), break and all.
    VisualLine,
    /// A rectangle from the anchor's line and column to the caret's (`C-v`).
    VisualBlock,
}

/// What the surface may draw for a live selection. A block carries rows and
/// columns instead of one span: the editor owns the shape, the host only
/// reads it and paints the lines it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelectionShape {
    None,
    Characters { from: usize, to: usize },
    Lines { from: usize, to: usize },
    Block {
        first_line: usize,
        last_line: usize,
        first_column: usize,
        last_column: usize,
    },
}

/// What `gv` brings back: both ends of the last selection and whether the
/// mark covered whole lines. Characters keep the anchor and the caret apart
/// so a selection that was drawn backwards stays that way; lines keep the
/// line anchor and the caret so a following motion runs from the right line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LastVisual {
    Characters { anchor: usize, caret: usize },
    Lines { anchor: usize, caret: usize },
    Block { anchor: usize, caret: usize },
}

/// What one register holds.
///
/// Vim's registers hold more than words -- a macro is a register too -- so
/// this is an enum and not a `String`, and a new kind of thing arrives as a
/// variant rather than as a second field beside the first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Register {
    /// Words a verb took, and whether they came from whole lines: `p` after
    /// `yy` opens a line of its own, and `p` after a marked run does not.
    Words { text: String, linewise: bool },
    /// Keys a macro recorded (`q{register}`), played by `@{register}` and by
    /// a paste from the same register.
    Keys(Vec<Key>),
}

impl Register {
    /// The words, where the register keeps them. A macro's register holds
    /// no words.
    pub fn text(&self) -> Option<&str> {
        match self {
            Register::Words { text, .. } => Some(text),
            Register::Keys(_) => None,
        }
    }

    /// The keys, where the register keeps them.
    pub fn keys(&self) -> Option<&[Key]> {
        match self {
            Register::Keys(keys) => Some(keys),
            Register::Words { .. } => None,
        }
    }

    /// Whether the words were whole lines, break and all.
    pub fn linewise(&self) -> bool {
        match self {
            Register::Words { linewise, .. } => *linewise,
            Register::Keys(_) => false,
        }
    }
}

/// What a sequence is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    /// `g`, `d`, `c` or `y`, waiting for the key that completes it. `named`
    /// is the register a leading `"a` chose, kept for the second key.
    Prefix { key: char, named: Option<char> },
    /// `f`, `F`, `t` or `T`, waiting for the character to look for.
    Find { backwards: bool, till: bool },
    /// `m`, waiting for the name of the mark to plant.
    Mark,
    /// `` ` `` or `'`, waiting for the mark to jump to.
    Jump { line: bool },
    /// `"`, waiting for the name of the register.
    Name,
    /// `"a`, waiting for the verb to run against that register.
    Named(char),
    /// `q`, waiting for the register a macro is recorded into.
    Record,
    /// `d`/`c`/`y` then `i` or `a`, waiting for the object key. `inner`
    /// says whether the surroundings (a space after a word, the quotes
    /// around a word) are left out.
    Object { verb: char, named: Option<char>, inner: bool },
    /// `I` or `A` over a block: the characters to write on every line, and
    /// the place on each line where the next one goes.
    BlockInsert { positions: Vec<usize> },
    /// `r`'s letter: the key after it is the character to write.
    Replace,
    /// `@`, waiting for the register to play.
    Play,
    /// `:`, waiting for an ex command; the first slash turns `s` or `%s` into
    /// a substitution and opens its two halves.
    Ex(String),
}

/// Vim's state that a buffer does not hold: the mode, the sequence being
/// typed, the registers, and -- while whole lines are marked -- where the
/// caret really is and which line it started on.
///
/// A line mark is drawn by setting the anchor and the caret to the ends of the
/// lines, which is what the surface reads; the caret the human is moving is
/// then at neither of them, so it is kept here and put back before a motion.
#[derive(Debug, Clone)]
pub struct Vim {
    mode: Mode,
    pending: Option<Pending>,
    registers: BTreeMap<char, Register>,
    /// The macro being recorded, and where it goes.
    recording: Option<(char, Vec<Key>)>,
    /// The register played last, for `@@`.
    last_played: Option<char>,
    /// How many replays are running, so a macro that plays itself stops.
    depth: usize,
    /// The number typed before a command, which repeats it. `0` is nothing.
    count: usize,
    /// Where `m{a-z}` left the caret, and the last find for `;` and `,`.
    marks: BTreeMap<char, usize>,
    last_find: Option<(char, bool, bool)>,
    /// The keys of the last change, which `.` plays back. A change is what
    /// wrote to the buffer, not a motion, a host command, or `.` itself.
    last_change: Vec<Key>,
    /// The keys of the change being made: digits waiting for a verb, a prefix
    /// waiting for its target, or an insert session waiting for its escape.
    change: Vec<Key>,
    /// Whether `.` is playing a change back, so a replay is not itself a
    /// change and its keys are not written into a macro being recorded.
    repeating: bool,
    /// The query being typed after `/` or `?`, and the last one `n`/`N` repeat.
    query: Option<Query>,
    last_query: Option<Query>,
    /// Where the caret stood when the query began, to come back to on escape.
    query_origin: usize,
    /// A substitution reaches the caret's line, or the whole draft with `%`.
    substitute_all: bool,
    /// Which half of a substitution the hand is filling in.
    in_replacement: bool,
    /// What `pearl_text::execute` yanks into: the words a motion's kill took,
    /// which no verb of this editor's wrote. It is mirrored into the unnamed
    /// register whenever it changes.
    ring: String,
    cursor: Option<usize>,
    line_anchor: Option<usize>,
    /// The selection `gv` re-enters, refreshed on every key pressed while a
    /// selection is live so an escape or an operator cannot take it first.
    last_visual: Option<LastVisual>,
}

impl Default for Vim {
    fn default() -> Self {
        Self::typing()
    }
}

impl Vim {
    /// A draft that starts in Insert, because the human came here to write a
    /// sentence and not to move around one.
    pub fn typing() -> Self {
        Self {
            mode: Mode::Insert,
            pending: None,
            registers: BTreeMap::new(),
            recording: None,
            last_played: None,
            depth: 0,
            count: 0,
            marks: BTreeMap::new(),
            last_find: None,
            last_change: Vec::new(),
            change: Vec::new(),
            repeating: false,
            query: None,
            last_query: None,
            query_origin: 0,
            substitute_all: false,
            in_replacement: false,
            ring: String::new(),
            cursor: None,
            line_anchor: None,
            last_visual: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The selection a host should draw. A block is rows and columns, not a
    /// single character range, so a host that only knows one range must not
    /// try to paint a rectangle from [`Vim::selection`]-style answers.
    pub fn selection_shape(&self, buffer: &Buffer) -> SelectionShape {
        match self.mode {
            Mode::VisualBlock => block_geometry(buffer).map_or(SelectionShape::None, |g| {
                SelectionShape::Block {
                    first_line: g.0,
                    last_line: g.1,
                    first_column: g.2,
                    last_column: g.3,
                }
            }),
            Mode::VisualLine => self
                .marked_lines(buffer)
                .map_or(SelectionShape::None, |(from, to)| SelectionShape::Lines {
                    from,
                    to,
                }),
            Mode::Visual => match buffer.selection() {
                Some((from, to)) => SelectionShape::Characters { from, to },
                None => SelectionShape::None,
            },
            _ => SelectionShape::None,
        }
    }

    /// Start in a mode, for a host that keeps a draft between screens and
    /// comes back to it where it was left.
    pub fn starting_in(mode: Mode) -> Self {
        Self {
            mode,
            pending: None,
            registers: BTreeMap::new(),
            recording: None,
            last_played: None,
            depth: 0,
            count: 0,
            marks: BTreeMap::new(),
            last_find: None,
            last_change: Vec::new(),
            change: Vec::new(),
            repeating: false,
            query: None,
            last_query: None,
            query_origin: 0,
            substitute_all: false,
            in_replacement: false,
            ring: String::new(),
            cursor: None,
            line_anchor: None,
            last_visual: None,
        }
    }

    /// Whether a macro is being recorded.
    pub fn recording(&self) -> Option<char> {
        self.recording.as_ref().map(|(name, _)| *name)
    }

    /// The key a two-key verb is waiting for, if one is.
    pub fn pending(&self) -> Option<char> {
        match self.pending {
            Some(Pending::Prefix { key, .. }) => Some(key),
            Some(Pending::Object { inner, .. }) => Some(if inner { 'i' } else { 'a' }),
            Some(Pending::Replace) => Some('r'),
            _ => None,
        }
    }

    /// What each register holds, by the character `"` names it with. The
    /// unnamed register is `"`.
    pub fn registers(&self) -> &BTreeMap<char, Register> {
        &self.registers
    }

    /// The query being typed, for a host that wants to draw its prompt.
    pub fn query(&self) -> Option<&Query> {
        self.query.as_ref()
    }

    /// The last confirmed query, for a host showing what `n` repeats.
    pub fn last_query(&self) -> Option<&Query> {
        self.last_query.as_ref()
    }

    /// The table the current mode reads from.
    pub fn map(&self) -> KeyMap {
        match self.mode {
            Mode::Insert => insert(),
            Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock => normal(),
        }
    }

    /// Answer one key. The wrapper watches what the key did to the buffer so
    /// `.` can play back the last change; keys arriving from a replay answer
    /// through `handle_one` below and never become a change of their own.
    pub fn handle(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        self.remember_visual(buffer);
        if self.repeating || self.depth > 0 || self.query.is_some() {
            return self.handle_one(key, buffer, map);
        }
        // A `.` in Normal manages `last_change` itself; in Insert it is a
        // full stop like any other letter.
        if self.mode == Mode::Normal
            && !key.ctrl
            && !key.alt
            && key.code == Code::Char('.')
        {
            return self.handle_one(key, buffer, map);
        }
        let before = buffer.text().to_string();
        let from_insert = self.mode == Mode::Insert;
        let outcome = self.handle_one(key, buffer, map);
        self.track(key, &before, from_insert, buffer, map, &outcome);
        outcome
    }

    /// Decide whether a key belongs to the change being typed and commit the
    /// change when it is finished: a completed command in Normal, or the
    /// escape that leaves Insert. A motion, a host command, an undo and a
    /// stray find leave the last change alone.
    fn track(
        &mut self,
        key: Key,
        before: &str,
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
        self.change.push(key);
        if from_insert {
            if self.mode == Mode::Normal {
                // The escape that leaves Insert finishes the change only
                // when something was written; a bare escape changes nothing.
                if self.change.len() > 1 {
                    self.commit();
                } else {
                    self.change.clear();
                }
            }
            return;
        }
        if self.mode == Mode::Insert {
            return;
        }
        // A number or a prefix is only the beginning of a command.
        if self.pending.is_some() || self.count > 0 {
            return;
        }
        if buffer.text() != before {
            self.commit();
        } else {
            self.change.clear();
        }
    }

    /// Keep the keys just tracked as the change `.` will repeat.
    fn commit(&mut self) {
        if !self.change.is_empty() {
            self.last_change = std::mem::take(&mut self.change);
        }
    }

    fn handle_one(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        if self.query.is_some() {
            return self.query_key(key, buffer);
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
            return self.resume(pending, key, buffer, map);
        }
        if self.mode == Mode::Insert {
            if key.code == Code::Escape {
                self.mode = Mode::Normal;
                return Outcome::Handled;
            }
            if let Some(command) = map.on(key) {
                return self.run(command, buffer, None);
            }
            return match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => {
                    buffer.insert(&c.to_string());
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            };
        }
        if let Code::Char(digit @ '0'..='9') = key.code {
            if !key.ctrl && !key.alt && (digit != '0' || self.count > 0) {
                let value = digit.to_digit(10).unwrap_or(0);
                self.count = self.count.saturating_mul(10).saturating_add(value as usize);
                return Outcome::Handled;
            }
        }
        self.command(key, buffer, map, None)
    }

    /// The number typed before a command, and clear it. Nothing typed is one.
    fn take_count(&mut self) -> usize {
        std::mem::take(&mut self.count).max(1)
    }

    /// `f`, `F`, `t` and `T`: look for a character on this line only. A mark
    /// that was planted is kept, because a find does not end a selection.
    fn find(&mut self, target: char, backwards: bool, till: bool, buffer: &mut Buffer) -> Outcome {
        let caret = buffer.caret();
        let (start, end) = buffer.line_range(caret);
        let chars: Vec<char> = buffer.text().chars().collect();
        let end = if end > start && chars.get(end - 1) == Some(&'\n') {
            end - 1
        } else {
            end
        };
        let found = if backwards {
            (start..caret).rev().find(|&at| chars[at] == target)
        } else {
            (caret + 1..end).find(|&at| chars[at] == target)
        };
        let Some(at) = found else {
            return Outcome::Ignored;
        };
        let to = if till {
            if backwards {
                (at + 1).min(end)
            } else {
                at.saturating_sub(1)
            }
        } else {
            at
        };
        let mark = buffer.mark();
        buffer.set_caret(to);
        if let Some(mark) = mark {
            buffer.set_mark(mark);
        }
        Outcome::Handled
    }

    /// `;` repeats the last find; `,` goes the other way, same nearness.
    fn repeat_find(&mut self, same: bool, buffer: &mut Buffer) -> Outcome {
        let Some((target, backwards, till)) = self.last_find else {
            return Outcome::Ignored;
        };
        let backwards = if same { backwards } else { !backwards };
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.find(target, backwards, till, buffer);
            if matches!(outcome, Outcome::Ignored) {
                break;
            }
        }
        outcome
    }

    /// `:` then `s` or `%s` then `/`: open a substitution. The search half
    /// shows its matches as a plain query does; the replacement half waits
    /// until enter writes it into the chosen stretch.
    fn begin_substitute(&mut self, all: bool, buffer: &mut Buffer) -> Outcome {
        self.query = Some(Query::new_replace(
            if all { ":%s/" } else { ":s/" },
            false,
        ));
        self.query_origin = buffer.caret();
        self.substitute_all = all;
        self.in_replacement = false;
        Outcome::Handled
    }

    /// One key in a substitution. The second slash moves the hand from the
    /// search half to the replacement; enter writes both into the draft.
    fn substitute_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        match key.code {
            Code::Enter => return self.apply_substitute(buffer),
            Code::Escape => return self.cancel_query(buffer),
            Code::Char('/') if !key.ctrl && !key.alt && !self.in_replacement => {
                self.in_replacement = true;
                return Outcome::Handled;
            }
            Code::Backspace => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_replacement {
                    query.pop_replacement();
                } else {
                    query.pop();
                }
            }
            Code::Char(c) if !key.ctrl && !key.alt => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_replacement {
                    query.push_replacement(c);
                } else {
                    query.push(c);
                }
            }
            _ => return Outcome::Ignored,
        }
        if self.in_replacement {
            Outcome::Handled
        } else {
            self.search_query(buffer)
        }
    }

    /// Write the replacement over every match in the caret's line, or over
    /// the whole draft for `:%s`. Matches are found first and rewritten back
    /// to front, so one rewrite cannot move a range still to come. An empty
    /// search writes nothing.
    fn apply_substitute(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.as_ref() else {
            return Outcome::Ignored;
        };
        let needle: Vec<char> = query.text().chars().collect();
        let replacement = query.replacement().unwrap_or("").to_string();
        if needle.is_empty() {
            self.query = None;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let chars: Vec<char> = buffer.text().chars().collect();
        let (start, end) = if self.substitute_all {
            (0, chars.len())
        } else {
            buffer.line_range(buffer.caret())
        };
        let spans = find_all(&chars[start..end], &needle);
        if spans.is_empty() {
            self.query = None;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        for (from, to) in spans.into_iter().rev() {
            buffer.cut(start + from, start + to);
            buffer.set_caret(start + from);
            buffer.insert(&replacement);
        }
        self.query = None;
        buffer.clear_mark();
        Outcome::Handled
    }

    /// One key while a query is live. Letters grow the query, backspace takes
    /// one back, enter keeps the match and escape returns to where the hand
    /// began. Every change re-runs the search from the origin, so a shorter
    /// query finds the same first match a longer one did rather than drifting
    /// forward from wherever the caret had landed.
    fn query_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        if self.query.as_ref().is_some_and(|q| q.replacement().is_some()) {
            return self.substitute_key(key, buffer);
        }
        match key.code {
            Code::Enter => return self.confirm_query(buffer),
            Code::Escape => return self.cancel_query(buffer),
            Code::Backspace => {
                self.query.as_mut().expect("a query is live").pop();
            }
            Code::Char(c) if !key.ctrl && !key.alt => {
                self.query.as_mut().expect("a query is live").push(c);
            }
            _ => return Outcome::Ignored,
        }
        self.search_query(buffer)
    }

    /// Move the caret to the match and mark its range so the host can draw a
    /// highlight. A query with nothing typed leaves the caret where it was:
    /// an empty needle matches nothing.
    fn search_query(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.as_ref() else {
            return Outcome::Ignored;
        };
        if query.is_empty() {
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let chars: Vec<char> = buffer.text().chars().collect();
        let needle: Vec<char> = query.text().chars().collect();
        let Some((from, to)) = find(&chars, &needle, self.query_origin, query.backward()) else {
            buffer.clear_mark();
            return Outcome::Handled;
        };
        buffer.set_caret(from);
        buffer.set_mark(to);
        Outcome::Handled
    }

    fn confirm_query(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.take() else {
            return Outcome::Ignored;
        };
        self.last_query = Some(query);
        buffer.clear_mark();
        Outcome::Handled
    }

    fn cancel_query(&mut self, buffer: &mut Buffer) -> Outcome {
        self.query = None;
        buffer.set_caret(self.query_origin);
        Outcome::Handled
    }

    /// `n` and `N`: repeat the last confirmed query, in the same direction or
    /// the other. The caret is the new origin, so each press walks to the next
    /// match without a query of its own.
    fn repeat_query(&mut self, same: bool, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.last_query.as_ref() else {
            return Outcome::Ignored;
        };
        let backward = if same { query.backward() } else { !query.backward() };
        let text = query.text().to_string();
        let chars: Vec<char> = buffer.text().chars().collect();
        let needle: Vec<char> = text.chars().collect();
        let caret = buffer.caret();
        let from = if backward { caret } else { caret + 1 };
        let Some((start, to)) = find(&chars, &needle, from, backward) else {
            return Outcome::Ignored;
        };
        buffer.set_caret(start);
        buffer.set_mark(to);
        // The match is briefly marked, then lifted: `n` is a motion, not a
        // selection the hand asked for.
        buffer.clear_mark();
        Outcome::Handled
    }

    /// `.`: play back the keys of the last change. A count typed before the
    /// dot takes the place of the one the change was made with, so `2.` after
    /// `3dw` deletes two words and not six. The replay goes through the same
    /// door a hand does, and is marked so its keys are not a new change.
    fn repeat_change(&mut self, buffer: &mut Buffer) -> Outcome {
        if self.last_change.is_empty() {
            return Outcome::Ignored;
        }
        let override_count = if self.count > 0 {
            Some(self.take_count())
        } else {
            self.count = 0;
            None
        };
        let mut keys = self.last_change.clone();
        if override_count.is_some() {
            // The count sits at the front of the keys the change recorded.
            // Drop it so the new one is the only number the replay sees.
            while matches!(
                keys.first().map(|key| key.code),
                Some(Code::Char('0'..='9'))
            ) {
                keys.remove(0);
            }
        }
        self.repeating = true;
        if let Some(count) = override_count {
            self.count = count;
        }
        let outcome = self.replay(&keys, buffer);
        self.repeating = false;
        outcome
    }

    /// The key that completes what `"` or a two-key verb started.
    fn resume(&mut self, pending: Pending, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        match pending {
            Pending::BlockInsert { mut positions } => match key.code {
                Code::Escape => {
                    self.mode = Mode::Normal;
                    Outcome::Handled
                }
                Code::Char(c) if !key.ctrl && !key.alt => {
                    let piece = c.to_string();
                    for at in &mut positions {
                        buffer.set_caret(*at);
                        buffer.insert(&piece);
                        *at += 1;
                    }
                    self.pending = Some(Pending::BlockInsert { positions });
                    Outcome::Handled
                }
                _ => {
                    self.pending = Some(Pending::BlockInsert { positions });
                    Outcome::Ignored
                }
            },
            Pending::Prefix { key: prefix, named } => self.finish(prefix, named, key, buffer),
            Pending::Object { verb, named, inner } => match key.code {
                Code::Char(object) if !key.ctrl && !key.alt => {
                    self.take_object(verb, buffer, named, inner, object)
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
                Code::Char(name) if !key.ctrl && !key.alt => match self.marks.get(&name).copied() {
                    Some(at) => {
                        let at = if line { buffer.line_range(at).0 } else { at };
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
            Pending::Ex(mut typed) => match key.code {
                Code::Char('/') if !key.ctrl && !key.alt => {
                    let all = match typed.as_str() {
                        "s" => false,
                        "%s" => true,
                        _ => return Outcome::Ignored,
                    };
                    self.begin_substitute(all, buffer)
                }
                Code::Char(c) if !key.ctrl && !key.alt && typed.len() < 2 => {
                    typed.push(c);
                    self.pending = Some(Pending::Ex(typed));
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            },
        }
    }

    /// Begin recording into a register. The keys start arriving with the next
    /// one, which is why the `q` that started this was not recorded.
    fn record(&mut self, name: char) -> Outcome {
        self.recording = Some((name, Vec::new()));
        Outcome::Handled
    }

    /// Stop recording and keep what was typed.
    fn stop_recording(&mut self) -> Outcome {
        let Some((name, keys)) = self.recording.take() else {
            return Outcome::Ignored;
        };
        self.registers.insert(name, Register::Keys(keys));
        Outcome::Handled
    }

    /// `@a`: play a register. `@@` plays the one played last.
    fn play(&mut self, name: char, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.play_once(name, buffer);
            if matches!(outcome, Outcome::Host(_)) || matches!(outcome, Outcome::Ignored) {
                break;
            }
        }
        outcome
    }

    fn play_once(&mut self, name: char, buffer: &mut Buffer) -> Outcome {
        let name = if name == '@' {
            match self.last_played {
                Some(last) => last,
                None => return Outcome::Ignored,
            }
        } else {
            name
        };
        let Some(Register::Keys(keys)) = self.registers.get(&name).cloned() else {
            return Outcome::Ignored;
        };
        self.last_played = Some(name);
        self.replay(&keys, buffer)
    }

    /// Feed recorded keys back through the door they came in by. A command
    /// meant for the host ends the replay: a macro that submits a task is a
    /// task nobody asked for.
    fn replay(&mut self, keys: &[Key], buffer: &mut Buffer) -> Outcome {
        if self.depth >= REPLAY_LIMIT {
            return Outcome::Ignored;
        }
        self.depth += 1;
        let mut outcome = Outcome::Ignored;
        for key in keys {
            // A key may change the mode (an insert finishes on escape), and
            // the next key must be read in the table for the mode it is now in.
            let current = self.map();
            outcome = self.handle(*key, buffer, &current);
            if matches!(outcome, Outcome::Host(_)) {
                break;
            }
        }
        self.depth -= 1;
        outcome
    }

    /// A key that is neither a mode nor the second half of a sequence: `"`
    /// names a register, the operators wait for theirs, then the table.
    /// `named` is the register a leading `"a` chose.
    fn command(
        &mut self,
        key: Key,
        buffer: &mut Buffer,
        map: &KeyMap,
        named: Option<char>,
    ) -> Outcome {
        // `C-v` is vim's block mark. It is caught before the table because
        // the buffer's key map has no name for a rectangle.
        if key.ctrl && !key.alt && key.code == Code::Char('v') {
            return self.toggle_block(buffer);
        }
        if !key.ctrl && !key.alt {
            if let Code::Char(':') = key.code {
                self.pending = Some(Pending::Ex(String::new()));
                return Outcome::Handled;
            }
            if let Code::Char(c @ ('/' | '?')) = key.code {
                self.query = Some(Query::new(if c == '/' { "/" } else { "?" }, c == '?'));
                self.query_origin = buffer.caret();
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
                self.pending = Some(Pending::Prefix {
                    key: prefix,
                    named,
                });
                return Outcome::Handled;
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
            let outcome = self.run(command, buffer, named);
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

    /// Refresh what `gv` will bring back, but only while a selection is live.
    /// Called at the top of every key so the last snapshot is the one taken
    /// just before an escape or an operator cleared the mark.
    fn remember_visual(&mut self, buffer: &Buffer) {
        match self.mode {
            Mode::Visual => {
                if let Some(anchor) = buffer.mark() {
                    self.last_visual = Some(LastVisual::Characters {
                        anchor,
                        caret: buffer.caret(),
                    });
                }
            }
            Mode::VisualLine => {
                if let (Some(anchor), Some(caret)) = (self.line_anchor, self.cursor) {
                    self.last_visual = Some(LastVisual::Lines { anchor, caret });
                }
            }
            Mode::VisualBlock => {
                if let Some(anchor) = buffer.mark() {
                    self.last_visual = Some(LastVisual::Block {
                        anchor,
                        caret: buffer.caret(),
                    });
                }
            }
            _ => {}
        }
    }

    /// `gv`: re-enter visual mode over the last selection. Characters put the
    /// anchor and the caret back where they were; lines restore the line
    /// anchor and the caret before re-marking, so a motion still runs from
    /// the line the hand was on.
    fn reselect(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(last) = self.last_visual else {
            return Outcome::Ignored;
        };
        match last {
            LastVisual::Characters { anchor, caret } => {
                self.mode = Mode::Visual;
                // Setting the caret drops a mark, so the mark comes last.
                buffer.set_caret(caret);
                buffer.set_mark(anchor);
            }
            LastVisual::Lines { anchor, caret } => {
                self.mode = Mode::VisualLine;
                self.cursor = Some(caret);
                self.line_anchor = Some(anchor);
                self.mark_lines(buffer);
            }
            LastVisual::Block { anchor, caret } => {
                self.mode = Mode::VisualBlock;
                // The caret comes first: setting it drops a mark, and the
                // block's anchor is planted after it.
                buffer.set_caret(caret);
                buffer.set_mark(anchor);
            }
        }
        Outcome::Handled
    }

    /// `C-v`: mark a rectangle from the caret, or leave block mode when one
    /// is already live. The anchor is a character the same way `v` anchors
    /// one; only the shape a host draws and a verb takes is different.
    fn toggle_block(&mut self, buffer: &mut Buffer) -> Outcome {
        if self.mode == Mode::VisualBlock {
            buffer.clear_mark();
            self.mode = Mode::Normal;
            return Outcome::Handled;
        }
        if self.mode == Mode::Insert {
            return Outcome::Ignored;
        }
        self.mode = Mode::VisualBlock;
        let caret = buffer.caret();
        buffer.set_mark(caret);
        Outcome::Handled
    }

    /// `o` in a block: the anchor and the active corner trade places, so a
    /// motion runs from the other end of the rectangle.
    fn swap_block_corner(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(anchor) = buffer.mark() else {
            return Outcome::Ignored;
        };
        let caret = buffer.caret();
        buffer.set_caret(anchor);
        buffer.set_mark(caret);
        Outcome::Handled
    }

    /// `I` or `A` over a block: collect the words to write, then put the same
    /// string before or after the block on every line when escape arrives.
    fn begin_block_insert(&mut self, which: char, buffer: &mut Buffer) -> Outcome {
        let Some((_, _, first, last)) = block_geometry(buffer) else {
            return Outcome::Ignored;
        };
        let chars: Vec<char> = buffer.text().chars().collect();
        let (first_line, last_line, _, _) = block_geometry(buffer).expect("a block was measured");
        let mut positions = Vec::new();
        for line in (first_line..=last_line).rev() {
            let Some((start, end)) = line_bounds(&chars, line) else {
                continue;
            };
            let column = if which == 'I' { first } else { last + 1 };
            positions.push((start + column).min(end));
        }
        if positions.is_empty() {
            return Outcome::Ignored;
        }
        buffer.clear_mark();
        self.mode = Mode::Insert;
        self.pending = Some(Pending::BlockInsert { positions });
        Outcome::Handled
    }

    /// `d`, `c`, `y` and the case verbs over a rectangle. Columns are taken
    /// from the smallest to the largest one the block covers; lines shorter
    /// than the block simply have nothing to take. The register holds the
    /// rows in draft order, separated by breaks, as a block does.
    fn take_block(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let Some((first_line, last_line, first_col, last_col)) = block_geometry(buffer) else {
            return Outcome::Ignored;
        };
        let mut rows: Vec<String> = Vec::new();
        let mut caret = None;
        if matches!(verb, 'U' | 'u' | '~') {
            for line in (first_line..=last_line).rev() {
                // A case change may change a character's width, so the span
                // for each line is measured again from what is there now.
                let chars: Vec<char> = buffer.text().chars().collect();
                let Some((start, end)) = line_bounds(&chars, line) else {
                    continue;
                };
                let from = (start + first_col).min(end);
                let to = (start + last_col + 1).min(end);
                if from >= to {
                    continue;
                }
                caret = Some(from);
                turn_case_span(buffer, &chars, from, to, verb);
            }
        } else {
            for line in (first_line..=last_line).rev() {
                let Some((start, end)) = line_bounds(&chars, line) else {
                    continue;
                };
                let from = (start + first_col).min(end);
                let to = (start + last_col + 1).min(end);
                if from >= to {
                    continue;
                }
                caret = Some(from);
                let piece = if verb == 'y' {
                    chars[from..to].iter().collect::<String>()
                } else {
                    buffer.cut(from, to)
                };
                rows.push(piece);
            }
        }
        rows.reverse();
        if !matches!(verb, 'U' | 'u' | '~') {
            self.registers.insert(
                named.unwrap_or(UNNAMED),
                Register::Words {
                    text: rows.join("\n"),
                    linewise: false,
                },
            );
        }
        self.mode = if verb == 'c' {
            Mode::Insert
        } else {
            Mode::Normal
        };
        if let Some(at) = caret {
            buffer.set_caret(at);
        }
        Outcome::Handled
    }

    /// The second key of a sequence.
    fn finish(
        &mut self,
        prefix: char,
        named: Option<char>,
        key: Key,
        buffer: &mut Buffer,
    ) -> Outcome {
        // `d3w`: a number between the verb and its target is the verb's own
        // count, so the sequence keeps waiting for the target.
        if let Code::Char(digit @ '0'..='9') = key.code {
            if !key.ctrl && !key.alt {
                let value = digit.to_digit(10).unwrap_or(0);
                self.count = self.count.saturating_mul(10).saturating_add(value as usize);
                self.pending = Some(Pending::Prefix {
                    key: prefix,
                    named,
                });
                return Outcome::Handled;
            }
        }
        match (prefix, key.code) {
            ('g', Code::Char('g')) => {
                buffer.first();
                Outcome::Handled
            }
            ('g', Code::Char('v')) => self.reselect(buffer),
            ('g', Code::Char(c @ ('U' | 'u' | '~'))) => {
                // In visual mode `gU` needs no third key: the mark is the
                // target. Otherwise wait for the motion or object to take.
                if self.mode == Mode::VisualBlock {
                    self.take_block(c, buffer, named)
                } else if self.mode != Mode::Normal {
                    self.take_line(c, buffer, named)
                } else {
                    self.pending = Some(Pending::Prefix { key: c, named });
                    Outcome::Handled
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
            (verb @ ('d' | 'c' | 'y' | 'U' | 'u' | '~'), Code::Char(c)) => {
                let motion = match c {
                    'w' => Some(if verb == 'c' {
                        Motion::ChangeWord
                    } else {
                        Motion::Word
                    }),
                    'b' => Some(Motion::WordBack),
                    'e' => Some(Motion::WordEnd),
                    '$' => Some(Motion::LineEnd),
                    '^' => Some(Motion::FirstNonBlank),
                    '0' => Some(Motion::LineStart),
                    _ => None,
                };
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
    fn own(&mut self, key: Key, buffer: &mut Buffer, named: Option<char>) -> Option<Outcome> {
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
        if c == '%' {
            return Some(self.jump_pair(buffer));
        }
        if matches!(c, '*' | '#') {
            return Some(self.search_word(c == '#', buffer));
        }
        let motion = match c {
            'w' => Some(Motion::Word),
            'b' => Some(Motion::WordBack),
            'e' => Some(Motion::WordEnd),
            '^' => Some(Motion::FirstNonBlank),
            _ => None,
        };
        if let Some(motion) = motion {
            let times = self.take_count();
            // Setting the caret by hand drops a mark, and a motion in visual
            // mode is the mark's other end: it is put back where it was. The
            // mark itself, not the selection: a mark just made has no range
            // yet, and `v` then `w` is what gives it one.
            let mark = buffer.mark();
            let mut at = buffer.caret();
            for _ in 0..times {
                let chars: Vec<char> = buffer.text().chars().collect();
                at = motion.at(&chars, at);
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
            _ => return None,
        })
    }

    /// `r{char}`: write the character under the caret, and as many after it as
    /// the count says, without leaving normal mode.
    fn replace(&mut self, c: char, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let at = buffer.caret();
        let chars: Vec<char> = buffer.text().chars().collect();
        let mut end = at;
        while end < chars.len() && end - at < times && chars[end] != '\n' {
            end += 1;
        }
        if end == at {
            return Outcome::Ignored;
        }
        buffer.cut(at, end);
        buffer.set_caret(at);
        buffer.insert(&c.to_string().repeat(end - at));
        buffer.set_caret(at);
        Outcome::Handled
    }

    /// `s`: take the characters under the caret and start writing in their
    /// place, which is `x` and `i` in one key.
    fn substitute(&mut self, buffer: &mut Buffer, named: Option<char>) -> Outcome {
        let times = self.take_count();
        let at = buffer.caret();
        let end = (at + times).min(buffer.len_chars());
        let text = buffer.cut(at, end);
        buffer.set_caret(at);
        if !text.is_empty() {
            self.registers.insert(
                named.unwrap_or(UNNAMED),
                Register::Words {
                    text,
                    linewise: false,
                },
            );
        }
        self.mode = Mode::Insert;
        Outcome::Handled
    }

    /// `>>` and `<<`: add or take one indent unit from whole lines. In normal
    /// mode a count names that many lines from the caret; a marked range
    /// hands over every line it touches instead. Four spaces are one unit,
    /// and a tab counts as one too when it is taken back.
    fn shift_lines(&mut self, direction: char, buffer: &mut Buffer) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        if chars.is_empty() {
            return Outcome::Ignored;
        }
        let mut starts = if self.mode == Mode::VisualLine {
            let Some((from, to)) = self.marked_lines(buffer) else {
                return Outcome::Ignored;
            };
            self.line_starts(&chars, from, to)
        } else if self.mode == Mode::Visual {
            let caret = self.cursor.unwrap_or_else(|| buffer.caret());
            let anchor = buffer.mark().unwrap_or(caret);
            let (from, to) = (anchor.min(caret), anchor.max(caret));
            self.line_starts(&chars, line_start(&chars, from), line_end(&chars, to))
        } else {
            let count = self.take_count();
            let mut at = line_start(&chars, buffer.caret());
            let mut found = Vec::new();
            for _ in 0..count {
                found.push(at);
                let end = line_end(&chars, at);
                if end >= chars.len() {
                    break;
                }
                at = end + 1;
            }
            found
        };
        if starts.is_empty() {
            return Outcome::Ignored;
        }
        starts.sort_unstable();
        starts.dedup();
        let first = starts[0];
        for &at in starts.iter().rev() {
            if direction == '>' {
                buffer.set_caret(at);
                buffer.insert(SHIFT);
                continue;
            }
            let mut end = at;
            let limit = (at + SHIFT.len()).min(chars.len());
            while end < limit && chars[end] == ' ' {
                end += 1;
            }
            if end == at && chars.get(at) == Some(&'\t') {
                end += 1;
            }
            if end > at {
                buffer.cut(at, end);
            }
        }
        let text = buffer.text().chars().collect::<Vec<_>>();
        let mut at = line_start(&text, first);
        while at < text.len() && matches!(text[at], ' ' | '\t') {
            at += 1;
        }
        buffer.set_caret(at);
        if self.mode != Mode::Normal {
            self.mode = Mode::Normal;
            buffer.clear_mark();
            self.leave_lines();
        }
        Outcome::Handled
    }

    /// Every line that begins inside `from..to`.
    fn line_starts(&self, chars: &[char], from: usize, to: usize) -> Vec<usize> {
        let mut starts = vec![line_start(chars, from)];
        let mut at = line_end(chars, from);
        while at < to {
            let next = (at + 1).min(chars.len());
            if next >= to || next > chars.len() {
                break;
            }
            starts.push(next);
            at = line_end(chars, next);
        }
        starts
    }

    /// `J`: the next line joins this one, its indent gone and one space in its
    /// place, unless this line already ends in a space.
    fn join(&mut self, buffer: &mut Buffer) -> Outcome {
        let (_, to) = buffer.line_range(buffer.caret());
        let chars: Vec<char> = buffer.text().chars().collect();
        if to == 0 || to > chars.len() || chars.get(to - 1) != Some(&'\n') {
            return Outcome::Ignored;
        }
        let mut end = to;
        while end < chars.len() && (chars[end] == ' ' || chars[end] == '\t') {
            end += 1;
        }
        let from = to - 1;
        let space = if from > 0 && chars[from - 1] == ' ' || end >= chars.len() {
            ""
        } else {
            " "
        };
        buffer.cut(from, end);
        buffer.set_caret(from);
        buffer.insert(space);
        buffer.set_caret(from + space.chars().count());
        Outcome::Handled
    }

    /// `~`: the character's case turns over and the caret moves past it.
    fn toggle_case(&mut self, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            let chars: Vec<char> = buffer.text().chars().collect();
            let at = buffer.caret();
            let Some(c) = chars.get(at).copied() else {
                break;
            };
            if c == '\n' {
                break;
            }
            let turned: String = if c.is_uppercase() {
                c.to_lowercase().collect()
            } else {
                c.to_uppercase().collect()
            };
            buffer.cut(at, at + 1);
            buffer.set_caret(at);
            buffer.insert(&turned);
            buffer.set_caret(at + 1);
            outcome = Outcome::Handled;
        }
        outcome
    }

    /// `D` and `C`: the words after the caret go, into the register, and `C`
    /// leaves the mode writing where they were.
    fn take_to_line_end(
        &mut self,
        buffer: &mut Buffer,
        named: Option<char>,
        then: bool,
    ) -> Outcome {
        let text = buffer.kill_to_end();
        if !text.is_empty() {
            self.registers.insert(
                named.unwrap_or(UNNAMED),
                Register::Words {
                    text,
                    linewise: false,
                },
            );
        }
        if then {
            self.mode = Mode::Insert;
        }
        Outcome::Handled
    }

    /// `dw`, `cw`, `yw`, `d$` and the rest: one operator, one motion, and a
    /// count that asks for the motion again.
    fn take_motion(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
        motion: Motion,
    ) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            let chars: Vec<char> = buffer.text().chars().collect();
            let caret = buffer.caret();
            let to = motion.at(&chars, caret);
            let span = (caret.min(to), caret.max(to));
            if span.0 == span.1 {
                break;
            }
            outcome = self.take_span(verb, buffer, named, &chars, span);
            if verb == 'c' {
                break;
            }
        }
        outcome
    }

    /// The words a verb takes, between two boundaries already known. A
    /// motion hands us the caret and its end; a text object hands us the
    /// whole span, neither end depending on which way the caret faced.
    fn take_span(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
        chars: &[char],
        (from, to): (usize, usize),
    ) -> Outcome {
        if from == to {
            return Outcome::Ignored;
        }
        if matches!(verb, 'U' | 'u' | '~') {
            return turn_case_span(buffer, chars, from, to, verb);
        }
        let text = match verb {
            'y' => chars[from..to].iter().collect::<String>(),
            _ => buffer.cut(from, to),
        };
        if verb == 'y' {
            buffer.clear_mark();
        }
        buffer.set_caret(from);
        self.registers.insert(
            named.unwrap_or(UNNAMED),
            Register::Words {
                text,
                linewise: false,
            },
        );
        if verb == 'c' {
            self.mode = Mode::Insert;
        }
        Outcome::Handled
    }

    /// `%`: hop to the other half of the pair the caret is sitting on. A
    /// symbol with no match is left alone. A count is spent rather than
    /// obeyed: vim's count here means a file percentage, which is not a
    /// thing a draft has.
    fn jump_pair(&mut self, buffer: &mut Buffer) -> Outcome {
        let _ = self.take_count();
        let chars: Vec<char> = buffer.text().chars().collect();
        let Some(target) = pair_partner(&chars, buffer.caret()) else {
            return Outcome::Ignored;
        };
        buffer.set_caret(target);
        Outcome::Handled
    }

    /// `*` and `#`: search for the word under the caret, forward or back.
    /// The word becomes the last query, so `n` and `N` carry on from here.
    /// A count asks for that many matches. On a blank the next word is the
    /// one meant, the same word `w` would step onto.
    fn search_word(&mut self, backward: bool, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let chars: Vec<char> = buffer.text().chars().collect();
        let caret = buffer.caret();
        let at = if chars.get(caret).is_some_and(|c| class(*c) != 0) {
            caret
        } else {
            Motion::Word.at(&chars, caret)
        };
        if at >= chars.len() {
            return Outcome::Ignored;
        }
        let Some((from, to)) = word_span(&chars, at, true) else {
            return Outcome::Ignored;
        };
        if from == to {
            return Outcome::Ignored;
        }
        let word: String = chars[from..to].iter().collect();
        let mut query = Query::new(if backward { "?" } else { "/" }, backward);
        for c in word.chars() {
            query.push(c);
        }
        self.last_query = Some(query);
        let needle: Vec<char> = word.chars().collect();
        let mut start = if backward { caret } else { caret + 1 };
        let mut found = None;
        for _ in 0..times {
            let Some((at, _)) = find(&chars, &needle, start, backward) else {
                break;
            };
            found = Some(at);
            start = if backward { at } else { at + 1 };
        }
        let Some(at) = found else {
            return Outcome::Ignored;
        };
        buffer.set_caret(at);
        buffer.clear_mark();
        Outcome::Handled
    }

    /// `i` and `a` after a verb: `iw`/`aw` take the word under the caret
    /// with or without a blank around it; `ip`/`ap` take the paragraph of
    /// non-blank lines, with or without the blank that follows it; a paired
    /// object (`"`, `'`, `(`, `[`, `{`) takes what is inside the pair or the
    /// pair as well. A count repeats the object, so `d2aw` takes two words
    /// and their blanks.
    fn take_object(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
        inner: bool,
        object: char,
    ) -> Outcome {
        let pair = PAIRS.iter().find(|(open, _)| *open == object);
        if object != 'w' && object != 'p' && pair.is_none() {
            return Outcome::Ignored;
        }
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            let chars: Vec<char> = buffer.text().chars().collect();
            let caret = buffer.caret();
            let span = if object == 'w' {
                word_span(&chars, caret, inner)
            } else if object == 'p' {
                paragraph_span(&chars, caret, inner)
            } else {
                let (open, close) = pair.expect("a paired object");
                paired_span(&chars, caret, *open, *close, inner)
            };
            let Some(span) = span else {
                break;
            };
            outcome = self.take_span(verb, buffer, named, &chars, span);
            if matches!(outcome, Outcome::Ignored) || verb == 'c' {
                break;
            }
        }
        outcome
    }

    /// `dd`, `cc`, `yy`: the marked words when one is marked, the line the
    /// caret is on otherwise. One operator, one target, in that order.
    fn take_line(&mut self, verb: char, buffer: &mut Buffer, named: Option<char>) -> Outcome {
        // A count before a line verb takes that many lines, which is what
        // `3dd` means; a marked run is one action and ignores it.
        let times = if self.mode == Mode::Normal {
            self.take_count()
        } else {
            let _ = self.take_count();
            1
        };
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.take_line_once(verb, buffer, named);
            if matches!(outcome, Outcome::Ignored) || self.mode != Mode::Normal {
                break;
            }
        }
        outcome
    }

    fn take_line_once(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        let range = if self.mode == Mode::VisualLine {
            self.marked_lines(buffer)
        } else if self.mode == Mode::Visual {
            // Vim selects the letter under the caret as soon as a mark is
            // made, so a mark that has not moved yet is one letter, not none.
            let caret = self.cursor.unwrap_or_else(|| buffer.caret());
            let anchor = buffer.mark().unwrap_or(caret);
            let (from, to) = (anchor.min(caret), anchor.max(caret));
            let to = if from == to {
                (from + 1).min(buffer.len_chars())
            } else {
                to
            };
            Some((from, to))
        } else {
            buffer.selection()
        }
        .unwrap_or_else(|| {
            let (from, to) = buffer.line_range(buffer.caret());
            let to = if to > from {
                to
            } else {
                (from + 1).min(buffer.len_chars())
            };
            (from, to)
        });
        let (from, to) = range;
        if from == to {
            return Outcome::Ignored;
        }
        // A whole line is what a verb takes when nothing was marked, and
        // what a line mark takes when one was; only a character mark hands
        // over words.
        let linewise = self.mode != Mode::Visual;
        if matches!(verb, 'U' | 'u' | '~') {
            let chars: Vec<char> = buffer.text().chars().collect();
            let outcome = turn_case_span(buffer, &chars, from, to, verb);
            self.mode = Mode::Normal;
            self.leave_lines();
            return outcome;
        }
        let mut text = match verb {
            'y' => buffer
                .text()
                .chars()
                .skip(from)
                .take(to - from)
                .collect::<String>(),
            'd' | 'c' => buffer.cut(from, to),
            _ => return Outcome::Ignored,
        };
        if verb == 'y' {
            buffer.clear_mark();
        }
        self.mode = if verb == 'c' {
            Mode::Insert
        } else {
            Mode::Normal
        };
        self.leave_lines();
        if linewise && !text.ends_with('\n') {
            text.push('\n');
        }
        self.registers.insert(
            named.unwrap_or(UNNAMED),
            Register::Words { text, linewise },
        );
        Outcome::Handled
    }

    /// `x` and `X` put what they erase where `p` can find it: vim's `x` fills
    /// the unnamed register, and a `Delete` handed to the buffer would not.
    fn take_character(&mut self, back: bool, buffer: &mut Buffer) {
        let caret = buffer.caret();
        let (from, to) = if back {
            (caret.saturating_sub(1), caret)
        } else {
            (caret, (caret + 1).min(buffer.len_chars()))
        };
        let text: String = buffer
            .text()
            .chars()
            .skip(from)
            .take(to - from)
            .collect();
        if !text.is_empty() {
            self.registers.insert(
                UNNAMED,
                Register::Words {
                    text,
                    linewise: false,
                },
            );
        }
    }

    /// `p` and `P`: the unnamed register's words, after the caret and before
    /// it. A linewise register opens a line, which on the last line of the
    /// buffer means a break of its own.
    fn put(&mut self, before: bool, named: Option<char>, buffer: &mut Buffer) -> Outcome {
        let name = named.unwrap_or(UNNAMED);
        let (text, linewise) = match self.registers.get(&name).cloned() {
            // Vim plays a macro's register when it is pasted, and so does
            // this: `"ap` and `@a` are the same thing to a hand.
            Some(Register::Keys(_)) => return self.play(name, buffer),
            Some(Register::Words { text, linewise }) => (text, linewise),
            None => return Outcome::Ignored,
        };
        if text.is_empty() {
            return Outcome::Ignored;
        }
        if linewise {
            let (from, to) = buffer.line_range(buffer.caret());
            if before {
                buffer.set_caret(from);
                buffer.insert(&text);
            } else {
                buffer.set_caret(to);
                if to == buffer.len_chars() && !buffer.text().ends_with('\n') {
                    buffer.insert(&format!("\n{text}"));
                } else {
                    buffer.insert(&text);
                }
            }
        } else {
            buffer.insert(&text);
        }
        self.leave_lines();
        Outcome::Handled
    }

    /// Put the anchor and the caret at the ends of the lines they are on, so
    /// that what the surface draws is whole lines and what a verb takes is the
    /// break as well as the words.
    fn mark_lines(&mut self, buffer: &mut Buffer) {
        let Some((from, to)) = self.marked_lines(buffer) else {
            return;
        };
        // The caret is set first: setting it by hand drops a mark, and the
        // mark being planted here is the whole point.
        buffer.set_caret(to);
        buffer.set_mark(from);
    }

    /// The whole lines a line mark covers, from the anchor's line to the
    /// caret's, in either direction, break included.
    fn marked_lines(&self, buffer: &Buffer) -> Option<(usize, usize)> {
        let (cursor, anchor) = (self.cursor?, self.line_anchor?);
        let (anchor_from, anchor_to) = buffer.line_range(anchor);
        let (cursor_from, cursor_to) = buffer.line_range(cursor);
        Some(if anchor_from <= cursor_from {
            (anchor_from, cursor_to)
        } else {
            (cursor_from, anchor_to)
        })
    }

    /// Forget where the line mark's caret was, when the mark is gone.
    fn leave_lines(&mut self) {
        self.cursor = None;
        self.line_anchor = None;
    }

    /// A count repeats the command. It is vim's multiplication arranged the
    /// simple way: `3x` is `x` three times, and `3dd` is `dd` three times,
    /// which is what a count before a whole-line verb means anyway.
    fn run(&mut self, command: Command, buffer: &mut Buffer, named: Option<char>) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.run_once(command, buffer, named);
            if matches!(outcome, Outcome::Host(_)) {
                break;
            }
        }
        outcome
    }

    fn run_once(&mut self, command: Command, buffer: &mut Buffer, named: Option<char>) -> Outcome {
        match command {
            Command::Submit | Command::Leave => Outcome::Host(command),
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
            Command::Delete => {
                self.take_character(false, buffer);
                pearl_text::execute(command, buffer, &mut self.ring).unwrap_or(Outcome::Ignored)
            }
            Command::Backspace => {
                self.take_character(true, buffer);
                pearl_text::execute(command, buffer, &mut self.ring).unwrap_or(Outcome::Ignored)
            }
            Command::Yank => self.put(false, named, buffer),
            Command::PasteBefore => self.put(true, named, buffer),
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
                        },
                    );
                }
                outcome
            }
        }
    }
}

/// A target a verb takes. Vim's words are not the plain field's words: a run
/// of letters, digits and underscores is one, a run of any other non-blank is
/// another, and the blanks between them are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Word,
    /// `cw`: the word under the caret, without the blanks after it. Vim makes
    /// `cw` a `ce` when the caret is on a word; `dw` is the one that takes
    /// the blanks as well.
    ChangeWord,
    WordBack,
    WordEnd,
    LineStart,
    LineEnd,
    FirstNonBlank,
}

impl Motion {
    fn at(self, chars: &[char], from: usize) -> usize {
        let len = chars.len();
        let from = from.min(len);
        match self {
            Motion::Word => {
                let mut at = from;
                if at < len && class(chars[at]) != 0 {
                    let start = class(chars[at]);
                    while at < len && class(chars[at]) == start {
                        at += 1;
                    }
                }
                while at < len && class(chars[at]) == 0 {
                    at += 1;
                }
                at
            }
            Motion::ChangeWord => {
                let mut at = from.min(len);
                if at < len && class(chars[at]) == 0 {
                    // On a blank, vim's `cw` takes the blanks as `dw` does.
                    return Motion::Word.at(chars, from);
                }
                while at < len && class(chars[at]) != 0 {
                    at += 1;
                }
                at
            }
            Motion::WordBack => {
                if from == 0 {
                    return 0;
                }
                let mut at = from - 1;
                while at > 0 && class(chars[at]) == 0 {
                    at -= 1;
                }
                let start = class(chars[at]);
                while at > 0 && class(chars[at - 1]) == start {
                    at -= 1;
                }
                at
            }
            Motion::WordEnd => {
                if len == 0 {
                    return 0;
                }
                let mut at = from.min(len - 1);
                if class(chars[at]) != 0 {
                    at += 1;
                }
                while at < len && class(chars[at]) == 0 {
                    at += 1;
                }
                if at >= len {
                    return len - 1;
                }
                let start = class(chars[at]);
                while at + 1 < len && class(chars[at + 1]) == start {
                    at += 1;
                }
                at
            }
            Motion::LineStart => line_start(chars, from),
            Motion::LineEnd => line_end(chars, from),
            Motion::FirstNonBlank => {
                let mut at = line_start(chars, from);
                while at < len && (chars[at] == ' ' || chars[at] == '\t') {
                    at += 1;
                }
                at
            }
        }
    }
}

/// The pairs vim's `%` and the paired text objects know about.
const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];

/// The other half of the pair under the caret. For an opener we look
/// ahead, for a closer we look back; a symmetric quote standing on the
/// symbol finds the next one, or the previous when there is no next.
fn pair_partner(chars: &[char], caret: usize) -> Option<usize> {
    let at = caret.min(chars.len().saturating_sub(1));
    let c = *chars.get(at)?;
    for &(open, close) in &PAIRS {
        if c == open && open != close {
            return (at + 1..chars.len()).find(|&i| chars[i] == close);
        }
        if c == close && open != close {
            return (0..at).rev().find(|&i| chars[i] == open);
        }
    }
    if c == '"' || c == '\'' {
        if let Some(next) = (at + 1..chars.len()).find(|&i| chars[i] == c) {
            return Some(next);
        }
        return (0..at).rev().find(|&i| chars[i] == c);
    }
    None
}

/// A paired object: the nearest `open` before the caret, and the matching
/// `close` after it. For a symmetric pair (a quote) standing on the symbol
/// counts as the left edge. `i` takes what is between, `a` the symbols too.
fn paired_span(
    chars: &[char],
    caret: usize,
    open: char,
    close: char,
    inner: bool,
) -> Option<(usize, usize)> {
    let len = chars.len();
    let at = caret.min(len);
    let symmetric = open == close;
    let left = if symmetric && at < len && chars[at] == open {
        at
    } else {
        (0..=at).rev().find(|&i| i < len && chars[i] == open)?
    };
    let right = (left + 1..len).find(|&i| chars[i] == close)?;
    Some(if inner { (left + 1, right) } else { (left, right + 1) })
}

/// The word under the caret. `iw` is just that run of characters. `aw`
/// takes one blank with it: the one after when there is one, otherwise the
/// one before. On a blank the object is that run of blanks, which is what
/// vim's `iw` does too.
fn word_span(chars: &[char], caret: usize, inner: bool) -> Option<(usize, usize)> {
    let len = chars.len();
    let at = caret.min(len);
    if at >= len {
        return None;
    }
    let kind = class(chars[at]);
    let mut from = at;
    let mut to = at;
    while from > 0 && class(chars[from - 1]) == kind {
        from -= 1;
    }
    while to < len && class(chars[to]) == kind {
        to += 1;
    }
    if inner || kind == 0 {
        return Some((from, to));
    }
    // `aw` on a word: prefer the blank after it.
    if to < len && chars[to].is_whitespace() {
        let mut end = to;
        while end < len && chars[end].is_whitespace() {
            end += 1;
        }
        Some((from, end))
    } else if from > 0 && chars[from - 1].is_whitespace() {
        let mut start = from;
        while start > 0 && chars[start - 1].is_whitespace() {
            start -= 1;
        }
        Some((start, to))
    } else {
        Some((from, to))
    }
}

/// Where an absolute character index sits as a line and a column. Both are
/// zero-based, and a break belongs to the line it ends.
fn line_column(chars: &[char], at: usize) -> (usize, usize) {
    let at = at.min(chars.len());
    let line = chars[..at].iter().filter(|&&c| c == '\n').count();
    let start = chars[..at]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    (line, at - start)
}

/// The character bounds of line `line`, with its break excluded.
fn line_bounds(chars: &[char], line: usize) -> Option<(usize, usize)> {
    let mut start = 0;
    let mut current = 0;
    for (i, &c) in chars.iter().enumerate() {
        if current == line {
            let end = chars[i..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(chars.len(), |at| i + at);
            return Some((start, end));
        }
        if c == '\n' {
            current += 1;
            start = i + 1;
        }
    }
    (current == line).then_some((start, chars.len()))
}

/// The rows and columns a block covers, in ascending order. Character
/// columns are inclusive, the same way vim counts a visual block's width.
fn block_geometry(buffer: &Buffer) -> Option<(usize, usize, usize, usize)> {
    let anchor = buffer.mark()?;
    let caret = buffer.caret();
    let chars: Vec<char> = buffer.text().chars().collect();
    let (anchor_line, anchor_col) = line_column(&chars, anchor);
    let (caret_line, caret_col) = line_column(&chars, caret);
    Some((
        anchor_line.min(caret_line),
        anchor_line.max(caret_line),
        anchor_col.min(caret_col),
        anchor_col.max(caret_col),
    ))
}

/// A paragraph: the run of non-blank lines the caret sits in. `ip` takes
/// those lines with their breaks; `ap` also takes the blank run after them,
/// or, when there is none, the one before. A caret already on a blank line
/// takes that line alone.
fn paragraph_span(chars: &[char], caret: usize, inner: bool) -> Option<(usize, usize)> {
    let len = chars.len();
    if len == 0 {
        return None;
    }
    let at = caret.min(len - 1);
    let blank = |from: usize, to: usize| {
        chars
            .get(from..to)
            .is_some_and(|line| line.iter().all(|c| c.is_whitespace()))
    };

    let start = line_start(chars, at);
    let end = line_end(chars, at);
    if blank(start, end) {
        return Some((start, (end + 1).min(len)));
    }

    let mut from = start;
    while from > 0 {
        let previous_end = from - 1;
        let previous_start = line_start(chars, previous_end);
        if blank(previous_start, previous_end) {
            break;
        }
        from = previous_start;
    }
    let mut to = end;
    loop {
        let next_start = (to + 1).min(len);
        if next_start >= len {
            break;
        }
        let next_end = line_end(chars, next_start);
        if blank(next_start, next_end) {
            break;
        }
        to = next_end;
    }
    let inner_to = (to + 1).min(len);
    if inner {
        return Some((from, inner_to));
    }

    let mut after = inner_to;
    while after < len {
        let end = line_end(chars, after);
        if !blank(after, end) {
            break;
        }
        after = (end + 1).min(len);
    }
    if after > inner_to {
        return Some((from, after));
    }
    let mut before = from;
    while before > 0 {
        let previous_end = before - 1;
        let previous_start = line_start(chars, previous_end);
        if !blank(previous_start, previous_end) {
            break;
        }
        before = previous_start;
    }
    Some((before, inner_to))
}

/// Change the case of a span in place and leave the caret at its far end.
/// A case change is not a kill: nothing goes to a register, the mark is
/// lifted, and the buffer's own undo keeps one step for it. `~` turns each
/// character over, leaving the ones with no case alone.
fn turn_case_span(
    buffer: &mut Buffer,
    chars: &[char],
    from: usize,
    to: usize,
    how: char,
) -> Outcome {
    let turned: String = match how {
        'U' => chars[from..to].iter().collect::<String>().to_uppercase(),
        'u' => chars[from..to].iter().collect::<String>().to_lowercase(),
        _ => chars[from..to]
            .iter()
            .map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().collect::<String>()
                } else {
                    c.to_uppercase().collect::<String>()
                }
            })
            .collect(),
    };
    let end = from + turned.chars().count();
    buffer.cut(from, to);
    buffer.set_caret(from);
    buffer.insert(&turned);
    buffer.set_caret(end);
    buffer.clear_mark();
    Outcome::Handled
}

/// Which of vim's three kinds a character belongs to: blank, word, or other.
fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn line_start(chars: &[char], from: usize) -> usize {
    let mut at = from.min(chars.len());
    while at > 0 && chars[at - 1] != '\n' {
        at -= 1;
    }
    at
}

fn line_end(chars: &[char], from: usize) -> usize {
    let mut at = from.min(chars.len());
    while at < chars.len() && chars[at] != '\n' {
        at += 1;
    }
    at
}

/// Insert mode: the keys a text field answers, and the way back out.
pub fn insert() -> KeyMap {
    let mut map = KeyMap::new();
    for (key, command) in [
        (Key::new(Code::Backspace), Command::Backspace),
        (Key::new(Code::Delete), Command::Delete),
        (Key::new(Code::Left), Command::Left),
        (Key::new(Code::Right), Command::Right),
        (Key::new(Code::Up), Command::Up),
        (Key::new(Code::Down), Command::Down),
        (Key::new(Code::Home), Command::LineStart),
        (Key::new(Code::End), Command::LineEnd),
        (Key::escape(), Command::Normal),
    ] {
        map = map.bind(key, command);
    }
    map
}

/// Normal mode: the motions, the operators, the modes, undo and redo.
pub fn normal() -> KeyMap {
    let mut map = KeyMap::new();
    for (key, command) in [
        (Key::ch('h'), Command::Left),
        (Key::ch('l'), Command::Right),
        (Key::ch('j'), Command::Down),
        (Key::ch('k'), Command::Up),
        (Key::ch('0'), Command::LineStart),
        (Key::ch('$'), Command::LineEnd),
        (Key::ch('G'), Command::End),
        (Key::ch('v'), Command::Visual),
        (Key::ch('V'), Command::VisualLine),
        (Key::ch('x'), Command::Delete),
        (Key::ch('u'), Command::Undo),
        (Key::ch('r').ctrl(), Command::Redo),
        (Key::ch('p'), Command::Yank),
        (Key::ch('P'), Command::PasteBefore),
        (Key::ch('i'), Command::InsertMode),
        (Key::ch('a'), Command::Append),
        (Key::ch('I'), Command::InsertLineStart),
        (Key::ch('A'), Command::AppendLineEnd),
        (Key::ch('o'), Command::OpenBelow),
        (Key::ch('O'), Command::OpenAbove),
        (Key::ch('X'), Command::Backspace),
        (Key::escape(), Command::Cancel),
    ] {
        map = map.bind(key, command);
    }
    map
}

/// The bindings this editor's table carries that the terminal cannot deliver
/// as written, with the reason for each. A host prints its hints through this:
/// a chord the terminal folds into another key is not a key.
pub fn unreachable(encoding: Encoding) -> Vec<Unreachable> {
    let mut found = insert().unreachable(encoding);
    for entry in normal().unreachable(encoding) {
        if !found.iter().any(|seen| seen.key == entry.key) {
            found.push(entry);
        }
    }
    found
}

/// The keys this editor answers, in the order a hand meets them. They are the
/// editor's own document: a host decides whether to print them, and where.
pub fn help() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "i|a|I|A",
            "write here, after the caret, at the line's start and end",
        ),
        ("o|O", "open a line below and above"),
        ("Esc", "stop writing"),
        ("h|j|k|l", "one character left, down, up, right"),
        (
            "w|b|e|0|$|^",
            "the next and last word, a word back, the line's start, end and first letter",
        ),
        ("f|F|t|T", "find a character on this line, on it or just before it"),
        (";|,", "repeat the last find, or go the other way"),
        ("/|?", "search forward or back; type, Enter confirms, Esc cancels"),
        ("n|N", "find the query again, going the other way with N"),
        (
            ":s/old/new|:%s/old/new",
            "replace every match on this line or in the whole draft",
        ),
        ("m{a-z}", "plant a mark the caret can come back to"),
        ("`{a-z}|'{a-z}", "jump to a mark, or to its line's start"),
        (
            "i|a + w|p|\"|'|(|[|{",
            "the word, paragraph or pair under the caret, inside or with it",
        ),
        ("%", "hop to the other half of the pair under the caret"),
        ("*|#", "search the word under the caret, forward or back"),
        (">>|<<", "indent or outdent the line, the count of lines, or the marked lines"),
        ("J", "join the next line onto this one"),
        ("r{char}", "replace the character under the caret"),
        ("~", "turn the character's case over"),
        ("s", "erase under the caret and write there"),
        ("D|C", "take the words to the line's end, and write after them"),
        ("gg|G", "the start and the end of the draft"),
        ("x|X", "erase under and before the caret"),
        ("dd|cc|yy", "take, change and copy the line"),
        ("p|P", "put words back after and before the caret"),
        ("\"a-z", "copy into a register, and paste from it again"),
        ("q{reg}", "record the keys that follow into a register"),
        ("@{reg}|@@", "play a register, and the one played last"),
        ("v", "pick the words a motion crosses"),
        ("V", "mark whole lines"),
        (
            "C-v",
            "mark a rectangle; o swaps its corners, I/A write on every line",
        ),
        ("gv", "mark the last selection again, in the same mode"),
        (
            "gU|gu|g~",
            "upper, lower, or turn over the case of a motion, object, line or mark",
        ),
        (".", "do the last change again, with a count of your own"),
        ("u", "undo"),
        ("C-r", "put back what undo took"),
        (
            "C-j",
            "break the line, where the terminal tells it from C-m",
        ),
        ("Tab", "leave the words; Esc then puts them down"),
    ]
}
