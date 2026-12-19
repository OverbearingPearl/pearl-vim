//! The live query and its two halves: `/` and `?` search, and `:s/old/new`
//! substitution. The query shape itself is `pearl_text`'s; this module only
//! drives it and writes matches back into the buffer.
use crate::motion::Motion;
use crate::text::{class, word_span};
use crate::*;

impl Vim {
    /// `:{line}`: put the caret on the first character of that line. Lines
    /// are counted from one, and a number past the end leaves the caret
    /// where it was. It is a jump, so `C-o` can walk back to the origin.
    pub(crate) fn goto_line(&mut self, line: usize, buffer: &mut Buffer) -> Outcome {
        let chars = buffer.chars_snapshot();
        let target = line.saturating_sub(1);
        let mut seen = 0;
        let mut start = 0;
        for (at, c) in chars.iter().enumerate() {
            if seen == target {
                start = at;
                break;
            }
            if *c == '\n' {
                seen += 1;
                start = at + 1;
                if seen == target {
                    break;
                }
            }
        }
        if seen != target {
            return Outcome::Ignored;
        }
        let from = buffer.caret();
        if start != from {
            self.push_jump(from);
            buffer.set_caret(start.min(chars.len()));
        }
        buffer.clear_mark();
        Outcome::Handled
    }
    /// `:` then `s`, `%s` or a line range then `/`: open a substitution.
    /// The range is measured once, before the live search moves the caret.
    pub(crate) fn begin_substitute(
        &mut self,
        all: bool,
        lines: Option<(usize, usize)>,
        buffer: &Buffer,
    ) -> Outcome {
        let Some(range) = substitute_span(all, lines, buffer) else {
            return Outcome::Ignored;
        };
        self.substitute_range = Some(range);
        self.query = Some(Query::new_replace(if all { ":%s/" } else { ":s/" }, false));
        self.query_origin = buffer.caret();
        self.in_replacement = false;
        self.in_flags = false;
        Outcome::Handled
    }

    /// One key in a substitution. The second slash moves the hand from the
    /// search half to the replacement; a third slash opens the flags; enter
    /// writes both into the draft.
    pub(crate) fn substitute_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        match key.code {
            Code::Enter => return self.apply_substitute(buffer),
            Code::Escape => return self.cancel_query(buffer),
            Code::Char('/') if !key.ctrl && !key.alt && !self.in_replacement => {
                self.in_replacement = true;
                return Outcome::Handled;
            }
            Code::Char('/') if !key.ctrl && !key.alt && !self.in_flags => {
                self.in_flags = true;
                return Outcome::Handled;
            }
            Code::Backspace => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_flags {
                    if !query.pop_flag() {
                        self.in_flags = false;
                    }
                } else if self.in_replacement {
                    query.pop_replacement();
                } else {
                    query.pop();
                }
            }
            Code::Char(c) if !key.ctrl && !key.alt => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_flags {
                    if !matches!(c, 'c' | 'g' | 'i' | 'I') {
                        return Outcome::Ignored;
                    }
                    query.push_flag(c);
                } else if self.in_replacement {
                    query.push_replacement(c);
                } else {
                    query.push(c);
                }
            }
            _ => return Outcome::Ignored,
        }
        if self.in_replacement || self.in_flags {
            Outcome::Handled
        } else {
            self.search_query(buffer)
        }
    }

    /// Write the replacement over every match in the measured range.
    /// Matches are found first and rewritten back to front, so one rewrite
    /// cannot move a range still to come. An empty search writes nothing.
    /// With the `c` flag the matches wait for y/n/a/q instead.
    pub(crate) fn apply_substitute(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.as_ref() else {
            return Outcome::Ignored;
        };
        let flags = query.flags().to_string();
        let insensitive = flags.contains('i') && !flags.contains('I');
        let needle = Needle::of_with(query.text(), insensitive);
        if query.text().is_empty() {
            self.query = None;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let replacement = query.replacement().unwrap_or("").to_string();
        let chars = buffer.chars_snapshot();
        let range = self
            .substitute_range
            .take()
            .unwrap_or_else(|| buffer.line_range(buffer.caret()));
        let matches = needle.find_matches(&chars[range.0..range.1]);
        if matches.is_empty() {
            self.query = None;
            self.in_replacement = false;
            self.in_flags = false;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let steps: Vec<ConfirmStep> = matches
            .into_iter()
            .map(|found| {
                let shifted = shift_match(&found, range.0);
                let replacement =
                    expand_replacement(&replacement, &chars, &shifted, ReplacementStyle::Vim);
                ConfirmStep {
                    from: shifted.from,
                    to: shifted.to,
                    replacement,
                }
            })
            .collect();
        let Some(query) = self.query.take() else {
            return Outcome::Ignored;
        };
        self.in_replacement = false;
        self.in_flags = false;
        let first_line = 1 + chars[..range.0].iter().filter(|c| **c == '\n').count();
        let last_line = 1 + chars[..range.1].iter().filter(|c| **c == '\n').count();
        let prefix = if range == (0, chars.len()) {
            "%".to_string()
        } else if first_line == last_line {
            String::new()
        } else {
            format!("{first_line},{last_line}")
        };
        let line = format!(
            "{prefix}s/{}/{}/{}",
            query.text(),
            replacement,
            query.flags()
        );
        self.remember_ex(&line);
        self.last_substitute = Some(query);
        if flags.contains('c') {
            self.substitute_confirm = Some(ConfirmState {
                steps,
                next: 0,
                delta: 0,
                origin: buffer.caret(),
            });
            buffer.clear_mark();
            return Outcome::Handled;
        }
        for step in steps.iter().rev() {
            buffer.cut(step.from, step.to);
            buffer.set_caret(step.from);
            buffer.insert(&step.replacement);
        }
        buffer.clear_mark();
        Outcome::Handled
    }

    /// One key while a `c` substitution waits: y writes, n skips, a or !
    /// writes the rest, l writes this one and stops, and q or escape stops.
    pub(crate) fn confirm_substitute_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        let Some(mut state) = self.substitute_confirm.take() else {
            return Outcome::Ignored;
        };
        let mut stop = false;
        match key.code {
            Code::Char('y' | 'Y') if !key.ctrl && !key.alt => {
                write_confirm_step(&mut state, buffer);
            }
            Code::Char('n' | 'N') if !key.ctrl && !key.alt => {
                state.next += 1;
            }
            Code::Char('a' | 'A' | '!') if !key.ctrl && !key.alt => {
                while state.next < state.steps.len() {
                    write_confirm_step(&mut state, buffer);
                }
                stop = true;
            }
            Code::Char('l' | 'L') if !key.ctrl && !key.alt => {
                write_confirm_step(&mut state, buffer);
                stop = true;
            }
            Code::Char('q' | 'Q') if !key.ctrl && !key.alt => {
                stop = true;
            }
            Code::Escape => {
                stop = true;
            }
            _ => {
                self.substitute_confirm = Some(state);
                return Outcome::Ignored;
            }
        }
        if stop || state.next >= state.steps.len() {
            buffer.clear_mark();
        } else {
            self.substitute_confirm = Some(state);
        }
        Outcome::Handled
    }

    /// `&` repeats the last substitution on the caret's line; `g&` on the
    /// whole draft.
    pub(crate) fn repeat_substitute(&mut self, whole: bool, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.last_substitute.clone() else {
            return Outcome::Ignored;
        };
        let chars = buffer.chars_snapshot();
        let range = if whole {
            (0, chars.len())
        } else {
            buffer.line_range(buffer.caret())
        };
        self.query = Some(query);
        self.substitute_range = Some(range);
        self.in_replacement = false;
        self.in_flags = false;
        self.apply_substitute(buffer)
    }

    /// Run one recalled Ex line: a line number, a range, or a full `:s`
    /// command from the history.
    pub(crate) fn execute_ex_line(&mut self, line: &str, buffer: &mut Buffer) -> Outcome {
        if line == "noh" || line == "nohlsearch" {
            self.highlight = false;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        if !line.is_empty() && line.chars().all(|c| c.is_ascii_digit()) {
            let target = line.parse::<usize>().unwrap_or(usize::MAX);
            self.remember_ex(line);
            return self.goto_line(target, buffer);
        }
        if let Some((_, last)) = parse_pair(line) {
            self.remember_ex(line);
            return self.goto_line(last, buffer);
        }
        if let Some((all, lines, verb)) = parse_line_command(line) {
            let chars = buffer.chars_snapshot();
            let span = if all {
                Some((0, chars.len()))
            } else if let Some((first, last)) = lines {
                line_span(&chars, first, last)
            } else {
                Some(buffer.line_range(buffer.caret()))
            };
            let Some((from, to)) = span else {
                return Outcome::Ignored;
            };
            let text: String = chars[from..to].iter().collect();
            if text.is_empty() {
                return Outcome::Ignored;
            }
            if verb == 'd' {
                buffer.cut(from, to);
                self.store_words(None, 'd', text, true, false);
                buffer.set_caret(from.min(buffer.len_chars()));
                buffer.clear_mark();
            } else {
                self.store_words(None, 'y', text, true, false);
            }
            self.remember_ex(line);
            return Outcome::Handled;
        }
        if let Some((all, lines, pattern, replacement, flags)) = parse_sub_line(line) {
            let mut query = Query::new_replace(if all { ":%s/" } else { ":s/" }, false);
            for c in pattern.chars() {
                query.push(c);
            }
            for c in replacement.chars() {
                query.push_replacement(c);
            }
            for c in flags.chars() {
                query.push_flag(c);
            }
            self.query = Some(query);
            self.substitute_range = substitute_span(all, lines, buffer);
            self.in_replacement = false;
            self.in_flags = false;
            return self.apply_substitute(buffer);
        }
        Outcome::Ignored
    }

    /// Add one finished Ex line to the history, newest last.
    pub(crate) fn remember_ex(&mut self, line: &str) {
        if line.is_empty() {
            return;
        }
        if self.ex_history.last().map(String::as_str) != Some(line) {
            self.ex_history.push(line.to_string());
            if self.ex_history.len() > QUERY_LIMIT {
                self.ex_history.remove(0);
            }
        }
        self.ex_history_at = self.ex_history.len();
    }

    /// Up and Down through the Ex history; an empty string is a fresh line.
    pub(crate) fn recall_ex(&mut self, older: bool) -> String {
        if self.ex_history.is_empty() {
            return String::new();
        }
        if older {
            if self.ex_history_at > 0 {
                self.ex_history_at -= 1;
            }
        } else if self.ex_history_at < self.ex_history.len() {
            self.ex_history_at += 1;
        }
        self.ex_history
            .get(self.ex_history_at)
            .cloned()
            .unwrap_or_default()
    }

    /// One key while a query is live. Letters grow the query, backspace takes
    /// one back, enter keeps the match and escape returns to where the hand
    /// began. Every change re-runs the search from the origin, so a shorter
    /// query finds the same first match a longer one did rather than drifting
    /// forward from wherever the caret had landed.
    pub(crate) fn query_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        if self
            .query
            .as_ref()
            .is_some_and(|q| q.replacement().is_some())
        {
            return self.substitute_key(key, buffer);
        }
        match key.code {
            Code::Enter => return self.confirm_query(buffer),
            Code::Escape => return self.cancel_query(buffer),
            Code::Char('p') if key.alt && !key.ctrl => return self.recall_query(true, buffer),
            Code::Char('n') if key.alt && !key.ctrl => return self.recall_query(false, buffer),
            Code::Backspace => {
                self.query.as_mut().expect("a query is live").pop();
            }
            Code::Char(c) if !key.ctrl && !key.alt => {
                self.query.as_mut().expect("a query is live").push(c);
            }
            _ => return Outcome::Ignored,
        }
        self.search_query(buffer)
    }
    /// Move the caret to the match and mark its range so the host can draw a
    /// highlight. A query with nothing typed leaves the caret where it was:
    /// an empty needle matches nothing.
    pub(crate) fn search_query(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.as_ref() else {
            return Outcome::Ignored;
        };
        if query.is_empty() {
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let chars = buffer.chars_snapshot();
        let needle = Needle::of(query.text());
        let Some((from, to)) = needle.find(&chars, self.query_origin, query.backward()) else {
            buffer.clear_mark();
            return Outcome::Handled;
        };
        buffer.set_caret(from);
        buffer.set_mark(to);
        Outcome::Handled
    }
    pub(crate) fn confirm_query(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.take() else {
            return Outcome::Ignored;
        };
        self.last_query = Some(query.clone());
        if !query.text().is_empty() && self.history.last() != Some(&query) {
            self.history.push(query);
            if self.history.len() > QUERY_LIMIT {
                self.history.remove(0);
            }
        }
        if buffer.caret() != self.query_origin {
            self.push_jump(self.query_origin);
        }
        buffer.clear_mark();
        Outcome::Handled
    }
    /// `M-p` and `M-n` walk the confirmed searches inside a live query. The
    /// recalled text replaces what was typed; the query's own prompt and
    /// direction stay, so recalling inside `?` keeps searching backwards.
    /// Stepping forward past the newest clears the text rather than running
    /// off the end.
    pub(crate) fn recall_query(&mut self, older: bool, buffer: &mut Buffer) -> Outcome {
        if self.history.is_empty() {
            return Outcome::Ignored;
        }
        if older {
            if self.history_at == 0 {
                return Outcome::Ignored;
            }
            self.history_at -= 1;
        } else {
            if self.history_at == self.history.len() {
                return Outcome::Ignored;
            }
            self.history_at += 1;
        }
        let query = self.query.as_mut().expect("a query is live");
        while !query.is_empty() {
            query.pop();
        }
        if self.history_at < self.history.len() {
            for c in self.history[self.history_at].text().chars() {
                query.push(c);
            }
        }
        self.search_query(buffer)
    }
    pub(crate) fn cancel_query(&mut self, buffer: &mut Buffer) -> Outcome {
        self.query = None;
        buffer.set_caret(self.query_origin);
        Outcome::Handled
    }
    /// `n` and `N`: repeat the last confirmed query, in the same direction or
    /// the other. The caret is the new origin, so each press walks to the next
    /// match without a query of its own.
    pub(crate) fn repeat_query(&mut self, same: bool, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.last_query.as_ref() else {
            return Outcome::Ignored;
        };
        let backward = if same {
            query.backward()
        } else {
            !query.backward()
        };
        let text = query.text().to_string();
        let chars = buffer.chars_snapshot();
        let needle = Needle::of(&text);
        let caret = buffer.caret();
        let from = if backward { caret } else { caret + 1 };
        let Some((start, to)) = needle.find(&chars, from, backward) else {
            return Outcome::Ignored;
        };
        self.push_jump(caret);
        buffer.set_caret(start);
        buffer.set_mark(to);
        // The match is briefly marked, then lifted: `n` is a motion, not a
        // selection the hand asked for.
        buffer.clear_mark();
        Outcome::Handled
    }
    /// `*` and `#`: search for the word under the caret, forward or back.
    /// The word becomes the last query, so `n` and `N` carry on from here.
    /// A count asks for that many matches. On a blank the next word is the
    /// one meant, the same word `w` would step onto.
    pub(crate) fn search_word(
        &mut self,
        backward: bool,
        whole_word: bool,
        buffer: &mut Buffer,
    ) -> Outcome {
        let times = self.take_count();
        let chars = buffer.chars_snapshot();
        let caret = buffer.caret();
        let at = if chars.get(caret).is_some_and(|c| class(*c) != 0) {
            caret
        } else {
            Motion::Word.at(&chars, caret)
        };
        if at >= chars.len() {
            return Outcome::Ignored;
        }
        let Some((from, to)) = word_span(&chars, at, true) else {
            return Outcome::Ignored;
        };
        if from == to {
            return Outcome::Ignored;
        }
        let word: String = chars[from..to].iter().collect();
        let mut query = Query::new(if backward { "?" } else { "/" }, backward);
        if whole_word {
            for c in format!("\\v\\b{}\\b", escape_lite(&word)).chars() {
                query.push(c);
            }
        } else {
            for c in word.chars() {
                query.push(c);
            }
        }
        self.last_query = Some(query.clone());
        let needle = Needle::of(query.text());
        let mut start = if backward { caret } else { caret + 1 };
        let mut found = None;
        for _ in 0..times {
            let Some((at, _)) = needle.find(&chars, start, backward) else {
                break;
            };
            found = Some(at);
            start = if backward { at } else { at + 1 };
        }
        let Some(at) = found else {
            return Outcome::Ignored;
        };
        self.push_jump(caret);
        buffer.set_caret(at);
        buffer.clear_mark();
        Outcome::Handled
    }

    fn next_match_span(&mut self, buffer: &Buffer) -> Option<(usize, usize)> {
        let query = self.last_query.as_ref()?;
        let needle = Needle::of(query.text());
        let chars = buffer.chars_snapshot();
        let backward = query.backward();
        let times = self.take_count();
        let mut from = buffer.caret();
        let mut found = None;
        for _ in 0..times {
            let Some((at, to)) = needle.find(&chars, from, backward) else {
                break;
            };
            found = Some((at, to));
            from = if backward { at } else { to };
            if backward && at == 0 {
                break;
            }
        }
        found
    }

    /// `gn`: mark the next match of the last search, entering Visual from
    /// Normal or extending the mark from Visual.
    pub(crate) fn goto_next_match(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some((from, to)) = self.next_match_span(buffer) else {
            return Outcome::Ignored;
        };
        if matches!(
            self.mode,
            Mode::Visual | Mode::VisualLine | Mode::VisualBlock
        ) {
            let mark = buffer.mark();
            buffer.set_caret(to);
            if let Some(anchor) = mark {
                buffer.set_mark(anchor);
            }
            self.mode = Mode::Visual;
            return Outcome::Handled;
        }
        self.push_jump(buffer.caret());
        self.mode = Mode::Visual;
        buffer.set_caret(to);
        buffer.set_mark(from);
        Outcome::Handled
    }

    /// `dgn`, `cgn`, `ygn` and the case verbs: act on the next match of the
    /// last search as one span.
    pub(crate) fn take_next_match(
        &mut self,
        verb: char,
        buffer: &mut Buffer,
        named: Option<char>,
    ) -> Outcome {
        let Some(span) = self.next_match_span(buffer) else {
            return Outcome::Ignored;
        };
        let chars = buffer.chars_snapshot();
        self.take_span(verb, buffer, named, &chars, span)
    }

    fn matches_for(&self, buffer: &Buffer, text: &str, folded: bool) -> Vec<(usize, usize)> {
        let revision = buffer.revision();
        {
            let cache = self.match_cache.borrow();
            if cache.revision == Some(revision) && cache.text == text && cache.folded == folded {
                return cache.matches.clone();
            }
        }
        let chars = buffer.chars_snapshot();
        let matches = Needle::of_with(text, folded).find_all(&chars);
        *self.match_cache.borrow_mut() = MatchCache {
            revision: Some(revision),
            text: text.to_string(),
            folded,
            matches: matches.clone(),
        };
        matches
    }

    /// The matches the host should paint: the live query while one is being
    /// typed, or the last confirmed search while highlighting is on.
    pub fn search_matches(&self, buffer: &Buffer) -> Vec<(usize, usize)> {
        if let Some(query) = &self.query {
            if query.is_empty() {
                return Vec::new();
            }
            return self.matches_for(buffer, query.text(), false);
        }
        if !self.highlight {
            return Vec::new();
        }
        let Some(query) = &self.last_query else {
            return Vec::new();
        };
        if query.is_empty() {
            return Vec::new();
        }
        self.matches_for(buffer, query.text(), false)
    }

    /// The Insert completion candidates, for a host that shows them.
    pub fn completion_says(&self) -> Option<String> {
        let state = self.insert_completion.as_ref()?;
        let list = state.candidates.join(" | ");
        Some(format!(
            "complete: {list} ({}/{})",
            state.at + 1,
            state.candidates.len()
        ))
    }

    /// Every match of the live query in the draft, as character ranges. A host
    /// draws these under the caret's current match; an empty or invalid query
    /// finds nothing.
    pub fn query_matches(&self, buffer: &Buffer) -> Vec<(usize, usize)> {
        let Some(query) = self.query.as_ref() else {
            return Vec::new();
        };
        if query.is_empty() {
            return Vec::new();
        }
        self.matches_for(buffer, query.text(), false)
    }

    /// Why the live query cannot be compiled, in words a host may print. A
    /// literal query has no error; only a refused `\v` pattern does.
    pub fn query_error(&self) -> Option<String> {
        let query = self.query.as_ref()?;
        let source = query.text().strip_prefix("\\v")?;
        Pattern::compile(source)
            .err()
            .map(|error| error.to_string())
    }

    /// The half-typed `:` command, for a host that draws it as a prompt.
    /// `Some(":")` is the colon before anything follows it.
    pub fn ex_input(&self) -> Option<String> {
        if let Some(state) = &self.substitute_confirm {
            return Some(format!(
                "replace? (y/n/a/q) {} of {}",
                state.next + 1,
                state.steps.len()
            ));
        }
        match &self.pending {
            Some(Pending::Ex(typed)) => Some(format!(":{typed}")),
            _ => None,
        }
    }
}

fn shift_match(found: &PatternMatch, by: usize) -> PatternMatch {
    PatternMatch {
        from: found.from + by,
        to: found.to + by,
        groups: found
            .groups
            .iter()
            .map(|group| group.map(|(from, to)| (from + by, to + by)))
            .collect(),
    }
}

fn parse_line_command(line: &str) -> Option<(bool, Option<(usize, usize)>, char)> {
    let mut chars = line.chars().rev();
    let verb = chars.next()?;
    if !matches!(verb, 'd' | 'y') {
        return None;
    }
    let prefix: String = chars.collect::<Vec<_>>().into_iter().rev().collect();
    if prefix.is_empty() {
        return Some((false, None, verb));
    }
    if prefix == "%" {
        return Some((true, None, verb));
    }
    if let Some(pair) = parse_pair(&prefix) {
        return Some((false, Some(pair), verb));
    }
    if prefix.chars().all(|c| c.is_ascii_digit()) {
        let line = prefix.parse::<usize>().ok()?;
        if line >= 1 {
            return Some((false, Some((line, line)), verb));
        }
    }
    None
}

pub(crate) fn parse_pair(text: &str) -> Option<(usize, usize)> {
    let (first, last) = text.split_once(',')?;
    let first = first.parse::<usize>().ok()?;
    let last = last.parse::<usize>().ok()?;
    (first >= 1 && last >= first).then_some((first, last))
}

fn line_span(chars: &[char], first: usize, last: usize) -> Option<(usize, usize)> {
    if first == 0 || last < first {
        return None;
    }
    let mut starts = vec![0usize];
    for (at, c) in chars.iter().enumerate() {
        if *c == '\n' {
            starts.push(at + 1);
        }
    }
    if first > starts.len() {
        return None;
    }
    let from = starts[first - 1];
    let to = if last < starts.len() {
        starts[last]
    } else if last == starts.len() {
        chars.len()
    } else {
        return None;
    };
    Some((from, to.min(chars.len())))
}

fn substitute_span(
    all: bool,
    lines: Option<(usize, usize)>,
    buffer: &Buffer,
) -> Option<(usize, usize)> {
    let chars = buffer.chars_snapshot();
    if all {
        Some((0, chars.len()))
    } else if let Some((first, last)) = lines {
        line_span(&chars, first, last)
    } else {
        Some(buffer.line_range(buffer.caret()))
    }
}

fn split_slash(text: &str) -> Option<(&str, &str)> {
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
        } else if c == '/' {
            return Some((&text[..at], &text[at + 1..]));
        }
    }
    None
}

type SubLine = (bool, Option<(usize, usize)>, String, String, String);

fn parse_sub_line(line: &str) -> Option<SubLine> {
    let mut rest = line;
    let mut all = false;
    let mut lines = None;
    if let Some(after) = rest.strip_prefix('%') {
        all = true;
        rest = after;
    } else if let Some(at) = rest.find('s') {
        let prefix = &rest[..at];
        if !prefix.is_empty() {
            lines = Some(parse_pair(prefix)?);
        }
        rest = &rest[at..];
    } else {
        return None;
    }
    let rest = rest.strip_prefix('s')?;
    let rest = rest.strip_prefix('/')?;
    let (pattern, rest) = split_slash(rest)?;
    let (replacement, flags) = split_slash(rest).unwrap_or((rest, ""));
    Some((
        all,
        lines,
        pattern.to_string(),
        replacement.to_string(),
        flags.to_string(),
    ))
}

fn write_confirm_step(state: &mut ConfirmState, buffer: &mut Buffer) {
    let Some(step) = state.steps.get(state.next) else {
        return;
    };
    let from = (step.from as isize + state.delta) as usize;
    let to = (step.to as isize + state.delta) as usize;
    let removed = step.to - step.from;
    let replacement = step.replacement.clone();
    let added = replacement.chars().count();
    buffer.cut(from, to);
    buffer.set_caret(from);
    buffer.insert(&replacement);
    state.delta += added as isize - removed as isize;
    state.next += 1;
}

fn escape_lite(word: &str) -> String {
    let mut out = String::new();
    for c in word.chars() {
        if matches!(
            c,
            '.' | '^'
                | '$'
                | '*'
                | '+'
                | '?'
                | '['
                | ']'
                | '{'
                | '}'
                | '('
                | ')'
                | '|'
                | '\\'
                | '/'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
