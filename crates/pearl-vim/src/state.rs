//! The state a draft carries between keys, and the shape a host draws for a
//! live selection. Construction and accessors only; the key logic lives in
//! [`super::dispatch`] and the selection verbs in [`super::visual`].
use crate::text::block_geometry;
use crate::*;

/// How many places back a hand can walk. Past that, the oldest is forgotten.
const JUMP_LIMIT: usize = 32;

impl Vim {
    /// A draft that starts in Insert, because the human came here to write a
    /// sentence and not to move around one.
    pub fn typing() -> Self {
        Self {
            mode: Mode::Insert,
            last_put: None,
            pending: None,
            registers: BTreeMap::new(),
            recording: None,
            last_played: None,
            depth: 0,
            count: 0,
            marks: BTreeMap::new(),
            jumps: Vec::new(),
            jumps_forward: Vec::new(),
            last_find: None,
            last_change: Vec::new(),
            change: Vec::new(),
            repeating: false,
            query: None,
            last_query: None,
            history: Vec::new(),
            history_at: 0,
            query_origin: 0,
            in_replacement: false,
            ring: String::new(),
            cursor: None,
            line_anchor: None,
            last_visual: None,
            width: DEFAULT_WIDTH,
            session_open: false,
            insert_once: false,
            in_flags: false,
            substitute_range: None,
            last_substitute: None,
            substitute_confirm: None,
            ex_history: Vec::new(),
            ex_history_at: 0,
            insert_completion: None,
            highlight: true,
            desired_col: None,
            desired_visual: None,
            last_insert: String::new(),
            insert_run: String::new(),
            last_insert_pos: None,
            change_marks: Vec::new(),
            change_at: 0,
            match_cache: RefCell::new(MatchCache::default()),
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
            last_put: None,
            pending: None,
            registers: BTreeMap::new(),
            recording: None,
            last_played: None,
            depth: 0,
            count: 0,
            marks: BTreeMap::new(),
            jumps: Vec::new(),
            jumps_forward: Vec::new(),
            last_find: None,
            last_change: Vec::new(),
            change: Vec::new(),
            repeating: false,
            query: None,
            last_query: None,
            history: Vec::new(),
            history_at: 0,
            query_origin: 0,
            in_replacement: false,
            ring: String::new(),
            cursor: None,
            line_anchor: None,
            last_visual: None,
            width: DEFAULT_WIDTH,
            session_open: false,
            insert_once: false,
            in_flags: false,
            substitute_range: None,
            last_substitute: None,
            substitute_confirm: None,
            ex_history: Vec::new(),
            ex_history_at: 0,
            insert_completion: None,
            highlight: true,
            desired_col: None,
            desired_visual: None,
            last_insert: String::new(),
            insert_run: String::new(),
            last_insert_pos: None,
            change_marks: Vec::new(),
            change_at: 0,
            match_cache: RefCell::new(MatchCache::default()),
        }
    }
    /// How many columns a `gq` fills. A host that knows its glass sets this;
    /// the default is eighty. Zero and one both mean one column.
    pub fn set_width(&mut self, width: usize) {
        self.width = width.max(1);
    }
    /// The width a `gq` fills, for a host that wants to report it.
    pub fn width(&self) -> usize {
        self.width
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
    /// The register a leading `"` has chosen but whose verb has not run yet.
    /// A host with its own clipboard must leave the next paste key to this
    /// register: a named put reads the editor's store, not the system's.
    pub fn named_register(&self) -> Option<char> {
        match self.pending {
            Some(Pending::Named(name)) => Some(name),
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
    /// Keep one place on the jump list. Consecutive jumps from the same
    /// place are one entry, so a failed motion cannot fill the history.
    fn remember(&mut self, at: usize) {
        if self.jumps.last() == Some(&at) {
            return;
        }
        self.jumps.push(at);
        if self.jumps.len() > JUMP_LIMIT {
            self.jumps.remove(0);
        }
    }
    /// A jump begins here: the way forward is gone, as soon as the hand
    /// chooses a new destination instead of walking back.
    pub(crate) fn push_jump(&mut self, from: usize) {
        self.jumps_forward.clear();
        self.remember(from);
    }
    /// `C-o`, and the second `'` of `''`: go back one jump. The place being
    /// left is kept so `C-i` can come forward again.
    pub(crate) fn jump_older(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(at) = self.jumps.pop() else {
            return Outcome::Ignored;
        };
        self.jumps_forward.push(buffer.caret());
        let mark = buffer.mark();
        buffer.set_caret(at);
        if let Some(mark) = mark {
            buffer.set_mark(mark);
        }
        Outcome::Handled
    }
    /// `C-i`: come forward again, after a `C-o` walked back.
    pub(crate) fn jump_newer(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(at) = self.jumps_forward.pop() else {
            return Outcome::Ignored;
        };
        self.remember(buffer.caret());
        let mark = buffer.mark();
        buffer.set_caret(at);
        if let Some(mark) = mark {
            buffer.set_mark(mark);
        }
        Outcome::Handled
    }
    /// The table the current mode reads from.
    pub fn map(&self) -> KeyMap {
        match self.mode {
            Mode::Insert | Mode::Replace => insert(),
            Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock => normal(),
        }
    }
    /// The caret the host should draw. Which shape a mode wears is the
    /// editor's knowledge; the terminal that paints it is the host's.
    pub fn cursor_shape(&self) -> CursorShape {
        match self.mode {
            Mode::Insert => CursorShape::Bar,
            Mode::Replace => CursorShape::Underline,
            Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock => {
                CursorShape::Block
            }
        }
    }
    /// The selection a host should draw. A block is rows and columns, not a
    /// single character range, so a host that only knows one range must not
    /// try to paint a rectangle from [`Vim::selection`]-style answers.
    pub fn selection_shape(&self, buffer: &Buffer) -> SelectionShape {
        match self.mode {
            Mode::VisualBlock => {
                block_geometry(buffer).map_or(SelectionShape::None, |g| SelectionShape::Block {
                    first_line: g.0,
                    last_line: g.1,
                    first_column: g.2,
                    last_column: g.3,
                })
            }
            Mode::VisualLine => {
                self.marked_lines(buffer)
                    .map_or(SelectionShape::None, |(from, to)| SelectionShape::Lines {
                        from,
                        to,
                    })
            }
            Mode::Visual => match buffer.selection() {
                Some((from, to)) => SelectionShape::Characters { from, to },
                None => SelectionShape::None,
            },
            _ => SelectionShape::None,
        }
    }
}
