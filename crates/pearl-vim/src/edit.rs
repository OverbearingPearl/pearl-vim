//! The verbs that change words: operators, motions-as-targets, text objects,
//! blocks, case and indent. Every one of them answers one outcome and leaves
//! the caret where a hand would expect it.
use crate::motion::Motion;
use crate::text::*;
use crate::*;

impl Vim {
    /// `C-n` and `C-p` in Insert: walk the words in the draft that begin
    /// with the word before the caret. The first press completes from the
    /// draft's words; another press cycles, forward or back.
    pub(crate) fn complete_insert(&mut self, backwards: bool, buffer: &mut Buffer) -> Outcome {
        if let Some(mut state) = self.insert_completion.take() {
            let len = state.candidates.len();
            if len == 0 {
                return Outcome::Ignored;
            }
            state.at = if backwards {
                (state.at + len - 1) % len
            } else {
                (state.at + 1) % len
            };
            let candidate = state.candidates[state.at].clone();
            buffer.cut(state.start, buffer.caret());
            buffer.set_caret(state.start);
            buffer.insert(&candidate);
            self.insert_completion = Some(state);
            return Outcome::Handled;
        }
        let chars: Vec<char> = buffer.text().chars().collect();
        let caret = buffer.caret().min(chars.len());
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        let mut start = caret;
        while start > 0 && word_char(chars[start - 1]) {
            start -= 1;
        }
        if start == caret {
            return Outcome::Ignored;
        }
        let prefix: String = chars[start..caret].iter().collect();
        let mut candidates = Vec::new();
        let mut at = 0;
        while at < chars.len() {
            if !word_char(chars[at]) {
                at += 1;
                continue;
            }
            let run_start = at;
            while at < chars.len() && word_char(chars[at]) {
                at += 1;
            }
            let word: String = chars[run_start..at].iter().collect();
            if word != prefix && word.starts_with(&prefix) && !candidates.contains(&word) {
                candidates.push(word);
            }
        }
        if candidates.is_empty() {
            return Outcome::Ignored;
        }
        if backwards {
            candidates.reverse();
        }
        let candidate = candidates[0].clone();
        buffer.cut(start, caret);
        buffer.set_caret(start);
        buffer.insert(&candidate);
        self.insert_completion = Some(InsertCompletion {
            start,
            prefix,
            candidates,
            at: if backwards { 0 } else { 0 },
        });
        Outcome::Handled
    }

    /// `gj` and `gk`: move by displayed rows after wrapping at the host's
    /// width, keeping the screen column where possible.
    pub(crate) fn display_move(&mut self, down: bool, buffer: &mut Buffer) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let len = chars.len();
        let width = self.width.max(1);
        let times = self.take_count();
        let mut rows: Vec<(usize, usize)> = Vec::new();
        let mut row_start = 0usize;
        let mut used = 0usize;
        for (at, c) in chars.iter().enumerate() {
            if *c == '\n' {
                rows.push((row_start, at));
                row_start = at + 1;
                used = 0;
                continue;
            }
            let cells = unicode_width::UnicodeWidthChar::width(*c)
                .unwrap_or(1)
                .max(1);
            if used > 0 && used + cells > width {
                rows.push((row_start, at));
                row_start = at;
                used = 0;
            }
            used += cells;
        }
        rows.push((row_start, len));
        if rows.is_empty() {
            return Outcome::Ignored;
        }
        let caret = buffer.caret().min(len);
        let mut row_at = rows.len() - 1;
        for (index, (start, end)) in rows.iter().enumerate() {
            if caret >= *start && caret < *end {
                row_at = index;
                break;
            }
            if caret == *end {
                row_at = index;
                if rows.get(index + 1).is_some_and(|next| next.0 == caret) {
                    row_at = index + 1;
                }
                break;
            }
        }
        let (row_start, _) = rows[row_at];
        let visual_col = |from: usize, to: usize| -> usize {
            chars[from..to.min(len)]
                .iter()
                .map(|c| {
                    if *c == '\n' {
                        0
                    } else {
                        unicode_width::UnicodeWidthChar::width(*c)
                            .unwrap_or(1)
                            .max(1)
                    }
                })
                .sum()
        };
        let desired = self
            .desired_visual
            .unwrap_or_else(|| visual_col(row_start, caret));
        let mut target_row = row_at;
        for _ in 0..times {
            if down {
                if target_row + 1 < rows.len() {
                    target_row += 1;
                } else {
                    break;
                }
            } else if target_row > 0 {
                target_row -= 1;
            } else {
                break;
            }
        }
        if target_row == row_at {
            return Outcome::Ignored;
        }
        let (start, end) = rows[target_row];
        let mut at = start;
        let mut cells = 0usize;
        while at < end && chars[at] != '\n' {
            let cell = unicode_width::UnicodeWidthChar::width(chars[at])
                .unwrap_or(1)
                .max(1);
            if cells + cell > desired {
                break;
            }
            cells += cell;
            at += 1;
        }
        let mark = buffer.mark();
        buffer.set_caret(at);
        if let Some(anchor) = mark {
            buffer.set_mark(anchor);
        }
        self.desired_visual = Some(desired);
        Outcome::Handled
    }

    /// `C-a` in Insert: put back the text typed in the last Insert session.
    pub(crate) fn insert_last_text(&mut self, buffer: &mut Buffer) -> Outcome {
        if self.last_insert.is_empty() {
            return Outcome::Ignored;
        }
        let text = self.last_insert.clone();
        buffer.insert(&text);
        Outcome::Handled
    }

    /// `j`, `k`, `gj` and `gk`: move by logical lines while trying to keep
    /// the column the hand started in, even across shorter lines.
    pub(crate) fn vertical_move(&mut self, down: bool, buffer: &mut Buffer) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let times = self.take_count();
        let mut caret = buffer.caret();
        let (start, _) = buffer.line_range(caret);
        let column = self.desired_col.unwrap_or(caret.saturating_sub(start));
        let mut moved = false;
        for _ in 0..times {
            let (line_start, line_end) = buffer.line_range(caret);
            if down {
                if line_end >= chars.len() {
                    break;
                }
                let next_start = line_end;
                let mut next_end = next_start;
                while next_end < chars.len() && chars[next_end] != '\n' {
                    next_end += 1;
                }
                caret = next_start + column.min(next_end - next_start);
                moved = true;
            } else {
                if line_start == 0 {
                    break;
                }
                let previous_end = line_start - 1;
                let mut previous_start = previous_end;
                while previous_start > 0 && chars[previous_start - 1] != '\n' {
                    previous_start -= 1;
                }
                caret = previous_start + column.min(previous_end - previous_start);
                moved = true;
            }
        }
        if !moved {
            return Outcome::Ignored;
        }
        self.desired_col = Some(column);
        let mark = buffer.mark();
        buffer.set_caret(caret);
        if let Some(anchor) = mark {
            buffer.set_mark(anchor);
        }
        Outcome::Handled
    }

    /// `C-y` and `C-e` in Insert: put the character at the caret's column
    /// from the line above or below at the caret.
    pub(crate) fn insert_line_char(&mut self, buffer: &mut Buffer, above: bool) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let caret = buffer.caret();
        let (start, end) = buffer.line_range(caret);
        let column = caret.saturating_sub(start);
        let (target_start, target_end) = if above {
            if start == 0 {
                return Outcome::Ignored;
            }
            let previous_end = start - 1;
            let mut previous_start = previous_end;
            while previous_start > 0 && chars[previous_start - 1] != '\n' {
                previous_start -= 1;
            }
            (previous_start, previous_end)
        } else {
            if end >= chars.len() {
                return Outcome::Ignored;
            }
            let next_start = end;
            let mut next_end = next_start;
            while next_end < chars.len() && chars[next_end] != '\n' {
                next_end += 1;
            }
            (next_start, next_end)
        };
        if column >= target_end.saturating_sub(target_start) {
            return Outcome::Ignored;
        }
        let c = chars[target_start + column].to_string();
        buffer.insert(&c);
        Outcome::Handled
    }

    /// `g;` and `g,`: walk older or newer changes.
    pub(crate) fn change_jump(&mut self, newer: bool, buffer: &mut Buffer) -> Outcome {
        if self.change_marks.is_empty() {
            return Outcome::Ignored;
        }
        if newer {
            if self.change_at + 1 >= self.change_marks.len() {
                return Outcome::Ignored;
            }
            self.change_at += 1;
        } else {
            if self.change_at == 0 {
                return Outcome::Ignored;
            }
            self.change_at -= 1;
        }
        let at = self.change_marks[self.change_at];
        let from = buffer.caret();
        self.push_jump(from);
        buffer.set_caret(at.min(buffer.len_chars()));
        buffer.clear_mark();
        Outcome::Handled
    }

    /// `C-w` in Insert: take the word before the caret away, with the blanks
    /// between them, stopping at the line's start.
    pub(crate) fn insert_kill_word(&mut self, buffer: &mut Buffer) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let caret = buffer.caret();
        let mut at = caret;
        while at > 0 && chars[at - 1] != '\n' && chars[at - 1].is_whitespace() {
            at -= 1;
        }
        while at > 0 && chars[at - 1] != '\n' && !chars[at - 1].is_whitespace() {
            at -= 1;
        }
        if at == caret {
            return Outcome::Ignored;
        }
        buffer.cut(at, caret);
        Outcome::Handled
    }

    /// `C-u` in Insert: take everything from the line's first character to
    /// the caret away, leaving the break and the lines above it alone.
    pub(crate) fn insert_kill_to_start(&mut self, buffer: &mut Buffer) -> Outcome {
        let caret = buffer.caret();
        let (start, _) = buffer.line_range(caret);
        if start == caret {
            return Outcome::Ignored;
        }
        buffer.cut(start, caret);
        Outcome::Handled
    }

    /// `C-t` and `C-d` in Insert: add one indent unit to the caret's line, or
    /// take one away where there is one. The caret keeps its place in the
    /// words, moving with them as far as the text allows.
    pub(crate) fn insert_indent(&mut self, buffer: &mut Buffer, add: bool) -> Outcome {
        let caret = buffer.caret();
        let (start, _) = buffer.line_range(caret);
        if add {
            let unit = SHIFT.chars().count();
            buffer.set_caret(start);
            buffer.insert(SHIFT);
            buffer.set_caret((caret + unit).min(buffer.len_chars()));
            return Outcome::Handled;
        }
        let chars: Vec<char> = buffer.text().chars().collect();
        let mut remove = 0;
        if chars.get(start) == Some(&'\t') {
            remove = 1;
        } else {
            let limit = SHIFT.chars().count();
            while remove < limit && chars.get(start + remove) == Some(&' ') {
                remove += 1;
            }
        }
        if remove == 0 {
            return Outcome::Ignored;
        }
        buffer.cut(start, start + remove);
        buffer.set_caret(caret.saturating_sub(remove).min(buffer.len_chars()));
        Outcome::Handled
    }

    /// `C-r{name}` in Insert: put the register's words into the draft at the
    /// caret. A macro register contributes the characters it recorded, the
    /// same way vim treats a macro as text when it is inserted.
    pub(crate) fn insert_register(&mut self, name: char, buffer: &mut Buffer) -> Outcome {
        let Some(register) = self.registers.get(&name).cloned() else {
            return Outcome::Ignored;
        };
        let text = match register.text() {
            Some(text) => text.to_string(),
            None => {
                let mut words = String::new();
                for key in register.keys().unwrap_or(&[]) {
                    if let Code::Char(c) = key.code {
                        if !key.ctrl && !key.alt {
                            words.push(c);
                        }
                    }
                }
                words
            }
        };
        if text.is_empty() {
            return Outcome::Ignored;
        }
        buffer.insert(&text);
        Outcome::Handled
    }

    /// `f`, `F`, `t` and `T`: look for a character on this line only. A mark
    /// that was planted is kept, because a find does not end a selection.
    pub(crate) fn find(
        &mut self,
        target: char,
        backwards: bool,
        till: bool,
        buffer: &mut Buffer,
    ) -> Outcome {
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
    pub(crate) fn repeat_find(&mut self, same: bool, buffer: &mut Buffer) -> Outcome {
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
    /// `r{char}`: write the character under the caret, and as many after it as
    /// the count says, without leaving normal mode.
    pub(crate) fn replace(&mut self, c: char, buffer: &mut Buffer) -> Outcome {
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
    /// One key while Replace mode is live. Escape leaves the mode, Backspace
    /// steps back over what was covered without taking it, a character writes
    /// over the one under the caret, and the map's keys still move the caret.
    pub(crate) fn replace_key(&mut self, key: Key, buffer: &mut Buffer, map: &KeyMap) -> Outcome {
        if key.code == Code::Escape {
            self.mode = Mode::Normal;
            return Outcome::Handled;
        }
        if key.code == Code::Backspace {
            buffer.left();
            return Outcome::Handled;
        }
        if let Some(command) = map.on(key) {
            return self.run(command, buffer, None);
        }
        match key.code {
            Code::Char(c) if !key.ctrl && !key.alt => self.replace_over(c, buffer),
            _ => Outcome::Ignored,
        }
    }
    /// Write one character over the one under the caret and step past it. A
    /// line break is not a character to cover: at the edge of a line the new
    /// character is added before the break, and at the end of the draft it is
    /// simply written. Either way the caret ends one place further on.
    pub(crate) fn replace_over(&mut self, c: char, buffer: &mut Buffer) -> Outcome {
        let at = buffer.caret();
        let chars: Vec<char> = buffer.text().chars().collect();
        match chars.get(at) {
            None => buffer.insert(&c.to_string()),
            Some('\n') => {
                buffer.set_caret(at);
                buffer.insert(&c.to_string());
            }
            Some(_) => {
                buffer.cut(at, at + 1);
                buffer.set_caret(at);
                buffer.insert(&c.to_string());
            }
        }
        Outcome::Handled
    }
    /// `s`: take the characters under the caret and start writing in their
    /// place, which is `x` and `i` in one key.
    pub(crate) fn substitute(&mut self, buffer: &mut Buffer, named: Option<char>) -> Outcome {
        let times = self.take_count();
        let at = buffer.caret();
        let end = (at + times).min(buffer.len_chars());
        let text = buffer.cut(at, end);
        buffer.set_caret(at);
        if !text.is_empty() {
            self.store_words(named, 'c', text, false, false);
        }
        self.mode = Mode::Insert;
        Outcome::Handled
    }
    /// `>>` and `<<`: add or take one indent unit from whole lines. In normal
    /// mode a count names that many lines from the caret; a marked range
    /// hands over every line it touches instead. Four spaces are one unit,
    /// and a tab counts as one too when it is taken back.
    pub(crate) fn shift_lines(&mut self, direction: char, buffer: &mut Buffer) -> Outcome {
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
        } else if self.mode == Mode::VisualBlock {
            let Some((first_line, last_line, _, _)) = block_geometry(buffer) else {
                return Outcome::Ignored;
            };
            (first_line..=last_line)
                .filter_map(|line| line_bounds(&chars, line).map(|(start, _)| start))
                .collect()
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
    pub(crate) fn line_starts(&self, chars: &[char], from: usize, to: usize) -> Vec<usize> {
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
    /// `C-a` / `C-x`: add to or take from the number at or after the caret.
    /// The first run of digits on the caret's line is the target; a minus
    /// directly before it makes it negative. The run keeps its width, so a
    /// leading zero survives, and a count is the amount added. With no number
    /// on the line nothing is written.
    pub(crate) fn increment(&mut self, buffer: &mut Buffer, amount: isize) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let caret = buffer.caret().min(chars.len());
        let (line_start, line_end) = buffer.line_range(caret);
        let mut tokens: Vec<(usize, usize, usize, usize, bool, bool, bool)> = Vec::new();
        let mut scan = line_start;
        while scan < line_end {
            let c = chars[scan];
            let hex = c == '0'
                && matches!(chars.get(scan + 1), Some('x' | 'X'))
                && chars.get(scan + 2).is_some_and(|c| c.is_ascii_hexdigit());
            if !c.is_ascii_digit() && !hex {
                scan += 1;
                continue;
            }
            if hex {
                let upper = chars[scan + 1] == 'X';
                let digits_start = scan + 2;
                let mut end = digits_start;
                while end < line_end && chars[end].is_ascii_hexdigit() {
                    end += 1;
                }
                tokens.push((scan, end, digits_start, end, true, upper, true));
                scan = end;
                continue;
            }
            if !c.is_ascii_digit() {
                scan += 1;
                continue;
            }
            let digits_start = scan;
            let mut end = scan;
            while end < line_end && chars[end].is_ascii_digit() {
                end += 1;
            }
            tokens.push((scan, end, digits_start, end, false, false, false));
            scan = end;
        }
        let token = tokens
            .iter()
            .find(|(start, end, ..)| *start <= caret && caret < *end)
            .or_else(|| tokens.iter().find(|(start, ..)| *start >= caret))
            .or_else(|| tokens.last());
        let Some(&(start, end, digits_start, digits_end, is_hex, upper, _)) = token else {
            return Outcome::Ignored;
        };
        let negative = start > line_start && chars[start - 1] == '-';
        let from = if negative { start - 1 } else { start };
        let digits: String = chars[digits_start..digits_end].iter().collect();
        let value = if is_hex {
            isize::from_str_radix(&digits, 16).unwrap_or(0)
        } else {
            digits.parse::<isize>().unwrap_or(0)
        };
        let next = if negative {
            value.saturating_sub(amount)
        } else {
            value.saturating_add(amount)
        };
        let width = digits_end - digits_start;
        let text = if is_hex {
            let mut body = if next < 0 {
                format!("-0x{:0>width$x}", next.unsigned_abs(), width = width)
            } else {
                format!("0x{:0>width$x}", next, width = width)
            };
            if upper {
                body = body.to_uppercase();
            }
            body
        } else if next < 0 {
            let body = next.unsigned_abs().to_string();
            format!("-{:0>width$}", body, width = width.saturating_sub(1))
        } else {
            format!("{:0>width$}", next, width = width)
        };
        buffer.cut(from, end);
        buffer.set_caret(from);
        buffer.insert(&text);
        // Leave the caret on the number, as vim does, so a replay of `C-a`
        // finds the same run instead of starting past it at the line's end.
        buffer.set_caret(from + text.chars().count().saturating_sub(1));
        Outcome::Handled
    }

    /// `gJ` removes only breaks. Replace through the last break in one
    /// edit so undo restores all the lines and the original caret.
    pub(crate) fn join_raw(&mut self, buffer: &mut Buffer) -> Outcome {
        let breaks = self.take_count().max(2) - 1;
        let at = buffer.caret();
        let mut chars = buffer.text().chars().skip(at);
        let mut joined = String::new();
        for _ in 0..breaks {
            loop {
                match chars.next() {
                    Some('\n') => break,
                    Some(c) => joined.push(c),
                    None => return Outcome::Ignored,
                }
            }
        }
        buffer.set_mark(at + joined.chars().count() + breaks);
        buffer.insert(&joined);
        Outcome::Handled
    }
    /// `J`: the next line joins this one, its indent gone and one space in its
    /// place, unless this line already ends in a space.
    pub(crate) fn join(&mut self, buffer: &mut Buffer) -> Outcome {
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
    pub(crate) fn toggle_case(&mut self, buffer: &mut Buffer) -> Outcome {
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
    pub(crate) fn take_to_line_end(
        &mut self,
        buffer: &mut Buffer,
        named: Option<char>,
        then: bool,
    ) -> Outcome {
        let text = buffer.kill_to_end();
        if !text.is_empty() {
            self.store_words(named, 'd', text, false, false);
        }
        if then {
            self.mode = Mode::Insert;
        }
        Outcome::Handled
    }
    /// `dw`, `cw`, `yw`, `d$` and the rest: one operator, one motion, and a
    /// count that asks for the motion again.
    pub(crate) fn take_motion(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
        motion: Motion,
    ) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let span = motion.span(&chars, buffer.caret(), self.take_count(), verb == 'c');
        self.take_span(verb, buffer, named, &chars, span)
    }
    /// The words a verb takes, between two boundaries already known. A
    /// motion hands us the caret and its end; a text object hands us the
    /// whole span, neither end depending on which way the caret faced.
    pub(crate) fn take_span(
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
        self.store_words(named, verb, text, false, false);
        if verb == 'c' {
            self.mode = Mode::Insert;
        }
        Outcome::Handled
    }
    /// `%`: hop to the other half of the pair the caret is sitting on. A
    /// symbol with no match is left alone. A count is spent rather than
    /// obeyed: vim's count here means a file percentage, which is not a
    /// thing a draft has.
    pub(crate) fn jump_pair(&mut self, buffer: &mut Buffer) -> Outcome {
        let _ = self.take_count();
        let chars: Vec<char> = buffer.text().chars().collect();
        let Some(target) = pair_partner(&chars, buffer.caret()) else {
            return Outcome::Ignored;
        };
        self.push_jump(buffer.caret());
        buffer.set_caret(target);
        Outcome::Handled
    }
    /// `i` and `a` after a verb: `iw`/`aw` take the word under the caret
    /// with or without a blank around it; `ip`/`ap` take the paragraph of
    /// non-blank lines, with or without the blank that follows it; a paired
    /// object (`"`, `'`, `(`, `[`, `{`) takes what is inside the pair or the
    /// pair as well. A count repeats the object, so `d2aw` takes two words
    /// and their blanks.
    pub(crate) fn take_object(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
        inner: bool,
        object: char,
    ) -> Outcome {
        let count = self.take_count();
        let mut outcome = Outcome::Ignored;
        let times = if object == 'W' || verb == 'v' {
            1
        } else {
            count
        };
        for _ in 0..times {
            let chars: Vec<char> = buffer.text().chars().collect();
            let Some(span) = object_span(&chars, buffer.caret(), object, inner, count) else {
                break;
            };
            if verb == 'v' {
                buffer.set_caret(span.1);
                buffer.set_mark(span.0);
                return Outcome::Handled;
            }
            outcome = self.take_span(verb, buffer, named, &chars, span);
            if matches!(outcome, Outcome::Ignored) || verb == 'c' {
                break;
            }
        }
        outcome
    }
    /// `dd`, `cc`, `yy`: the marked words when one is marked, the line the
    /// caret is on otherwise. One operator, one target, in that order.
    pub(crate) fn take_line(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        // A count before a line verb takes that many lines, which is what
        // `3dd` means; a marked run is one action and ignores it.
        let times = self.take_count();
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
        .unwrap_or_else(|| crate::put::lines(buffer, times));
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
            if self.mode == Mode::Normal {
                buffer.clear_mark();
            } else {
                buffer.set_caret(from);
            }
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
        self.store_words(named, verb, text, linewise, false);
        Outcome::Handled
    }
    /// Normal `x` and `X` stop at a line boundary even with a large count.
    /// The cut itself supplies the register, in reading order either way.
    pub(crate) fn erase(
        &mut self,
        buffer: &mut Buffer,
        named: Option<char>,
        count: usize,
        back: bool,
    ) -> Outcome {
        let at = buffer.caret();
        let chars = buffer.text().chars();
        let (from, to) = if back {
            let start = at.saturating_sub(count);
            let width = chars
                .skip(start)
                .take(at - start)
                .fold(0, |n, c| if c == '\n' { 0 } else { n + 1 });
            (at - width, at)
        } else {
            let width = chars
                .skip(at)
                .take(count)
                .take_while(|&c| c != '\n')
                .count();
            (at, at + width)
        };
        if from == to {
            return Outcome::Ignored;
        }
        let text = buffer.cut(from, to);
        self.store_words(named, 'd', text, false, false);
        Outcome::Handled
    }
    /// `d`, `c`, `y` and the case verbs over a rectangle. Columns are taken
    /// from the smallest to the largest one the block covers; lines shorter
    /// than the block simply have nothing to take. The register holds the
    /// rows in draft order, separated by breaks, as a block does.
    pub(crate) fn take_block(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        let Some((first_line, last_line, first_col, last_col)) = block_geometry(buffer) else {
            return Outcome::Ignored;
        };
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
            let extent =
                crate::put::Extent::Block(last_line - first_line + 1, last_col - first_col + 1);
            let replacement = (verb != 'y').then_some("");
            if let Some(Register::Words { text, .. }) =
                crate::put::edit_rows(buffer, replacement, false, false, 1, Some(extent))
            {
                self.store_words(named, verb, text, false, true);
            }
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
    /// `I` or `A` over a block: collect the words to write, then put the same
    /// string before or after the block on every line when escape arrives.
    pub(crate) fn begin_block_insert(&mut self, which: char, buffer: &mut Buffer) -> Outcome {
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
    /// `o` in a block: the anchor and the active corner trade places, so a
    /// motion runs from the other end of the rectangle.
    pub(crate) fn swap_block_corner(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(anchor) = buffer.mark() else {
            return Outcome::Ignored;
        };
        let caret = buffer.caret();
        buffer.set_caret(anchor);
        buffer.set_mark(caret);
        Outcome::Handled
    }
    /// The span a `ys` motion covers, from the caret to where the motion
    /// lands, in ascending order.
    pub(crate) fn surround_motion_span(
        &mut self,
        c: char,
        buffer: &Buffer,
    ) -> Option<(usize, usize)> {
        let motion = Motion::target(c)?;
        let chars: Vec<char> = buffer.text().chars().collect();
        Some(motion.span(&chars, buffer.caret(), self.take_count(), false))
    }
    /// The span a `ys` text object covers: word, paragraph or a paired run.
    pub(crate) fn surround_object_span(
        &mut self,
        object: char,
        inner: bool,
        buffer: &Buffer,
    ) -> Option<(usize, usize)> {
        let chars: Vec<char> = buffer.text().chars().collect();
        object_span(&chars, buffer.caret(), object, inner, self.take_count())
    }
    /// `ys`: put a pair of delimiters around a measured span. The closing
    /// half is written first so the opening one's position cannot move.
    pub(crate) fn surround_add(
        &mut self,
        from: usize,
        to: usize,
        (open, close): (char, char),
        buffer: &mut Buffer,
    ) -> Outcome {
        if from == to {
            return Outcome::Ignored;
        }
        buffer.set_caret(to);
        buffer.insert(&close.to_string());
        buffer.set_caret(from);
        buffer.insert(&open.to_string());
        buffer.set_caret(from);
        Outcome::Handled
    }
    /// The delimiters of the pair at the caret, including both halves: the
    /// span a `ds` or `cs` rewrites.
    fn surround_pair_span(&self, pair: (char, char), buffer: &Buffer) -> Option<(usize, usize)> {
        let chars: Vec<char> = buffer.text().chars().collect();
        paired_span(&chars, buffer.caret(), pair.0, pair.1, false)
    }
    /// `ds`: take both halves of the pair at the caret away. The later half
    /// is taken first so the earlier one's position cannot move.
    pub(crate) fn surround_delete(&mut self, pair: (char, char), buffer: &mut Buffer) -> Outcome {
        let Some((from, to)) = self.surround_pair_span(pair, buffer) else {
            return Outcome::Ignored;
        };
        if to <= from + 1 {
            return Outcome::Ignored;
        }
        buffer.cut(to - 1, to);
        buffer.cut(from, from + 1);
        buffer.set_caret(from);
        Outcome::Handled
    }
    /// `cs`: take the old pair's halves away and write the new ones in their
    /// place. Both halves are rewritten back to front.
    pub(crate) fn surround_change(
        &mut self,
        old: (char, char),
        new: (char, char),
        buffer: &mut Buffer,
    ) -> Outcome {
        let Some((from, to)) = self.surround_pair_span(old, buffer) else {
            return Outcome::Ignored;
        };
        if to <= from + 1 {
            return Outcome::Ignored;
        }
        buffer.cut(to - 1, to);
        buffer.cut(from, from + 1);
        buffer.set_caret(to - 2);
        buffer.insert(&new.1.to_string());
        buffer.set_caret(from);
        buffer.insert(&new.0.to_string());
        buffer.set_caret(from);
        Outcome::Handled
    }

    /// `gq`: fold the words of `from..to` into lines that fit the width. The
    /// span is replaced in one edit -- one step of the buffer's undo -- and
    /// the caret lands on the first word, past its indent. If the words
    /// already fit, nothing is written.
    pub(crate) fn reflow_span(
        &mut self,
        buffer: &mut Buffer,
        (from, to): (usize, usize),
    ) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let (from, to) = (from.min(chars.len()), to.min(chars.len()));
        if from >= to {
            return Outcome::Ignored;
        }
        let Some(filled) = reflow(&chars[from..to], self.width) else {
            return Outcome::Ignored;
        };
        let indent = filled.chars().take_while(|c| c.is_whitespace()).count();
        let landing = from + indent.min(filled.chars().count());
        // A span that already fits is left alone, so a `gq` on tidy words
        // writes nothing and adds no step to the undo.
        if filled == chars[from..to].iter().collect::<String>() {
            buffer.set_caret(landing);
            return Outcome::Handled;
        }
        buffer.set_caret(to);
        buffer.set_mark(from);
        // insert() replaces the selection in one remembered edit.
        buffer.insert(&filled);
        buffer.set_caret(landing);
        Outcome::Handled
    }

    /// The lines `gq` covers when no motion or object was given: the one the
    /// caret is on, in visual mode the marked run, and with a count that many
    /// lines down from the caret's.
    pub(crate) fn reflow_lines(&mut self, buffer: &mut Buffer) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        if chars.is_empty() {
            return Outcome::Ignored;
        }
        let span = if self.mode == Mode::VisualLine || self.mode == Mode::Visual {
            if let Some((from, to)) = self.marked_lines(buffer) {
                (from, to)
            } else if let Some((from, to)) = buffer.selection() {
                (from, to)
            } else {
                return Outcome::Ignored;
            }
        } else {
            let count = self.take_count();
            let from = line_start(&chars, buffer.caret());
            let mut to = line_end(&chars, from);
            for _ in 1..count {
                let next = (to + 1).min(chars.len());
                if next >= chars.len() {
                    break;
                }
                to = line_end(&chars, next);
            }
            (from, to)
        };
        let outcome = self.reflow_span(buffer, span);
        if self.mode != Mode::Normal {
            self.mode = Mode::Normal;
            buffer.clear_mark();
            self.leave_lines();
        }
        outcome
    }

    /// `gq` with a motion: the words between the caret and where the motion
    /// lands. A count repeats the motion the way an operator's does.
    pub(crate) fn reflow_motion(&mut self, buffer: &mut Buffer, motion: Motion) -> Outcome {
        let chars: Vec<char> = buffer.text().chars().collect();
        let span = motion.span(&chars, buffer.caret(), self.take_count(), false);
        self.reflow_span(buffer, span)
    }

    /// `gq` with an object: `ip`/`ap` take the paragraph of non-blank lines,
    /// `iw`/`aw` the word. The span comes from the same measurement an
    /// operator uses, but the words are reflowed rather than taken away.
    pub(crate) fn reflow_object(
        &mut self,
        buffer: &mut Buffer,
        inner: bool,
        object: char,
    ) -> Outcome {
        let count = self.take_count();
        let mut outcome = Outcome::Ignored;
        let times = if object == 'W' { 1 } else { count };
        for _ in 0..times {
            let chars: Vec<char> = buffer.text().chars().collect();
            let Some(span) = object_span(&chars, buffer.caret(), object, inner, count) else {
                break;
            };
            outcome = self.reflow_span(buffer, span);
            if matches!(outcome, Outcome::Ignored) {
                break;
            }
        }
        outcome
    }
}
