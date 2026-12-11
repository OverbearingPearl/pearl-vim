//! Live selections: character, whole-line and block. This module owns the
//! anchor bookkeeping that a buffer alone cannot express, and the `gv`
//! snapshot that brings the last selection back.
use crate::*;

impl Vim {
    /// Refresh what `gv` will bring back, but only while a selection is live.
    /// Called at the top of every key so the last snapshot is the one taken
    /// just before an escape or an operator cleared the mark.
    pub(crate) fn remember_visual(&mut self, buffer: &Buffer) {
        match self.mode {
            Mode::Visual => {
                if let Some(anchor) = buffer.mark() {
                    self.last_visual = Some(LastVisual::Characters {
                        anchor,
                        caret: buffer.caret(),
                    });
                }
            }
            Mode::VisualLine => {
                if let (Some(anchor), Some(caret)) = (self.line_anchor, self.cursor) {
                    self.last_visual = Some(LastVisual::Lines { anchor, caret });
                }
            }
            Mode::VisualBlock => {
                if let Some(anchor) = buffer.mark() {
                    self.last_visual = Some(LastVisual::Block {
                        anchor,
                        caret: buffer.caret(),
                    });
                }
            }
            _ => {}
        }
    }
    /// `gv`: re-enter visual mode over the last selection. Characters put the
    /// anchor and the caret back where they were; lines restore the line
    /// anchor and the caret before re-marking, so a motion still runs from
    /// the line the hand was on.
    pub(crate) fn reselect(&mut self, buffer: &mut Buffer) -> Outcome {
        let Some(last) = self.last_visual else {
            return Outcome::Ignored;
        };
        match last {
            LastVisual::Characters { anchor, caret } => {
                self.mode = Mode::Visual;
                // Setting the caret drops a mark, so the mark comes last.
                buffer.set_caret(caret);
                buffer.set_mark(anchor);
            }
            LastVisual::Lines { anchor, caret } => {
                self.mode = Mode::VisualLine;
                self.cursor = Some(caret);
                self.line_anchor = Some(anchor);
                self.mark_lines(buffer);
            }
            LastVisual::Block { anchor, caret } => {
                self.mode = Mode::VisualBlock;
                // The caret comes first: setting it drops a mark, and the
                // block's anchor is planted after it.
                buffer.set_caret(caret);
                buffer.set_mark(anchor);
            }
        }
        Outcome::Handled
    }
    /// `C-v`: mark a rectangle from the caret, or leave block mode when one
    /// is already live. The anchor is a character the same way `v` anchors
    /// one; only the shape a host draws and a verb takes is different.
    pub(crate) fn toggle_block(&mut self, buffer: &mut Buffer) -> Outcome {
        if self.mode == Mode::VisualBlock {
            buffer.clear_mark();
            self.mode = Mode::Normal;
            return Outcome::Handled;
        }
        if matches!(self.mode, Mode::Insert | Mode::Replace) {
            return Outcome::Ignored;
        }
        self.mode = Mode::VisualBlock;
        let caret = buffer.caret();
        buffer.set_mark(caret);
        Outcome::Handled
    }
    /// Put the anchor and the caret at the ends of the lines they are on, so
    /// that what the surface draws is whole lines and what a verb takes is the
    /// break as well as the words.
    pub(crate) fn mark_lines(&mut self, buffer: &mut Buffer) {
        let Some((from, to)) = self.marked_lines(buffer) else {
            return;
        };
        // The caret is set first: setting it by hand drops a mark, and the
        // mark being planted here is the whole point.
        buffer.set_caret(to);
        buffer.set_mark(from);
    }
    /// The whole lines a line mark covers, from the anchor's line to the
    /// caret's, in either direction, break included.
    pub(crate) fn marked_lines(&self, buffer: &Buffer) -> Option<(usize, usize)> {
        let (cursor, anchor) = (self.cursor?, self.line_anchor?);
        let (anchor_from, anchor_to) = buffer.line_range(anchor);
        let (cursor_from, cursor_to) = buffer.line_range(cursor);
        Some(if anchor_from <= cursor_from {
            (anchor_from, cursor_to)
        } else {
            (cursor_from, anchor_to)
        })
    }
    /// Forget where the line mark's caret was, when the mark is gone.
    pub(crate) fn leave_lines(&mut self) {
        self.cursor = None;
        self.line_anchor = None;
    }
}
