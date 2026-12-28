// SPDX-License-Identifier: MPL-2.0

//! The text of a single-line input, with no drawing or platform code.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroize;

/// Secrets longer than this may leave copies behind in memory when the string grows.
const SECRET_CAPACITY: usize = 1024;

/// What a secret character is shown as.
const BULLET: &str = "•";

/// Text, cursor and selection. All offsets are bytes into the text and sit on
/// grapheme boundaries.
#[derive(Default)]
pub struct Buffer {
    text: String,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    secret: bool,
    /// A secret the user has asked to see.
    revealed: bool,
}

/// Where a cursor movement goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
}

impl Buffer {
    /// A buffer for passwords: it is shown as bullets, cannot be copied out and
    /// is wiped from memory when cleared or dropped.
    pub fn secret() -> Self {
        Self {
            text: String::with_capacity(SECRET_CAPACITY),
            anchor: 0,
            cursor: 0,
            marked: None,
            secret: true,
            revealed: false,
        }
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    /// Whether the text is currently drawn as bullets.
    pub fn is_masked(&self) -> bool {
        self.secret && !self.revealed
    }

    /// Shows or hides a secret. It stays secret either way: it still cannot be
    /// copied or read by input methods.
    pub fn set_revealed(&mut self, revealed: bool) {
        self.revealed = revealed;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn is_reversed(&self) -> bool {
        self.cursor < self.anchor
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Moves the cursor, extending the selection when `select` is set.
    pub fn move_cursor(&mut self, motion: Motion, select: bool) {
        let selection = self.selection();
        let target = match motion {
            // Without shift, an arrow first collapses the selection to that side.
            Motion::Left if !select && !selection.is_empty() => selection.start,
            Motion::Right if !select && !selection.is_empty() => selection.end,
            motion => self.target(motion),
        };
        self.move_to(target, select);
    }

    /// Puts the cursor at `offset`, extending the selection when `select` is set.
    pub fn move_to(&mut self, offset: usize, select: bool) {
        self.cursor = self.boundary_at_or_before(offset);
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = self.boundary_at_or_before(range.start);
        self.cursor = self.boundary_at_or_before(range.end);
    }

    /// Replaces `range`, or else the text being composed, or else the selection.
    /// Control characters such as newlines become spaces.
    pub fn insert(&mut self, range: Option<Range<usize>>, text: &str) {
        let range = self.replaced(range);
        let inserted = self.splice(range.clone(), text);
        self.move_to_byte(range.start + inserted);
        self.marked = None;
    }

    /// Like [`Buffer::insert`], keeping the new text marked as being composed by
    /// an input method. `selected` is relative to the new text.
    pub fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let range = self.replaced(range);
        let inserted = self.splice(range.clone(), text);
        let end = range.start + inserted;
        self.marked = (inserted > 0).then_some(range.start..end);
        match selected {
            // The input method counts in UTF-16 from the start of its own text.
            Some(selected) => {
                let start = self.to_utf16(range.start);
                let limit = self.to_utf16(end);
                self.anchor = self.from_utf16((start + selected.start).min(limit));
                self.cursor = self.from_utf16((start + selected.end).min(limit));
            }
            None => self.move_to_byte(end),
        }
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Deletes the selection, or everything from the cursor to where `motion`
    /// would go. Returns whether anything was deleted.
    pub fn delete(&mut self, motion: Motion) -> bool {
        let mut range = self.selection();
        if range.is_empty() {
            let target = self.target(motion);
            range = target.min(self.cursor)..target.max(self.cursor);
        }
        if range.is_empty() {
            return false;
        }
        self.splice(range.clone(), "");
        self.move_to_byte(range.start);
        self.marked = None;
        true
    }

    /// The selected text, or `None` when there is none or the buffer is secret.
    pub fn copyable(&self) -> Option<&str> {
        let selection = self.selection();
        (!self.secret && !selection.is_empty()).then(|| &self.text[selection])
    }

    pub fn set_text(&mut self, text: &str) {
        self.clear();
        self.insert(None, text);
    }

    pub fn clear(&mut self) {
        if self.secret {
            self.text.zeroize();
        } else {
            self.text.clear();
        }
        self.anchor = 0;
        self.cursor = 0;
        self.marked = None;
    }

    /// What to draw: the text itself, or one bullet per character of a secret.
    pub fn display(&self) -> String {
        if self.is_masked() {
            BULLET.repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }

    /// Converts an offset in the text to the matching offset in [`Buffer::display`].
    pub fn to_display(&self, offset: usize) -> usize {
        if self.is_masked() {
            self.text[..offset].chars().count() * BULLET.len()
        } else {
            offset
        }
    }

    /// The reverse of [`Buffer::to_display`].
    pub fn from_display(&self, offset: usize) -> usize {
        if self.is_masked() {
            self.text
                .char_indices()
                .nth(offset / BULLET.len())
                .map_or(self.text.len(), |(byte, _)| byte)
        } else {
            offset
        }
    }

    fn target(&self, motion: Motion) -> usize {
        let text = &self.text;
        let cursor = self.cursor;
        match motion {
            Motion::Home => 0,
            Motion::End => text.len(),
            Motion::Left => text[..cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(byte, _)| byte),
            Motion::Right => text[cursor..]
                .graphemes(true)
                .next()
                .map_or(cursor, |grapheme| cursor + grapheme.len()),
            // A secret is one word, so that moving reveals nothing about it.
            Motion::WordLeft if self.secret => 0,
            Motion::WordRight if self.secret => text.len(),
            Motion::WordLeft => text[..cursor]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(byte, _)| byte),
            Motion::WordRight => text[cursor..]
                .unicode_word_indices()
                .next()
                .map_or(text.len(), |(byte, word)| cursor + byte + word.len()),
        }
    }

    fn boundary_at_or_before(&self, offset: usize) -> usize {
        if offset >= self.text.len() {
            return self.text.len();
        }
        self.text
            .grapheme_indices(true)
            .map(|(byte, _)| byte)
            .take_while(|byte| *byte <= offset)
            .last()
            .unwrap_or(0)
    }

    /// The range that new text replaces.
    fn replaced(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection())
    }

    /// Replaces `range` with the single-line form of `text`, returning its length.
    fn splice(&mut self, range: Range<usize>, text: &str) -> usize {
        let mut line: String = text
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let length = line.len();
        self.text.replace_range(range, &line);
        if self.secret {
            line.zeroize();
        }
        length
    }

    /// Unlike [`Buffer::move_to`], does not snap: after an edit the offset may
    /// fall inside a grapheme that the new text joined up with.
    fn move_to_byte(&mut self, offset: usize) {
        self.anchor = offset;
        self.cursor = offset;
    }

    pub fn to_utf16(&self, offset: usize) -> usize {
        self.text[..offset].encode_utf16().count()
    }

    pub fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (byte, ch) in self.text.char_indices() {
            if units >= offset {
                return byte;
            }
            units += ch.len_utf16();
        }
        self.text.len()
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        if self.secret {
            self.text.zeroize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Buffer {
        let mut buffer = Buffer::default();
        buffer.insert(None, text);
        buffer
    }

    #[test]
    fn typing_goes_in_at_the_cursor() {
        let mut buffer = typed("ac");
        buffer.move_cursor(Motion::Left, false);
        buffer.insert(None, "b");
        assert_eq!(buffer.text(), "abc");
        assert_eq!(buffer.cursor(), 2);
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut buffer = typed("hello");
        buffer.move_cursor(Motion::Home, true);
        assert!(buffer.is_reversed());
        buffer.insert(None, "j");
        assert_eq!(buffer.text(), "j");
    }

    #[test]
    fn pasted_newlines_become_spaces() {
        assert_eq!(typed("a\nb\tc").text(), "a b c");
    }

    #[test]
    fn one_step_moves_over_a_whole_grapheme() {
        let mut buffer = typed("e\u{301}👩‍👩‍👧");
        assert!(buffer.delete(Motion::Left));
        assert_eq!(buffer.text(), "e\u{301}");
        assert!(buffer.delete(Motion::Left));
        assert!(buffer.is_empty());
        assert!(!buffer.delete(Motion::Left));
    }

    #[test]
    fn word_motions_skip_spaces_and_punctuation() {
        let mut buffer = typed("open the file.txt  ");
        buffer.move_cursor(Motion::WordLeft, false);
        assert_eq!(&buffer.text()[buffer.cursor()..], "file.txt  ");
        buffer.move_cursor(Motion::Home, false);
        buffer.move_cursor(Motion::WordRight, false);
        assert_eq!(buffer.cursor(), "open".len());
        assert!(buffer.delete(Motion::WordRight));
        assert_eq!(buffer.text(), "open file.txt  ");
    }

    #[test]
    fn left_and_right_collapse_a_selection_to_its_edge() {
        let mut buffer = typed("abcd");
        buffer.select(1..3);
        buffer.move_cursor(Motion::Left, false);
        assert_eq!(buffer.selection(), 1..1);
        buffer.select(1..3);
        buffer.move_cursor(Motion::Right, false);
        assert_eq!(buffer.selection(), 3..3);
    }

    #[test]
    fn composed_text_is_replaced_by_the_next_composition() {
        let mut buffer = typed("AZ");
        buffer.move_to(1, false);
        buffer.compose(None, "é🙂", Some(1..3));
        assert_eq!(buffer.marked(), Some(1..7));
        assert_eq!(buffer.selection(), 3..7);
        buffer.compose(None, "漢", None);
        assert_eq!(buffer.text(), "A漢Z");
        buffer.compose(None, "", None);
        assert_eq!(buffer.marked(), None);
        assert_eq!(buffer.text(), "AZ");
    }

    #[test]
    fn utf16_offsets_count_surrogate_pairs() {
        let buffer = typed("e🙂漢");
        assert_eq!(buffer.to_utf16(5), 3);
        assert_eq!(buffer.from_utf16(3), 5);
        assert_eq!(buffer.from_utf16(99), 8);
    }

    #[test]
    fn a_revealed_secret_is_drawn_but_stays_secret() {
        let mut buffer = Buffer::secret();
        buffer.insert(None, "abc");
        buffer.set_revealed(true);
        assert_eq!(buffer.display(), "abc");
        assert_eq!(buffer.to_display(2), 2);
        assert!(buffer.is_secret());
        buffer.select_all();
        assert_eq!(buffer.copyable(), None);
    }

    #[test]
    fn a_secret_is_drawn_as_bullets_and_cannot_be_copied() {
        let mut buffer = Buffer::secret();
        buffer.insert(None, "pa🙂");
        assert_eq!(buffer.display(), "•••");
        assert_eq!(buffer.to_display(2), 2 * "•".len());
        assert_eq!(buffer.from_display(2 * "•".len()), 2);
        buffer.select_all();
        assert_eq!(buffer.copyable(), None);
    }

    #[test]
    fn plain_text_can_be_copied_and_is_drawn_as_itself() {
        let mut buffer = typed("abc");
        assert_eq!(buffer.copyable(), None);
        buffer.select_all();
        assert_eq!(buffer.copyable(), Some("abc"));
        assert_eq!(buffer.display(), "abc");
        assert_eq!(buffer.to_display(2), 2);
    }
}
