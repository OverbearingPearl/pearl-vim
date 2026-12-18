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
        let chars: Vec<char> = buffer.text().chars().collect();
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
    /// `:` then `s` or `%s` then `/`: open a substitution. The search half
    /// shows its matches as a plain query does; the replacement half waits
    /// until enter writes it into the chosen stretch.
    pub(crate) fn begin_substitute(&mut self, all: bool, buffer: &mut Buffer) -> Outcome {
        self.query = Some(Query::new_replace(if all { ":%s/" } else { ":s/" }, false));
        self.query_origin = buffer.caret();
        self.substitute_all = all;
        self.in_replacement = false;
        Outcome::Handled
    }
    /// One key in a substitution. The second slash moves the hand from the
    /// search half to the replacement; enter writes both into the draft.
    pub(crate) fn substitute_key(&mut self, key: Key, buffer: &mut Buffer) -> Outcome {
        match key.code {
            Code::Enter => return self.apply_substitute(buffer),
            Code::Escape => return self.cancel_query(buffer),
            Code::Char('/') if !key.ctrl && !key.alt && !self.in_replacement => {
                self.in_replacement = true;
                return Outcome::Handled;
            }
            Code::Backspace => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_replacement {
                    query.pop_replacement();
                } else {
                    query.pop();
                }
            }
            Code::Char(c) if !key.ctrl && !key.alt => {
                let query = self.query.as_mut().expect("a query is live");
                if self.in_replacement {
                    query.push_replacement(c);
                } else {
                    query.push(c);
                }
            }
            _ => return Outcome::Ignored,
        }
        if self.in_replacement {
            Outcome::Handled
        } else {
            self.search_query(buffer)
        }
    }
    /// Write the replacement over every match in the caret's line, or over
    /// the whole draft for `:%s`. Matches are found first and rewritten back
    /// to front, so one rewrite cannot move a range still to come. An empty
    /// search writes nothing.
    pub(crate) fn apply_substitute(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(query) = self.query.as_ref() else {
            return Outcome::Ignored;
        };
        let needle = Needle::of(query.text());
        let replacement = query.replacement().unwrap_or("").to_string();
        if matches!(&needle, Needle::Literal(empty) if empty.is_empty()) {
            self.query = None;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        let chars: Vec<char> = buffer.text().chars().collect();
        let (start, end) = if self.substitute_all {
            (0, chars.len())
        } else {
            buffer.line_range(buffer.caret())
        };
        let spans = needle.find_all(&chars[start..end]);
        if spans.is_empty() {
            self.query = None;
            buffer.clear_mark();
            return Outcome::Handled;
        }
        for (from, to) in spans.into_iter().rev() {
            buffer.cut(start + from, start + to);
            buffer.set_caret(start + from);
            buffer.insert(&replacement);
        }
        self.query = None;
        buffer.clear_mark();
        Outcome::Handled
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
        let chars: Vec<char> = buffer.text().chars().collect();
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
        let chars: Vec<char> = buffer.text().chars().collect();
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
    pub(crate) fn search_word(&mut self, backward: bool, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let chars: Vec<char> = buffer.text().chars().collect();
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
        for c in word.chars() {
            query.push(c);
        }
        self.last_query = Some(query);
        let needle: Vec<char> = word.chars().collect();
        let mut start = if backward { caret } else { caret + 1 };
        let mut found = None;
        for _ in 0..times {
            let Some((at, _)) = find(&chars, &needle, start, backward) else {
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
        let chars: Vec<char> = buffer.text().chars().collect();
        Needle::of(query.text()).find_all(&chars)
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
        match &self.pending {
            Some(Pending::Ex(typed)) => Some(format!(":{typed}")),
            _ => None,
        }
    }
}
