//! Registers that hold recorded keys, and `.` which replays the last change.
//! A macro that submits to the host stops, and one that plays itself stops at
//! the depth limit.
use crate::*;

impl Vim {
    /// Put words from outside the editor into the unnamed register, so the
    /// next `p` pastes them exactly as it would paste a `y` or a `d`. The
    /// surface calls this for text it read off the system clipboard: the
    /// editor keeps owning how a paste lands, and the host never has to know
    /// what linewise means. A linewise feed without a trailing break gets
    /// one, the same way a yank of whole lines does.
    pub fn feed_words(&mut self, words: &str, linewise: bool) {
        let mut text = words.to_string();
        if linewise && !text.ends_with('\n') {
            text.push('\n');
        }
        self.registers.insert(
            UNNAMED,
            Register::Words {
                text,
                linewise,
                block: false,
            },
        );
    }

    /// Begin recording into a register. The keys start arriving with the next
    /// one, which is why the `q` that started this was not recorded.
    pub(crate) fn record(&mut self, name: char) -> Outcome {
        self.recording = Some((name, Vec::new()));
        Outcome::Handled
    }
    /// Stop recording and keep what was typed.
    pub(crate) fn stop_recording(&mut self) -> Outcome {
        let Some((name, keys)) = self.recording.take() else {
            return Outcome::Ignored;
        };
        self.registers.insert(name, Register::Keys(keys));
        Outcome::Handled
    }
    /// `@a`: play a register. `@@` plays the one played last.
    pub(crate) fn play(&mut self, name: char, buffer: &mut Buffer) -> Outcome {
        let times = self.take_count();
        let mut outcome = Outcome::Ignored;
        for _ in 0..times {
            outcome = self.play_once(name, buffer);
            if matches!(outcome, Outcome::Host(_)) || matches!(outcome, Outcome::Ignored) {
                break;
            }
        }
        outcome
    }
    pub(crate) fn play_once(&mut self, name: char, buffer: &mut Buffer) -> Outcome {
        let name = if name == '@' {
            match self.last_played {
                Some(last) => last,
                None => return Outcome::Ignored,
            }
        } else {
            name
        };
        let Some(Register::Keys(keys)) = self.registers.get(&name).cloned() else {
            return Outcome::Ignored;
        };
        self.last_played = Some(name);
        self.replay(&keys, buffer)
    }
    /// Feed recorded keys back through the door they came in by. A command
    /// meant for the host ends the replay: a macro that submits a task is a
    /// task nobody asked for.
    pub(crate) fn replay(&mut self, keys: &[Key], buffer: &mut Buffer) -> Outcome {
        if self.depth >= REPLAY_LIMIT {
            return Outcome::Ignored;
        }
        self.depth += 1;
        let mut outcome = Outcome::Ignored;
        for key in keys {
            // A key may change the mode (an insert finishes on escape), and
            // the next key must be read in the table for the mode it is now in.
            let current = self.map();
            outcome = self.handle(*key, buffer, &current);
            if matches!(outcome, Outcome::Host(_)) {
                break;
            }
        }
        self.depth -= 1;
        outcome
    }
    /// `.`: play back the keys of the last change. A count typed before the
    /// dot takes the place of the one the change was made with, so `2.` after
    /// `3dw` deletes two words and not six. The replay goes through the same
    /// door a hand does, and is marked so its keys are not a new change.
    pub(crate) fn repeat_change(&mut self, buffer: &mut Buffer) -> Outcome {
        if self.last_change.is_empty() {
            return Outcome::Ignored;
        }
        let override_count = if self.count > 0 {
            Some(self.take_count())
        } else {
            self.count = 0;
            None
        };
        let mut keys = self.last_change.clone();
        if override_count.is_some() {
            // The count sits at the front of the keys the change recorded.
            // Drop it so the new one is the only number the replay sees.
            while matches!(
                keys.first().map(|key| key.code),
                Some(Code::Char('0'..='9'))
            ) {
                keys.remove(0);
            }
        }
        self.repeating = true;
        if let Some(count) = override_count {
            self.count = count;
        }
        let outcome = self.replay(&keys, buffer);
        self.repeating = false;
        outcome
    }
}
