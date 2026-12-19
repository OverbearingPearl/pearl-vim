//! Vim's own words: a word is a class of characters, not the plain field's
//! whitespace-delimited token. Motions answer where a caret lands.
use crate::text::{class, line_end, line_start, paragraph_backward, paragraph_forward};

/// A target a verb takes. Vim's words are not the plain field's words: a run
/// of letters, digits and underscores is one, a run of any other non-blank is
/// another, and the blanks between them are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
    Word,
    BigWord,
    BigWordBack,
    BigWordEnd,
    Left,
    Right,
    WordBack,
    WordEnd,
    LineStart,
    LineEnd,
    FirstNonBlank,
    /// `}`: the first line of the next paragraph.
    ParagraphForward,
    /// `{`: the first line of the previous paragraph.
    ParagraphBackward,
    /// `)`: the start of the next sentence.
    SentenceForward,
    /// `(`: the start of the previous sentence.
    SentenceBackward,
    /// `+`: the first non-blank of the next line.
    NextLineStart,
    /// `-`: the first non-blank of the previous line.
    PrevLineStart,
}

impl Motion {
    pub(crate) fn target(key: char) -> Option<Self> {
        Some(match key {
            'w' => Self::Word,
            'W' => Self::BigWord,
            'b' => Self::WordBack,
            'B' => Self::BigWordBack,
            'e' => Self::WordEnd,
            'E' => Self::BigWordEnd,
            'h' => Self::Left,
            'l' => Self::Right,
            '$' => Self::LineEnd,
            '^' => Self::FirstNonBlank,
            '0' => Self::LineStart,
            '{' => Self::ParagraphBackward,
            '}' => Self::ParagraphForward,
            '(' => Self::SentenceBackward,
            ')' => Self::SentenceForward,
            '+' => Self::NextLineStart,
            '-' => Self::PrevLineStart,
            _ => return None,
        })
    }

    /// Measure before editing: a counted operator writes one register and
    /// makes one cut. Only the last step has operator-specific boundaries.
    pub(crate) fn span(
        self,
        chars: &[char],
        from: usize,
        times: usize,
        change: bool,
    ) -> (usize, usize) {
        let mut at = from;
        for _ in 1..times {
            let next = self.at(chars, at);
            if next == at {
                break;
            }
            at = next;
        }
        let mut to = self.at(chars, at);
        if matches!(self, Self::WordEnd | Self::BigWordEnd) {
            to = (to + 1).min(chars.len());
        } else if matches!(self, Self::Word | Self::BigWord) && at < chars.len() {
            // cw and cW leave following blanks; dw and dW leave the break.
            if change && !chars[from].is_whitespace() {
                while to > at && chars[to - 1].is_whitespace() {
                    to -= 1;
                }
            }
            if let Some(break_at) = chars[at..to].iter().position(|&c| c == '\n') {
                if break_at > 0 {
                    to = at + break_at;
                }
            }
        }
        (from.min(to), from.max(to))
    }

    pub(crate) fn at(self, chars: &[char], from: usize) -> usize {
        let len = chars.len();
        let from = from.min(len);
        let class = if matches!(self, Self::BigWord | Self::BigWordBack | Self::BigWordEnd) {
            crate::text::big_class
        } else {
            class
        };
        match self {
            Motion::Left => {
                if from > 0 && chars[from - 1] != '\n' {
                    from - 1
                } else {
                    from
                }
            }
            Motion::Right => {
                if from < len && chars[from] != '\n' {
                    from + 1
                } else {
                    from
                }
            }
            Motion::Word | Motion::BigWord => {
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
            Motion::WordBack | Motion::BigWordBack => {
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
            Motion::WordEnd | Motion::BigWordEnd => {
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
            Motion::ParagraphForward => paragraph_forward(chars, from),
            Motion::ParagraphBackward => paragraph_backward(chars, from),
            Motion::SentenceForward => crate::text::sentence_forward(chars, from),
            Motion::SentenceBackward => crate::text::sentence_backward(chars, from),
            Motion::NextLineStart => {
                let end = line_end(chars, from);
                if end >= len {
                    len
                } else {
                    let mut at = end + 1;
                    while at < len && matches!(chars[at], ' ' | '\t') {
                        at += 1;
                    }
                    at
                }
            }
            Motion::PrevLineStart => {
                let start = line_start(chars, from);
                if start == 0 {
                    0
                } else {
                    let prev_end = start - 1;
                    let mut at = line_start(chars, prev_end);
                    while at < prev_end && matches!(chars[at], ' ' | '\t') {
                        at += 1;
                    }
                    at
                }
            }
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
