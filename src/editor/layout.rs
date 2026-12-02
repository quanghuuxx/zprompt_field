//! Soft wrap theo độ rộng hiển thị, và chuyển đổi offset ↔ (hàng, cột) để
//! vẽ con trỏ và hit-test chuột.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Độ rộng hiển thị của tab (cố định, không theo tab stop).
pub const TAB_WIDTH: usize = 4;

/// Một hàng hiển thị: dải byte `start..end` của văn bản (không gồm `\n`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    pub end: usize,
    /// Hàng cuối cùng của một dòng logic.
    pub line_end: bool,
}

#[derive(Debug)]
pub struct Layout {
    rows: Vec<Row>,
}

impl Layout {
    pub fn new(text: &str, width: usize) -> Self {
        let width = width.max(1);
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in text.split('\n') {
            wrap_line(line, line_start, width, &mut rows);
            line_start += line.len() + 1;
        }
        Self { rows }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Hàng và cột hiển thị của offset `off`.
    pub fn position_of(&self, text: &str, off: usize) -> (usize, usize) {
        let index = self
            .rows
            .iter()
            .position(|r| r.start <= off && (off < r.end || (off == r.end && r.line_end)))
            .unwrap_or(self.rows.len() - 1);
        let row = self.rows[index];
        let off = off.clamp(row.start, row.end);
        (index, str_width(&text[row.start..off]))
    }

    /// Offset gần nhất với ô (hàng, cột). Click vào nửa sau một ký tự đặt con
    /// trỏ sau ký tự đó.
    pub fn offset_at(&self, text: &str, row: usize, col: usize) -> usize {
        let r = self.rows[row.min(self.rows.len() - 1)];
        let mut acc = 0;
        let mut last_start = r.start;
        for (i, g) in text[r.start..r.end].grapheme_indices(true) {
            let w = grapheme_width(g);
            if col < acc + w {
                let before = (col - acc) * 2 < w;
                return r.start + i + if before { 0 } else { g.len() };
            }
            acc += w;
            last_start = r.start + i;
        }
        if r.line_end || r.start == r.end {
            r.end
        } else {
            // Hàng bị wrap: `r.end` hiển thị ở đầu hàng sau, nên dừng trước
            // grapheme cuối để con trỏ vẫn nằm trên hàng được click.
            last_start
        }
    }
}

pub fn grapheme_width(g: &str) -> usize {
    if g == "\t" {
        TAB_WIDTH
    } else if g.chars().any(char::is_control) {
        1 // view vẽ ký tự điều khiển thành một ô thay thế
    } else {
        g.width()
    }
}

pub fn str_width(s: &str) -> usize {
    s.graphemes(true).map(grapheme_width).sum()
}

fn wrap_line(line: &str, line_start: usize, width: usize, rows: &mut Vec<Row>) {
    let mut row_start = line_start;
    let mut row_width = 0;
    // Offset ngay sau khoảng trắng gần nhất trong hàng: chỗ ưu tiên để ngắt.
    let mut break_at: Option<usize> = None;

    for (i, g) in line.grapheme_indices(true) {
        let off = line_start + i;
        let w = grapheme_width(g);
        if row_width + w > width && off > row_start {
            let cut = break_at.filter(|&b| b > row_start).unwrap_or(off);
            rows.push(Row { start: row_start, end: cut, line_end: false });
            row_width = str_width(&line[cut - line_start..i]);
            row_start = cut;
            break_at = None;
        }
        row_width += w;
        if g.chars().all(char::is_whitespace) {
            break_at = Some(off + g.len());
        }
    }

    let line_end = line_start + line.len();
    if row_width >= width {
        // Hàng cuối đầy: thêm hàng trống để con trỏ ở cuối dòng có chỗ đứng.
        rows.push(Row { start: row_start, end: line_end, line_end: false });
        rows.push(Row { start: line_end, end: line_end, line_end: true });
    } else {
        rows.push(Row { start: row_start, end: line_end, line_end: true });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_texts<'a>(text: &'a str, layout: &Layout) -> Vec<&'a str> {
        layout.rows().iter().map(|r| &text[r.start..r.end]).collect()
    }

    #[test]
    fn empty_text_has_one_row() {
        let l = Layout::new("", 10);
        assert_eq!(l.rows(), &[Row { start: 0, end: 0, line_end: true }]);
        assert_eq!(l.position_of("", 0), (0, 0));
    }

    #[test]
    fn splits_logical_lines() {
        let t = "ab\n\ncd";
        let l = Layout::new(t, 10);
        assert_eq!(row_texts(t, &l), ["ab", "", "cd"]);
    }

    #[test]
    fn wraps_at_whitespace() {
        let t = "git commit --amend";
        let l = Layout::new(t, 12);
        assert_eq!(row_texts(t, &l), ["git commit ", "--amend"]);
    }

    #[test]
    fn hard_wraps_long_word() {
        let t = "abcdefgh";
        let l = Layout::new(t, 3);
        assert_eq!(row_texts(t, &l), ["abc", "def", "gh"]);
    }

    #[test]
    fn full_last_row_gets_empty_row_for_cursor() {
        let t = "abc";
        let l = Layout::new(t, 3);
        assert_eq!(row_texts(t, &l), ["abc", ""]);
        assert_eq!(l.position_of(t, 3), (1, 0));
        assert_eq!(l.position_of(t, 2), (0, 2));
    }

    #[test]
    fn wide_chars_count_two_columns() {
        let t = "日本語";
        let l = Layout::new(t, 4);
        assert_eq!(row_texts(t, &l), ["日本", "語"]);
        assert_eq!(l.position_of(t, 3), (0, 2));
    }

    #[test]
    fn cursor_at_wrap_point_shows_on_next_row() {
        let t = "abcdef";
        let l = Layout::new(t, 3);
        assert_eq!(l.position_of(t, 3), (1, 0));
    }

    #[test]
    fn offset_at_maps_click_to_offset() {
        let t = "hello\nworld";
        let l = Layout::new(t, 20);
        assert_eq!(l.offset_at(t, 1, 2), 8);
        assert_eq!(l.offset_at(t, 0, 99), 5); // sau cuối dòng
        assert_eq!(l.offset_at(t, 99, 0), 6); // dưới hàng cuối
    }

    #[test]
    fn offset_at_on_wide_char_halves() {
        let t = "a日b";
        let l = Layout::new(t, 20);
        assert_eq!(l.offset_at(t, 0, 1), 1); // nửa đầu "日" → trước
        assert_eq!(l.offset_at(t, 0, 2), 4); // nửa sau "日" → sau
    }

    #[test]
    fn offset_at_past_end_of_wrapped_row_stays_on_row() {
        let t = "abcdef";
        let l = Layout::new(t, 3);
        assert_eq!(l.offset_at(t, 0, 10), 2);
    }

    #[test]
    fn tab_has_fixed_width() {
        let t = "\tx";
        let l = Layout::new(t, 20);
        assert_eq!(l.position_of(t, 2), (0, TAB_WIDTH + 1));
    }
}
