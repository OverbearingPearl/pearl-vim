//! Clipboard operations. A put replaces its target in one buffer edit, even
//! when the user asks for several copies or marks a rectangle.
use crate::text::{block_geometry, line_bounds, line_column, line_end};
use crate::*;
use std::borrow::Cow;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Extent {
    Characters(usize),
    Lines(usize),
    Block(usize, usize),
}

/// A counted line operator consumes one contiguous span, not a succession of
/// single-line registers. Stop at the end even for a saturated count.
pub(crate) fn lines(buffer: &Buffer, count: usize) -> (usize, usize) {
    let (from, mut to) = buffer.line_range(buffer.caret());
    if count > 1 {
        let mut left = count - 1;
        for c in buffer.text().chars().skip(to) {
            to += 1;
            if c == '\n' {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
        }
    }
    (from, to)
}

impl Vim {
    pub(crate) fn clipboard_selection(
        &mut self,
        command: Command,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        let verb = if command == Command::CopySelection {
            'y'
        } else {
            'd'
        };
        match self.mode {
            Mode::VisualBlock => self.take_block(verb, buffer, named),
            Mode::Visual | Mode::VisualLine => self.take_line(verb, buffer, named),
            _ => {
                let Some((from, to)) = buffer.selection() else {
                    return Outcome::Ignored;
                };
                let text = if verb == 'y' {
                    buffer.text().chars().skip(from).take(to - from).collect()
                } else {
                    buffer.cut(from, to)
                };
                self.store_words(named, verb, text, false, false);
                Outcome::Handled
            }
        }
    }

    pub(crate) fn put_extent(&self, buffer: &Buffer) -> Option<Extent> {
        match self.mode {
            Mode::Visual => Some(Extent::Characters(
                buffer.caret().abs_diff(buffer.mark()?).max(1),
            )),
            Mode::VisualLine => {
                let (from, to) = self.marked_lines(buffer)?;
                let rows = buffer
                    .text()
                    .chars()
                    .skip(from)
                    .take(to - from)
                    .filter(|&c| c == '\n')
                    .count();
                let partial = to == buffer.len_chars() && !buffer.text().ends_with('\n');
                Some(Extent::Lines((rows + usize::from(partial)).max(1)))
            }
            Mode::VisualBlock => {
                let (top, bottom, left, right) = block_geometry(buffer)?;
                Some(Extent::Block(bottom - top + 1, right - left + 1))
            }
            _ => None,
        }
    }

    pub(crate) fn put(
        &mut self,
        before: bool,
        named: Option<char>,
        buffer: &mut Buffer,
    ) -> Outcome {
        let name = named.unwrap_or(UNNAMED);
        let name = if self.registers.contains_key(&name) {
            name
        } else {
            name.to_ascii_lowercase()
        };
        if matches!(self.registers.get(&name), Some(Register::Keys(_))) {
            return self.play(name, buffer);
        }
        let count = self.take_count();
        let Some(Register::Words {
            text,
            linewise,
            block,
        }) = self.registers.get(&name)
        else {
            return Outcome::Ignored;
        };
        let extent = if self.repeating {
            self.last_put
        } else {
            self.put_extent(buffer)
        };
        // Counts saturate at usize::MAX. Bound the expansion, including a
        // character register copied into every row of a visual rectangle.
        let copies = match extent {
            Some(Extent::Block(height, _)) if !block => count.saturating_mul(height),
            _ => count,
        };
        if text.is_empty() || (copies > 1 && text.len().saturating_mul(copies) > 64 * 1024 * 1024) {
            return Outcome::Ignored;
        }
        let replaced = if matches!(extent, Some(Extent::Block(..)))
            || (*block && extent.is_none() && self.mode == Mode::Normal)
        {
            edit_rows(buffer, Some(text), *block, before, count, extent)
        } else {
            let words = if count == 1 {
                Cow::Borrowed(text.as_str())
            } else {
                Cow::Owned(text.repeat(count))
            };
            if matches!(self.mode, Mode::Insert | Mode::Replace) {
                buffer.insert(&words);
                return Outcome::Handled;
            }
            put_words(buffer, words, *linewise, before, extent)
        };
        if !before {
            if let Some(words) = replaced {
                self.registers.insert(UNNAMED, words);
            }
        }
        self.mode = Mode::Normal;
        self.leave_lines();
        Outcome::Handled
    }
}

fn put_words(
    buffer: &mut Buffer,
    mut words: Cow<'_, str>,
    linewise: bool,
    before: bool,
    extent: Option<Extent>,
) -> Option<Register> {
    let mut at = buffer.caret();
    let mut replaced = None;
    let whole = matches!(extent, Some(Extent::Lines(_)));
    if let Some(extent) = extent {
        let (from, to) = match extent {
            Extent::Lines(n) => buffer.selection().unwrap_or_else(|| lines(buffer, n)),
            Extent::Characters(n) => buffer
                .selection()
                .unwrap_or((at, (at + n).min(buffer.len_chars()))),
            Extent::Block(..) => return None,
        };
        at = from;
        if !before {
            let mut text: String = buffer.text().chars().skip(from).take(to - from).collect();
            if whole && !text.ends_with('\n') {
                text.push('\n');
            }
            replaced = Some(Register::Words {
                text,
                linewise: whole,
                block: false,
            });
        }
        if whole && !linewise && (to < buffer.len_chars() || buffer.text().ends_with('\n')) {
            words.to_mut().push('\n');
        }
        if linewise && !whole {
            words.to_mut().insert(0, '\n');
            at += 1;
        }
        buffer.set_caret(from);
        buffer.set_mark(to);
    } else if linewise {
        let (from, to) = buffer.line_range(at);
        let below_end = !before && to == buffer.len_chars() && !buffer.text().ends_with('\n');
        at = if before { from } else { to };
        buffer.set_caret(at);
        if below_end {
            words.to_mut().insert(0, '\n');
            if words.ends_with('\n') {
                words.to_mut().pop();
            }
            at += 1;
        }
    } else if !buffer.has_mark()
        && !before
        && matches!(buffer.text().chars().nth(at), Some(c) if c != '\n')
    {
        at += 1;
        buffer.set_caret(at);
    }
    buffer.insert(&words);
    if linewise || whole {
        let first = words.trim_start_matches('\n');
        buffer.set_caret(at + first.chars().take_while(|&c| c == ' ' || c == '\t').count());
    } else if words.as_bytes().contains(&b'\n') {
        buffer.set_caret(at);
    } else {
        buffer.left();
    }
    replaced
}

/// Assemble the touched rows once. Inserting each row separately would copy
/// the entire draft into undo history for every row of the block.
/// No replacement means copy; an empty replacement means cut.
pub(crate) fn edit_rows(
    buffer: &mut Buffer,
    replacement: Option<&str>,
    block: bool,
    before: bool,
    count: usize,
    extent: Option<Extent>,
) -> Option<Register> {
    let text = replacement.unwrap_or_default();
    let chars = buffer.chars_snapshot();
    let (mut line, mut column) = line_column(&chars, buffer.caret());
    let (height, width) = if let Some(Extent::Block(height, width)) = extent {
        if let Some((top, _, left, _)) = block_geometry(buffer) {
            line = top;
            column = left;
        }
        (height, width)
    } else {
        column += usize::from(!before);
        (text.split('\n').count(), 0)
    };
    let (mut start, end) = line_bounds(&chars, line)?;
    let first = (start + column).min(end);
    let mut rows = text.split('\n');
    let mut output = String::new();
    let mut removed = String::new();
    let mut last = first;
    for row in 0..height {
        let end = line_end(&chars, start);
        let from = (start + column).min(end);
        let to = (from + width).min(end);
        if replacement.is_some() {
            output.extend(&chars[last..from]);
        }
        let piece = if block {
            rows.next().unwrap_or_default()
        } else {
            text
        };
        if !piece.is_empty() {
            for _ in 0..count {
                output.push_str(piece);
            }
        }
        if !before && width > 0 {
            if row > 0 {
                removed.push('\n');
            }
            removed.extend(&chars[from..to]);
        }
        last = to;
        if end == chars.len() {
            break;
        }
        start = end + 1;
    }
    buffer.set_caret(first);
    if replacement.is_some() {
        buffer.set_mark(last);
        buffer.insert(&output);
        buffer.set_caret(first);
    }
    (width > 0 && !before).then_some(Register::Words {
        text: removed,
        linewise: false,
        block: true,
    })
}
