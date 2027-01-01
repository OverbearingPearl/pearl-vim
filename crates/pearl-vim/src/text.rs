//! Character-level algorithms shared by the verbs: pairing, word and
//! paragraph spans, line and block geometry, case, and block insertion. No
//! editor state here -- only slices of `char` and absolute positions.
use pearl_text::{Buffer, Outcome};
use unicode_width::UnicodeWidthChar;

/// The columns a run of characters takes on a screen. A wide glyph -- most
/// CJK characters, for one -- costs two, and a zero-width one costs nothing.
pub(crate) fn display_width(chars: &[char]) -> usize {
    chars
        .iter()
        .map(|&c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum()
}

/// Reflow the words of a span into lines no wider than `width` columns. The
/// leading horizontal space of the first line is the indent of every line;
/// words are separated by one space, so no line ends in one. Every kind of
/// whitespace -- space, tab and break alike -- is a word boundary, which is
/// what makes a paragraph written over several lines fold into one. A span
/// holding no word has no reflow.
pub(crate) fn reflow(chars: &[char], width: usize) -> Option<String> {
    // The leading spaces are an indent every line keeps. The trailing
    // whitespace -- spaces and, for a paragraph or a line mark, its final
    // break -- is a boundary the caller owns; folding it into the words would
    // glue the next line on. So only the middle is folded.
    let mut indent_end = 0;
    while indent_end < chars.len() && matches!(chars[indent_end], ' ' | '\t') {
        indent_end += 1;
    }
    let indent: String = chars[..indent_end].iter().collect();
    let room = width
        .saturating_sub(display_width(&chars[..indent_end]))
        .max(1);

    let mut fold_end = chars.len();
    while fold_end > indent_end && chars[fold_end - 1].is_whitespace() {
        fold_end -= 1;
    }
    let tail: String = chars[fold_end..].iter().collect();

    let mut words = Vec::new();
    let mut at = indent_end;
    while at < fold_end {
        while at < fold_end && chars[at].is_whitespace() {
            at += 1;
        }
        let from = at;
        while at < fold_end && !chars[at].is_whitespace() {
            at += 1;
        }
        if from < at {
            words.push((from, at));
        }
    }
    if words.is_empty() {
        return None;
    }

    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for (from, to) in words {
        let word: String = chars[from..to].iter().collect();
        let wide = display_width(&chars[from..to]);
        if line.is_empty() {
            line = word;
            used = wide;
        } else if used + 1 + wide <= room {
            line.push(' ');
            line.push_str(&word);
            used += 1 + wide;
        } else {
            lines.push(format!("{indent}{line}"));
            line = word;
            used = wide;
        }
    }
    lines.push(format!("{indent}{line}{tail}"));
    Some(lines.join("\n"))
}

/// The pairs vim's `%` and the paired text objects know about.
pub(crate) const PAIRS: [(char, char); 5] =
    [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];

/// The pair a surround delimiter names. Either half may be typed: `(` and
/// `)` both mean the parenthesis pair, while a quote names itself.
pub(crate) fn pair_for(c: char) -> Option<(char, char)> {
    match c {
        'b' => Some(('(', ')')),
        'B' => Some(('{', '}')),
        _ => PAIRS
            .iter()
            .copied()
            .find(|&(open, close)| c == open || c == close),
    }
}

/// The other half of the pair under the caret. For an opener we look
/// ahead, for a closer we look back; a symmetric quote standing on the
/// symbol finds the next one, or the previous when there is no next.
pub(crate) fn pair_partner(chars: &[char], caret: usize) -> Option<usize> {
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
pub(crate) fn paired_span(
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
    Some(if inner {
        (left + 1, right)
    } else {
        (left, right + 1)
    })
}

/// The same object can be marked, edited, reflowed or surrounded.
pub(crate) fn object_span(
    chars: &[char],
    caret: usize,
    object: char,
    inner: bool,
    count: usize,
) -> Option<(usize, usize)> {
    match object {
        'w' => word_span(chars, caret, inner),
        'W' => big_word_span(chars, caret, inner, count),
        'p' => paragraph_span(chars, caret, inner),
        's' => sentence_span(chars, caret, inner),
        _ => {
            let (open, close) = pair_for(object)?;
            paired_span(chars, caret, open, close, inner)
        }
    }
}

/// The word under the caret. `iw` is just that run of characters. `aw`
/// takes one blank with it: the one after when there is one, otherwise the
/// one before. On a blank the object is that run of blanks, which is what
/// vim's `iw` does too.
pub(crate) fn word_span(chars: &[char], caret: usize, inner: bool) -> Option<(usize, usize)> {
    run_span(chars, caret, inner, class)
}

pub(crate) fn big_class(c: char) -> u8 {
    u8::from(!c.is_whitespace())
}

/// Inner WORDs count intervening blanks as a run; around WORDs include
/// the blanks with the preceding run instead.
pub(crate) fn big_word_span(
    chars: &[char],
    caret: usize,
    inner: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let (mut from, mut to) = run_span(chars, caret, true, big_class)?;
    let starts_blank = chars[caret].is_whitespace();
    let mut runs = if inner {
        count
    } else {
        count.saturating_mul(2)
    };
    while runs > 1 && to < chars.len() && chars[to] != '\n' {
        let blank = chars[to].is_whitespace();
        while to < chars.len() && chars[to] != '\n' && chars[to].is_whitespace() == blank {
            to += 1;
        }
        runs -= 1;
    }
    // No trailing blanks on this line: use the ones before the WORD.
    if !inner && !starts_blank && runs == 2 {
        while from > 0 && chars[from - 1] != '\n' && chars[from - 1].is_whitespace() {
            from -= 1;
        }
    }
    Some((from, to))
}

fn run_span(
    chars: &[char],
    caret: usize,
    inner: bool,
    class: fn(char) -> u8,
) -> Option<(usize, usize)> {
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
pub(crate) fn line_column(chars: &[char], at: usize) -> (usize, usize) {
    let at = at.min(chars.len());
    let line = chars[..at].iter().filter(|&&c| c == '\n').count();
    let start = chars[..at]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    (line, at - start)
}

/// The character bounds of line `line`, with its break excluded.
pub(crate) fn line_bounds(chars: &[char], line: usize) -> Option<(usize, usize)> {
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
pub(crate) fn block_geometry(buffer: &Buffer) -> Option<(usize, usize, usize, usize)> {
    let anchor = buffer.mark()?;
    let caret = buffer.caret();
    let chars = buffer.chars_snapshot();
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
pub(crate) fn paragraph_span(chars: &[char], caret: usize, inner: bool) -> Option<(usize, usize)> {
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
pub(crate) fn turn_case_span(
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
/// The first character of the next paragraph: the first non-blank line below
/// the one holding `from`, with its blank lines skipped. No next paragraph
/// means the end of the draft. A blank line holds nothing but whitespace.
pub(crate) fn paragraph_forward(chars: &[char], from: usize) -> usize {
    let from = from.min(chars.len());
    let mut line = line_end(chars, from);
    while line < chars.len() {
        let next = line + 1;
        let end = line_end(chars, next);
        if chars[next..end].iter().any(|c| !c.is_whitespace()) {
            return next;
        }
        line = end;
    }
    chars.len()
}

/// The first character of the previous paragraph: the first non-blank line
/// above the one holding `from`, with its blank lines skipped. No previous
/// paragraph means the start of the draft.
pub(crate) fn paragraph_backward(chars: &[char], from: usize) -> usize {
    let from = from.min(chars.len());
    let mut line = line_start(chars, from);
    while line > 0 {
        let prev_end = line - 1;
        let prev_start = line_start(chars, prev_end);
        if chars[prev_start..prev_end]
            .iter()
            .any(|c| !c.is_whitespace())
        {
            return prev_start;
        }
        line = prev_start;
    }
    0
}

/// A character's vim class. `w`, `b`, `e` and the word objects walk runs of
/// one class, and the classes are vim's `charclass()`: the script decides.
pub(crate) fn class(c: char) -> u8 {
    crate::class::class(c)
}

pub(crate) fn line_start(chars: &[char], from: usize) -> usize {
    let mut at = from.min(chars.len());
    while at > 0 && chars[at - 1] != '\n' {
        at -= 1;
    }
    at
}

pub(crate) fn line_end(chars: &[char], from: usize) -> usize {
    let mut at = from.min(chars.len());
    while at < chars.len() && chars[at] != '\n' {
        at += 1;
    }
    at
}

/// Where a block caret may rest on its line. Insert's bar stands between
/// characters, even after the last one; a block covers one, so a caret that
/// reached a break or the end of the draft is pulled back to the last
/// character. An empty line has no character to cover, so its caret stays
/// where the break is.
pub(crate) fn hold_on_line(text: &str, at: usize) -> usize {
    let mut chars = text.chars();
    if at > 0 && chars.nth(at - 1) != Some('\n') && matches!(chars.next(), None | Some('\n')) {
        at - 1
    } else {
        at
    }
}

fn sentence_stop(c: char) -> bool {
    matches!(c, '.' | '!' | '?')
}

/// Where the sentence beginning at or after `from` ends: just after its
/// closing stop, or at the end of the draft when there is none. A stop inside
/// a word or before a letter does not close a sentence.
pub(crate) fn sentence_end(chars: &[char], from: usize) -> usize {
    let mut at = from.min(chars.len());
    while at < chars.len() {
        if sentence_stop(chars[at]) {
            let after = at + 1;
            if after == chars.len() || chars[after].is_whitespace() {
                return after;
            }
        }
        at += 1;
    }
    chars.len()
}

/// Where the sentence holding `from` starts: just after the previous closing
/// stop, at its first non-blank.
pub(crate) fn sentence_start(chars: &[char], from: usize) -> usize {
    let from = from.min(chars.len());
    let mut at = from;
    while at > 0 {
        at -= 1;
        if sentence_stop(chars[at]) {
            let after = at + 1;
            if after < chars.len() && !chars[after].is_whitespace() {
                continue;
            }
            if chars[after..from].iter().all(|c| c.is_whitespace()) {
                if from < chars.len() && !chars[from].is_whitespace() {
                    let mut start = after;
                    while start < chars.len() && chars[start].is_whitespace() {
                        start += 1;
                    }
                    return start.min(from);
                }
                continue;
            }
            let mut start = after;
            while start < chars.len() && chars[start].is_whitespace() {
                start += 1;
            }
            return start.min(from);
        }
    }
    let mut start = 0;
    while start < chars.len() && chars[start].is_whitespace() {
        start += 1;
    }
    start
}

/// The sentence the caret sits in. `is` leaves trailing whitespace out; `as`
/// takes it along, as vim's sentence objects do.
pub(crate) fn sentence_span(chars: &[char], caret: usize, inner: bool) -> Option<(usize, usize)> {
    if chars.is_empty() {
        return None;
    }
    let at = caret.min(chars.len().saturating_sub(1));
    let from = sentence_start(chars, at);
    let mut to = sentence_end(chars, from);
    if inner {
        while to > from && chars[to - 1].is_whitespace() {
            to -= 1;
        }
    } else {
        while to < chars.len() && chars[to].is_whitespace() {
            to += 1;
        }
    }
    (from < to).then_some((from, to))
}

/// `)` or `(`: the next or previous sentence's first non-blank.
pub(crate) fn sentence_forward(chars: &[char], from: usize) -> usize {
    let len = chars.len();
    let from = from.min(len);
    if from >= len {
        return len;
    }
    let mut at = sentence_end(chars, from);
    while at < len && chars[at].is_whitespace() {
        at += 1;
    }
    at.min(len)
}

pub(crate) fn sentence_backward(chars: &[char], from: usize) -> usize {
    let from = from.min(chars.len());
    if from == 0 {
        return 0;
    }
    let current = sentence_start(chars, from);
    if current < from {
        return current;
    }
    if current == 0 {
        return 0;
    }
    sentence_start(chars, current - 1)
}
