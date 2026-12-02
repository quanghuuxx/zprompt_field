//! Văn bản + con trỏ + vùng chọn. Mọi offset tính theo byte và luôn nằm trên
//! ranh giới grapheme.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    pub head: usize,
    pub anchor: usize,
}

#[derive(Debug, Default)]
pub struct Buffer {
    text: String,
    /// Vị trí con trỏ.
    head: usize,
    /// Đầu kia của vùng chọn; bằng `head` khi không chọn gì.
    anchor: usize,
}

impl Buffer {
    /// Tạo buffer với con trỏ ở cuối văn bản.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self { text, head: end, anchor: end }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.head
    }

    pub fn selection(&self) -> Range<usize> {
        self.head.min(self.anchor)..self.head.max(self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.head != self.anchor
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Đặt con trỏ; `extend` giữ nguyên anchor để mở rộng vùng chọn.
    pub fn set_cursor(&mut self, pos: usize, extend: bool) {
        self.head = self.snap(pos);
        if !extend {
            self.anchor = self.head;
        }
    }

    /// Chọn `range`, con trỏ nằm ở `range.end`.
    pub fn select(&mut self, range: Range<usize>) {
        self.set_selection(range.start, range.end);
    }

    /// Chọn từ `anchor` tới `head` (có hướng: `head` có thể đứng trước `anchor`).
    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        self.anchor = self.snap(anchor);
        self.head = self.snap(head);
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    /// Thay vùng chọn (hoặc chèn tại con trỏ) bằng `s`.
    pub fn insert(&mut self, s: &str) {
        self.replace_range(self.selection(), s);
    }

    /// Thay `range` bằng `s`, đặt con trỏ ngay sau phần vừa chèn.
    pub fn replace_range(&mut self, range: Range<usize>, s: &str) {
        let start = self.snap(range.start);
        let end = self.snap(range.end).max(start);
        self.text.replace_range(start..end, s);
        self.head = start + s.len();
        self.anchor = self.head;
    }

    pub fn backspace(&mut self) {
        if !self.has_selection() {
            let prev = self.prev_boundary(self.head);
            self.anchor = prev;
        }
        self.insert("");
    }

    pub fn delete_forward(&mut self) {
        if !self.has_selection() {
            let next = self.next_boundary(self.head);
            self.anchor = next;
        }
        self.insert("");
    }

    pub fn delete_word_back(&mut self) {
        if !self.has_selection() {
            self.anchor = self.word_left_of(self.head);
        }
        self.insert("");
    }

    pub fn move_left(&mut self, extend: bool) {
        if self.has_selection() && !extend {
            self.set_cursor(self.selection().start, false);
        } else {
            self.set_cursor(self.prev_boundary(self.head), extend);
        }
    }

    pub fn move_right(&mut self, extend: bool) {
        if self.has_selection() && !extend {
            self.set_cursor(self.selection().end, false);
        } else {
            self.set_cursor(self.next_boundary(self.head), extend);
        }
    }

    pub fn word_left(&mut self, extend: bool) {
        self.set_cursor(self.word_left_of(self.head), extend);
    }

    pub fn word_right(&mut self, extend: bool) {
        self.set_cursor(self.word_right_of(self.head), extend);
    }

    pub fn line_start(&mut self, extend: bool) {
        self.set_cursor(self.line_range_at(self.head).start, extend);
    }

    pub fn line_end(&mut self, extend: bool) {
        self.set_cursor(self.line_range_at(self.head).end, extend);
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot { text: self.text.clone(), head: self.head, anchor: self.anchor }
    }

    pub fn restore(&mut self, s: Snapshot) {
        self.text = s.text;
        self.head = s.head;
        self.anchor = s.anchor;
    }

    pub fn prev_boundary(&self, pos: usize) -> usize {
        let mut c = GraphemeCursor::new(pos, self.text.len(), true);
        c.prev_boundary(&self.text, 0).ok().flatten().unwrap_or(0)
    }

    pub fn next_boundary(&self, pos: usize) -> usize {
        let len = self.text.len();
        let mut c = GraphemeCursor::new(pos, len, true);
        c.next_boundary(&self.text, 0).ok().flatten().unwrap_or(len)
    }

    /// Dải các grapheme cùng loại (từ / khoảng trắng / dấu câu) quanh `pos`.
    pub fn word_range_at(&self, pos: usize) -> Range<usize> {
        let pos = self.snap(pos);
        let Some((start, g)) = self.grapheme_at_or_before(pos) else {
            return pos..pos;
        };
        let class = class_of(g);
        if class == Class::Newline {
            return start..start + g.len();
        }
        let mut lo = start;
        for (i, g) in self.text[..start].grapheme_indices(true).rev() {
            if class_of(g) != class {
                break;
            }
            lo = i;
        }
        let mut hi = start;
        for (i, g) in self.text[start..].grapheme_indices(true) {
            if class_of(g) != class {
                break;
            }
            hi = start + i + g.len();
        }
        lo..hi
    }

    /// Dòng logic chứa `pos`, không gồm ký tự `\n`.
    pub fn line_range_at(&self, pos: usize) -> Range<usize> {
        let pos = pos.min(self.text.len());
        let start = self.text[..pos].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[pos..].find('\n').map_or(self.text.len(), |i| pos + i);
        start..end
    }

    fn word_left_of(&self, pos: usize) -> usize {
        let mut iter = self.text[..pos].grapheme_indices(true).rev().peekable();
        while iter.next_if(|(_, g)| class_of(g).is_space()).is_some() {}
        let Some(&(_, g)) = iter.peek() else { return 0 };
        let class = class_of(g);
        let mut result = pos;
        while let Some((i, _)) = iter.next_if(|(_, g)| class_of(g) == class) {
            result = i;
        }
        result.min(pos)
    }

    fn word_right_of(&self, pos: usize) -> usize {
        let mut iter = self.text[pos..].grapheme_indices(true).peekable();
        while iter.next_if(|(_, g)| class_of(g).is_space()).is_some() {}
        let Some(&(_, g)) = iter.peek() else { return self.text.len() };
        let class = class_of(g);
        let mut result = pos;
        while let Some((i, g)) = iter.next_if(|(_, g)| class_of(g) == class) {
            result = pos + i + g.len();
        }
        result
    }

    fn grapheme_at_or_before(&self, pos: usize) -> Option<(usize, &str)> {
        if let Some(g) = self.text[pos..].graphemes(true).next() {
            return Some((pos, g));
        }
        self.text[..pos].grapheme_indices(true).next_back()
    }

    /// Kẹp `pos` vào [0, len] và lùi về ranh giới grapheme gần nhất.
    fn snap(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.text.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        let mut c = GraphemeCursor::new(pos, self.text.len(), true);
        if c.is_boundary(&self.text, 0).unwrap_or(true) {
            pos
        } else {
            self.prev_boundary(pos)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Newline,
    Punct,
}

impl Class {
    fn is_space(self) -> bool {
        matches!(self, Class::Space | Class::Newline)
    }
}

fn class_of(g: &str) -> Class {
    let c = g.chars().next().unwrap_or(' ');
    if c == '\n' {
        Class::Newline
    } else if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str, cursor: usize) -> Buffer {
        let mut b = Buffer::new(text);
        b.set_cursor(cursor, false);
        b
    }

    #[test]
    fn new_puts_cursor_at_end() {
        let b = Buffer::new("ls -la");
        assert_eq!(b.cursor(), 6);
        assert!(!b.has_selection());
    }

    #[test]
    fn insert_replaces_selection() {
        let mut b = Buffer::new("echo hello");
        b.select(5..10);
        b.insert("world");
        assert_eq!(b.text(), "echo world");
        assert_eq!(b.cursor(), 10);
        assert!(!b.has_selection());
    }

    #[test]
    fn backspace_removes_whole_grapheme() {
        // "ệ" ghép từ e + dấu mũ + dấu nặng = 1 grapheme nhiều code point.
        let mut b = Buffer::new("vie\u{0302}\u{0323}t");
        b.set_cursor(b.text().len() - 1, false);
        b.backspace();
        assert_eq!(b.text(), "vit");
    }

    #[test]
    fn backspace_removes_emoji_family() {
        let mut b = Buffer::new("a👨‍👩‍👧");
        b.backspace();
        assert_eq!(b.text(), "a");
    }

    #[test]
    fn backspace_at_start_does_nothing() {
        let mut b = buf("abc", 0);
        b.backspace();
        assert_eq!(b.text(), "abc");
    }

    #[test]
    fn delete_forward_removes_next_grapheme() {
        let mut b = buf("aếb", 1);
        b.delete_forward();
        assert_eq!(b.text(), "ab");
    }

    #[test]
    fn set_cursor_snaps_inside_grapheme() {
        let mut b = Buffer::new("aế"); // "ế" chiếm 3 byte
        b.set_cursor(2, false);
        assert_eq!(b.cursor(), 1);
    }

    #[test]
    fn move_left_collapses_selection_to_start() {
        let mut b = Buffer::new("abcdef");
        b.select(1..4);
        b.move_left(false);
        assert_eq!(b.cursor(), 1);
        assert!(!b.has_selection());
    }

    #[test]
    fn shift_move_extends_selection() {
        let mut b = buf("abcdef", 2);
        b.move_right(true);
        b.move_right(true);
        assert_eq!(b.selection(), 2..4);
        assert_eq!(b.selected_text(), "cd");
    }

    #[test]
    fn word_movement() {
        let mut b = buf("git commit --amend", 0);
        b.word_right(false);
        assert_eq!(b.cursor(), 3);
        b.word_right(false);
        assert_eq!(b.cursor(), 10);
        b.word_right(false);
        assert_eq!(b.cursor(), 13); // "--"
        b.word_left(false);
        assert_eq!(b.cursor(), 11);
        b.word_left(false);
        assert_eq!(b.cursor(), 4);
    }

    #[test]
    fn delete_word_back() {
        let mut b = Buffer::new("cd /tmp/foo");
        b.delete_word_back();
        assert_eq!(b.text(), "cd /tmp/");
    }

    #[test]
    fn word_range_at_selects_word_under_cursor() {
        let b = Buffer::new("echo hello_world.txt");
        assert_eq!(b.word_range_at(7), 5..16);
        assert_eq!(b.word_range_at(4), 4..5); // khoảng trắng
        assert_eq!(b.word_range_at(20), 17..20); // cuối văn bản → từ trước đó
    }

    #[test]
    fn word_range_does_not_cross_newline() {
        let b = Buffer::new("a\n\nb");
        assert_eq!(b.word_range_at(2), 2..3);
    }

    #[test]
    fn line_range_and_home_end() {
        let mut b = buf("one\ntwo\nthree", 5);
        assert_eq!(b.line_range_at(5), 4..7);
        b.line_start(false);
        assert_eq!(b.cursor(), 4);
        b.line_end(true);
        assert_eq!(b.selected_text(), "two");
    }

    #[test]
    fn snapshot_roundtrip() {
        let mut b = Buffer::new("abc");
        let s = b.snapshot();
        b.insert("d");
        b.restore(s);
        assert_eq!(b.text(), "abc");
        assert_eq!(b.cursor(), 3);
    }
}
