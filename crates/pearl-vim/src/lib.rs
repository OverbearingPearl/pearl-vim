//! vim --- Normal, Insert and Visual, and the verbs a paragraph is written
//! with, as a state machine.
//!
//! Not the whole of Vim: no text objects, no `.`, no counts. What is here is
//! the shape -- a mode decides what a key means, an operator takes a target,
//! `u` takes back the last line -- because that shape is what a person's
//! hands remember.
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
//! `y`) are the editor's: a two-key verb cannot be rebound one half at a
//! time, and pretending otherwise would leave a table that lies.

use std::collections::BTreeMap;

use pearl_text::{Buffer, Code, Command, Encoding, Key, KeyMap, Outcome, Unreachable};

/// The register a verb uses when no `"` named one.
const UNNAMED: char = '"';

/// How deep a replay may nest. A macro that plays itself is a hang, and a
/// stack the human did not ask for; vim reaches this by pressing `@a` inside
/// `@a`, and so do we, once per turn of the recursion.
const REPLAY_LIMIT: usize = 32;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// `g`, `d`, `c` or `y`, waiting for the key that completes it. `named`
    /// is the register a leading `"a` chose, kept for the second key.
    Prefix { key: char, named: Option<char> },
    /// `"`, waiting for the name of the register.
    Name,
    /// `"a`, waiting for the verb to run against that register.
    Named(char),
    /// `q`, waiting for the register a macro is recorded into.
    Record,
    /// `@`, waiting for the register to play.
    Play,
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
    /// What `pearl_text::execute` yanks into: the words a motion's kill took,
    /// which no verb of this editor's wrote. It is mirrored into the unnamed
    /// register whenever it changes.
    ring: String,
    cursor: Option<usize>,
    line_anchor: Option<usize>,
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
            ring: String::new(),
            cursor: None,
            line_anchor: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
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
            ring: String::new(),
            cursor: None,
            line_anchor: None,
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
            _ => None,
        }
    }

    /// What each register holds, by the character `"` names it with. The
    /// unnamed register is `"`.
    pub fn registers(&self) -> &BTreeMap<char, Register> {
        &self.registers
    }

    /// The table the current mode reads from.
    pub fn map(&self) -> KeyMap {
        match self.mode {
            Mode::Insert => insert(),
            Mode::Normal | Mode::Visual | Mode::VisualLine => normal(),
        }
    }

    pub fn handle(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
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
        if let Some((_, keys)) = self.recording.as_mut() {
            keys.push(key);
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
                return self.run(command, buffer, None, map);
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

    /// The key that completes what `"` or a two-key verb started.
    fn resume(&mut self, pending: Pending, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        match pending {
            Pending::Prefix { key: prefix, named } => self.finish(prefix, named, key, buffer),
            Pending::Name => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => {
                    self.pending = Some(Pending::Named(name));
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            },
            Pending::Named(name) => self.command(key, buffer, map, Some(name)),
            Pending::Record => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => self.record(name),
                _ => Outcome::Ignored,
            },
            Pending::Play => match key.code {
                Code::Char(name) if !key.ctrl && !key.alt => self.play(name, buffer, map),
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
    fn play(&mut self, name: char, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.play_once(name, buffer, map);
            if matches!(outcome, Outcome::Host(_)) || matches!(outcome, Outcome::Ignored) {
                break;
            }
        }
        outcome
    }

    fn play_once(&mut self, name: char, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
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
        self.replay(&keys, buffer, map)
    }

    /// Feed recorded keys back through the door they came in by. A command
    /// meant for the host ends the replay: a macro that submits a task is a
    /// task nobody asked for.
    fn replay(&mut self, keys: &[Key], buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        if self.depth >= REPLAY_LIMIT {
            return Outcome::Ignored;
        }
        self.depth += 1;
        let mut outcome = Outcome::Ignored;
        for key in keys {
            outcome = self.handle(*key, buffer, map);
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
        if !key.ctrl && !key.alt {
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
            if let Code::Char(prefix @ ('g' | 'd' | 'c' | 'y')) = key.code {
                if prefix != 'g' && self.mode != Mode::Normal {
                    return self.take_line(prefix, buffer, named);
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
        if let Some(command) = map.on(key) {
            let outcome = self.run(command, buffer, named, map);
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

    /// The second key of a sequence.
    fn finish(
        &mut self,
        prefix: char,
        named: Option<char>,
        key: Key,
        buffer: &mut Buffer,
    ) -> Outcome {
        match (prefix, key.code) {
            ('g', Code::Char('g')) => {
                buffer.first();
                Outcome::Handled
            }
            (prefix @ ('d' | 'c' | 'y'), Code::Char(c)) if c == prefix => {
                self.take_line(prefix, buffer, named)
            }
            (verb @ ('d' | 'c' | 'y'), _) if self.mode == Mode::Visual => {
                self.take_line(verb, buffer, named)
            }
            _ => Outcome::Ignored,
        }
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
    fn put(
        &mut self,
        before: bool,
        named: Option<char>,
        buffer: &mut Buffer,
        map: &KeyMap,
    ) -> Outcome {
        let name = named.unwrap_or(UNNAMED);
        let (text, linewise) = match self.registers.get(&name).cloned() {
            // Vim plays a macro's register when it is pasted, and so does
            // this: `"ap` and `@a` are the same thing to a hand.
            Some(Register::Keys(_)) => return self.play(name, buffer, map),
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
    fn run(
        &mut self,
        command: Command,
        buffer: &mut Buffer,
        named: Option<char>,
        map: &KeyMap,
    ) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.run_once(command, buffer, named, map);
            if matches!(outcome, Outcome::Host(_)) {
                break;
            }
        }
        outcome
    }

    fn run_once(
        &mut self,
        command: Command,
        buffer: &mut Buffer,
        named: Option<char>,
        map: &KeyMap,
    ) -> Outcome {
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
            Command::Yank => self.put(false, named, buffer, map),
            Command::PasteBefore => self.put(true, named, buffer, map),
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
        (Key::ch('w'), Command::WordRight),
        (Key::ch('b'), Command::WordLeft),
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
            "w|b|0|$",
            "one word forward and back, the line's start and end",
        ),
        ("gg|G", "the start and the end of the draft"),
        ("x|X", "erase under and before the caret"),
        ("dd|cc|yy", "take, change and copy the line"),
        ("p|P", "put words back after and before the caret"),
        ("\"a-z", "copy into a register, and paste from it again"),
        ("q{reg}", "record the keys that follow into a register"),
        ("@{reg}|@@", "play a register, and the one played last"),
        ("v", "pick the words a motion crosses"),
        ("V", "mark whole lines"),
        ("u", "undo"),
        ("C-r", "put back what undo took"),
        (
            "C-j",
            "break the line, where the terminal tells it from C-m",
        ),
        ("Tab", "leave the words; Esc then puts them down"),
    ]
}
