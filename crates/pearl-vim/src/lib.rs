//! vim --- Normal, Insert and Visual, and the verbs a paragraph is written
//! with, as a state machine.
//!
//! The supported text objects are `iw`/`aw`, `iW`/`aW`, `ip`/`ap` and the
//! common pairs (`i"`/`a"`, `i(`/`a(`, and the same for `'`, `[` and `{`);
//! tags are not here. `%` hops to the other half of a pair, `*`/`#` search
//! the word under the caret, and `>>`/`<<` indent whole lines. `C-v` marks a
//! rectangle, which a verb takes a column at a time and which `I`/`A` write
//! on every line. `:{line}` puts the caret on that line's first character.
//! `gqip` folds a paragraph's words into lines that fit the width the host
//! reports, and `gqq` does the same to one line; `gq` also takes a motion or
//! a mark. `:s/old/new`
//! replaces every match on the current line, `:%s/old/new` in the whole
//! draft. A query starting with `\v` uses the shared lite pattern dialect
//! from `pearl-text` instead of matching literally; the prefix stays visible
//! in the prompt. What is here is the shape -- a mode decides what a key
//! means, an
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
//! then `y` then `p` puts the words after the caret. `"` names the register a
//! verb writes to or pastes from; the unnamed one is `"`.
//!
//! `cursor_shape()` says whether the caret covers a character (Normal and
//! the marks), stands between them (Insert) or underlines one (`R`);
//! `selection_shape()` does the same for a live mark. The host paints both.
//!
//! The tables are the host's to rewrite (`pearl_vim::insert()` and
//! `normal()` are defaults). The keys that *begin* a sequence (`g`, `d`, `c`,
//! `y`, `>`, `<`) are the editor's: a two-key verb cannot be rebound one half
//! at a time, and pretending otherwise would leave a table that lies.

mod class;
mod dispatch;
mod edit;
mod keymap;
mod motion;
mod put;
mod query;
mod register;
mod state;
mod text;
mod visual;

pub use keymap::{help, help_zh, insert, normal, unreachable};

pub(crate) use pearl_text::{
    Buffer, Code, Command, Key, KeyMap, Needle, Outcome, Pattern, PatternMatch, Query,
    ReplacementStyle, expand_replacement,
};
pub(crate) use std::cell::RefCell;
pub(crate) use std::collections::BTreeMap;

/// The last search matches, cached by draft revision and query so a host
/// drawing every frame does not rescan the draft.
#[derive(Debug, Clone, Default)]
struct MatchCache {
    revision: Option<u64>,
    text: String,
    folded: bool,
    matches: Vec<(usize, usize)>,
}

/// The register a verb uses when no `"` named one.
const UNNAMED: char = '"';

/// How deep a replay may nest. A macro that plays itself is a hang, and a
/// stack the human did not ask for; vim reaches this by pressing `@a` inside
/// `@a`, and so do we, once per turn of the recursion.
const REPLAY_LIMIT: usize = 32;

/// How many confirmed searches a hand can recall with `M-p`. Older ones
/// fall off the front.
const QUERY_LIMIT: usize = 32;

/// What one `>` adds and one `<` takes away.
const SHIFT: &str = "    ";

/// The columns a reflow fills when a host has not said how wide its draft is.
const DEFAULT_WIDTH: usize = 80;

/// Which set of meanings the keys have.
///
/// Replace is vim's next mode and arrives as a variant here; a host that
/// matches this writes a `_` arm for the modes it does not draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    Normal,
    Insert,
    /// Write over the characters under the caret instead of pushing them
    /// along (`R`). A break is never written over: at the edge of a line the
    /// character is added before it, as a hand writing past the margin does.
    Replace,
    /// Characters from the anchor to the caret (`v`).
    Visual,
    /// Whole lines from the anchor's line to the caret's (`V`), break and all.
    VisualLine,
    /// A rectangle from the anchor's line and column to the caret's (`C-v`).
    VisualBlock,
}

/// What the surface may draw for the caret. The editor names the shape its
/// mode implies; the terminal, which the host owns, decides how thick the
/// bar is, whether it blinks and which of its colours it wears.
///
/// A block stands over the character a motion would move from. A bar stands
/// between characters, where the next key writes. An underline stands over
/// the character the next key writes over (`R`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CursorShape {
    /// Over the character: Normal and the three marks.
    Block,
    /// Between characters, where the next key writes: Insert.
    Bar,
    /// Over the character the next key replaces: Replace.
    Underline,
}

/// What the surface may draw for a live selection. A block carries rows and
/// columns instead of one span: the editor owns the shape, the host only
/// reads it and paints the lines it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelectionShape {
    None,
    Characters {
        from: usize,
        to: usize,
    },
    Lines {
        from: usize,
        to: usize,
    },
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
    /// Words a verb took, whether they came from whole lines, and whether
    /// they are the columns of a block: `p` after `yy` opens a line, `p`
    /// after `yw` writes at the caret, and `p` after `C-v y` writes the
    /// columns back one row at a time.
    Words {
        text: String,
        linewise: bool,
        block: bool,
    },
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

    /// Whether the words are a block's columns, to be put back one row at a
    /// time rather than as one run of text.
    pub fn block(&self) -> bool {
        match self {
            Register::Words { block, .. } => *block,
            Register::Keys(_) => false,
        }
    }
}

/// What a sequence is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    /// `g`, `d`, `c` or `y`, waiting for the key that completes it. `named`
    /// is the register a leading `"a` chose, kept for the second key.
    Prefix {
        key: char,
        named: Option<char>,
        multiplier: usize,
    },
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
    Object {
        verb: char,
        named: Option<char>,
        inner: bool,
    },
    /// `I` or `A` over a block: the characters to write on every line, and
    /// the place on each line where the next one goes.
    BlockInsert { positions: Vec<usize> },
    /// `r`'s letter: the key after it is the character to write.
    Replace,
    /// `@`, waiting for the register to play.
    Play,
    /// An operator then `g`: waiting for `n` to act on the next search match.
    AfterG { verb: char, named: Option<char> },
    /// Insert `C-r`: waiting for the register whose words go in.
    InsertRegister,
    /// `ys`: the target to wrap, then a delimiter.
    SurroundAdd { named: Option<char> },
    /// `ys` then `i` or `a`: the object to wrap and whether to keep its edges.
    SurroundObject { named: Option<char>, inner: bool },
    /// `ys` with a target measured: the span to wrap, waiting for a delimiter.
    SurroundWith { from: usize, to: usize },
    /// `ds`: waiting for the delimiter of the pair to take away.
    SurroundDelete,
    /// `cs`: waiting for the delimiter of the pair to replace.
    SurroundChangeOld,
    /// `cs`: the old pair, waiting for the delimiter of the new one.
    SurroundChangeNew { old: (char, char) },
    /// `:`, waiting for an ex command: digits end in a line jump, while the
    /// first slash turns `s` or `%s` into a substitution's two halves.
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
    /// Where jumps started, oldest first, and the way back forward after a
    /// `C-o`. `C-o`/`C-i` walk these; a new jump drops the forward half.
    jumps: Vec<usize>,
    jumps_forward: Vec<usize>,
    last_find: Option<(char, bool, bool)>,
    /// The keys of the last change, which `.` plays back. A change is what
    /// wrote to the buffer, not a motion, a host command, or `.` itself.
    last_change: Vec<Key>,
    /// Relative extent replaced by a visual put, for `.` at another caret.
    last_put: Option<put::Extent>,
    /// The keys of the change being made: digits waiting for a verb, a prefix
    /// waiting for its target, or an insert session waiting for its escape.
    change: Vec<Key>,
    /// Whether `.` is playing a change back, so a replay is not itself a
    /// change and its keys are not written into a macro being recorded.
    repeating: bool,
    /// The query being typed after `/` or `?`, and the last one `n`/`N` repeat.
    query: Option<Query>,
    last_query: Option<Query>,
    /// Confirmed searches, oldest first, recalled by `M-p`/`M-n` inside a
    /// live query. `history_at` is the slot the next `M-p` will step back to:
    /// it starts at the end, so the first step reaches the newest entry.
    history: Vec<Query>,
    history_at: usize,
    /// Where the caret stood when the query began, to come back to on escape.
    query_origin: usize,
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
    /// The columns a `gq` reflows to. The host owns the glass and tells us its
    /// width; until then this is the conventional eighty.
    width: usize,
    /// Whether an undo group is open around an Insert or Replace session, so
    /// the next key continues it rather than starting a new undo step.
    session_open: bool,
    /// `C-o` in Insert: one Normal command, then back to writing.
    insert_once: bool,
    /// Flags are being typed after the closing slash of `:s`.
    in_flags: bool,
    /// The character range a substitution covers, measured when it began.
    substitute_range: Option<(usize, usize)>,
    /// The last substitution, for `&` and `g&`.
    last_substitute: Option<Query>,
    /// A `c` substitution waiting for y/n/a/q on each match.
    substitute_confirm: Option<ConfirmState>,
    /// Ex lines finished, oldest first, recalled with Up and Down.
    ex_history: Vec<String>,
    ex_history_at: usize,
    /// The keyword completion being walked in Insert.
    insert_completion: Option<InsertCompletion>,
    /// Whether the last confirmed search keeps its matches highlighted.
    highlight: bool,
    /// The column `j`/`k` try to keep across short lines.
    desired_col: Option<usize>,
    /// The screen column `gj`/`gk` try to keep across wrapped rows.
    desired_visual: Option<usize>,
    /// The text typed in the last Insert session, inserted by `C-a`.
    last_insert: String,
    /// The text typed in the Insert session still open.
    insert_run: String,
    /// Where Insert mode was last left, for `gi`.
    last_insert_pos: Option<usize>,
    /// Positions of changes for `g;` and `g,`, oldest first, and where the
    /// walk through them stands.
    change_marks: Vec<usize>,
    change_at: usize,
    /// Matches of the last query, reused while the draft and query hold still.
    match_cache: RefCell<MatchCache>,
}

/// A keyword completion being walked with `C-n` or `C-p` in Insert.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InsertCompletion {
    start: usize,
    prefix: String,
    candidates: Vec<String>,
    at: usize,
}

/// One match waiting for confirmation in a `:s///c` substitution.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfirmStep {
    from: usize,
    to: usize,
    replacement: String,
}

/// The state of a `c` substitution: the matches in the original draft, the
/// next one to answer for, and how far earlier writes have shifted the text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfirmState {
    steps: Vec<ConfirmStep>,
    next: usize,
    delta: isize,
    origin: usize,
}

impl Default for Vim {
    /// A hand opening a draft meets the block of Normal mode, as it would in
    /// vim. A host that wants words written without an `i` first asks for
    /// [`Vim::typing`] instead; the default does not make that choice for it.
    fn default() -> Self {
        Self::starting_in(Mode::Normal)
    }
}
