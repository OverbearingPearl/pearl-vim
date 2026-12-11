//! Vim's own words: a word is a class of characters, not the plain field's
//! whitespace-delimited token. Motions answer where a caret lands.
use crate::text::{class, line_end, line_start, paragraph_backward, paragraph_forward};

/// A target a verb takes. Vim's words are not the plain field's words: a run
/// of letters, digits and underscores is one, a run of any other non-blank is
/// another, and the blanks between them are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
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
    /// `}`: the first line of the next paragraph.
    ParagraphForward,
    /// `{`: the first line of the previous paragraph.
    ParagraphBackward,
}

impl Motion {
    pub(crate) fn at(self, chars: &[char], from: usize) -> usize {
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
            Motion::ParagraphForward => paragraph_forward(chars, from),
            Motion::ParagraphBackward => paragraph_backward(chars, from),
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
