//! vim --- Normal, Insert and Visual, and the verbs a paragraph is written
//! with, as a state machine.
//!
//! Not the whole of Vim: no text objects, no `.`, no registers beyond one,
//! no macros. What is here is the shape -- a mode decides what a key means,
//! an operator takes a target, `u` takes back the last line -- because that
//! shape is what a person's hands remember.
//!
//! The tables are the host's to rewrite (`pearl_vim::insert()` and
//! `normal()` are defaults). The keys that *begin* a sequence (`g`, `d`, `c`,
//! `y`) are the editor's: a two-key verb cannot be rebound one half at a
//! time, and pretending otherwise would leave a table that lies.

use pearl_text::{Buffer, Code, Command, Encoding, Key, KeyMap, Outcome, Unreachable};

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

/// Vim's state that a buffer does not hold: the mode, the sequence being
/// typed, the one register, and -- while whole lines are marked -- where the
/// caret really is and which line it started on.
///
/// A line mark is drawn by setting the anchor and the caret to the ends of the
/// lines, which is what the surface reads; the caret the human is moving is
/// then at neither of them, so it is kept here and put back before a motion.
#[derive(Debug, Clone)]
pub struct Vim {
    mode: Mode,
    pending: Option<char>,
    register: String,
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
            register: String::new(),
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
            register: String::new(),
            cursor: None,
            line_anchor: None,
        }
    }

    /// Whether a two-key verb is waiting for its second key.
    pub fn pending(&self) -> Option<char> {
        self.pending
    }

    pub fn register(&self) -> &str {
        &self.register
    }

    /// The table the current mode reads from.
    pub fn map(&self) -> KeyMap {
        match self.mode {
            Mode::Insert => insert(),
            Mode::Normal | Mode::Visual | Mode::VisualLine => normal(),
        }
    }

    pub fn handle(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        if let Some(prefix) = self.pending.take() {
            return self.finish(prefix, key, buffer);
        }
        if self.mode == Mode::Insert {
            if key.code == Code::Escape {
                self.mode = Mode::Normal;
                return Outcome::Handled;
            }
            if let Some(command) = map.on(key) {
                return self.run(command, buffer);
            }
            return match key.code {
                Code::Char(c) if !key.ctrl && !key.alt => {
                    buffer.insert(&c.to_string());
                    Outcome::Handled
                }
                _ => Outcome::Ignored,
            };
        }
        // Normal, Visual and VisualLine: a sequence first, then the table.
        if !key.ctrl && !key.alt {
            if let Code::Char(prefix @ ('g' | 'd' | 'c' | 'y')) = key.code {
                if prefix != 'g' && self.mode != Mode::Normal {
                    return self.take_line(prefix, buffer);
                }
                self.pending = Some(prefix);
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
            let outcome = self.run(command, buffer);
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
    fn finish(&mut self, prefix: char, key: Key, buffer: &mut Buffer) -> Outcome {
        match (prefix, key.code) {
            ('g', Code::Char('g')) => {
                buffer.first();
                Outcome::Handled
            }
            (prefix @ ('d' | 'c' | 'y'), Code::Char(c)) if c == prefix => {
                self.take_line(prefix, buffer)
            }
            (verb @ ('d' | 'c' | 'y'), _) if self.mode == Mode::Visual => {
                self.take_line(verb, buffer)
            }
            _ => Outcome::Ignored,
        }
    }

    /// `dd`, `cc`, `yy`: the marked words when one is marked, the line the
    /// caret is on otherwise. One operator, one target, in that order.
    fn take_line(&mut self, verb: char, buffer: &mut Buffer) -> Outcome {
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
        match verb {
            'y' => {
                self.register = buffer.text().chars().skip(from).take(to - from).collect();
                buffer.clear_mark();
            }
            'd' | 'c' => {
                self.register = buffer.cut(from, to);
                if verb == 'c' {
                    self.mode = Mode::Insert;
                }
            }
            _ => return Outcome::Ignored,
        }
        self.mode = if verb == 'c' {
            Mode::Insert
        } else {
            Mode::Normal
        };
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

    fn run(&mut self, command: Command, buffer: &mut Buffer) -> Outcome {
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
            Command::Yank => {
                if self.register.is_empty() {
                    Outcome::Ignored
                } else {
                    buffer.insert(&self.register.clone());
                    Outcome::Handled
                }
            }
            Command::KillLine => self.take_line('d', buffer),
            Command::CopyLine => self.take_line('y', buffer),
            Command::ChangeLine => self.take_line('c', buffer),
            other => {
                pearl_text::execute(other, buffer, &mut self.register).unwrap_or(Outcome::Ignored)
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
        ("p", "put back what was taken"),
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
