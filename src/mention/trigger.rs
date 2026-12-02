//! Phát hiện cụm `@query` mà con trỏ đang đứng cuối.

use std::ops::Range;

/// Dải `@query` kết thúc tại `cursor`, nếu `@` đứng đầu một từ (đầu văn bản
/// hoặc sau khoảng trắng). Nhờ vậy `git@github.com` hay `pkg@1.0` không bật.
pub fn mention_at(text: &str, cursor: usize) -> Option<Range<usize>> {
    let before = &text[..cursor];
    let start = before.rfind(char::is_whitespace).map_or(0, |i| {
        i + before[i..].chars().next().map_or(1, char::len_utf8)
    });
    before[start..].starts_with('@').then_some(start..cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_word_start_triggers() {
        assert_eq!(mention_at("@", 1), Some(0..1));
        assert_eq!(mention_at("cat @src/ma", 11), Some(4..11));
        assert_eq!(mention_at("a\n@x", 4), Some(2..4));
    }

    #[test]
    fn at_inside_word_does_not_trigger() {
        assert_eq!(mention_at("git@github.com", 14), None);
        assert_eq!(mention_at("npm i pkg@1", 11), None);
    }

    #[test]
    fn whitespace_after_at_closes_it() {
        assert_eq!(mention_at("cat @foo ", 9), None);
    }

    #[test]
    fn only_text_before_cursor_counts() {
        assert_eq!(mention_at("cat @foo", 6), Some(4..6));
        assert_eq!(mention_at("cat @foo", 4), None);
    }

    #[test]
    fn handles_multibyte_whitespace() {
        // U+3000 là khoảng trắng 3 byte.
        assert_eq!(mention_at("x\u{3000}@a", 6), Some(4..6));
    }
}
