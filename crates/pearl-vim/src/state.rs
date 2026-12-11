//! The state a draft carries between keys, and the shape a host draws for a
//! live selection. Construction and accessors only; the key logic lives in
//! [`super::dispatch`] and the selection verbs in [`super::visual`].
use crate::*;
use crate::text::block_geometry;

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
}
