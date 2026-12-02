//! Xếp hạng đường dẫn theo fuzzy match và escape đường dẫn cho shell.

use std::cmp::Reverse;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};

/// Tối đa `limit` đường dẫn khớp `query`, tốt nhất trước. Query rỗng thì
/// ưu tiên đường dẫn nông (ít thư mục cha) rồi theo thứ tự chữ cái.
pub fn rank(entries: &[String], query: &str, limit: usize) -> Vec<String> {
    if query.is_empty() {
        let mut all: Vec<&String> = entries.iter().collect();
        all.sort_by_key(|p| (p.trim_end_matches('/').matches('/').count(), p.as_str()));
        return all.into_iter().take(limit).cloned().collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut hits = pattern.match_list(entries, &mut matcher);
    hits.sort_by_key(|(p, score)| (Reverse(*score), p.len()));
    hits.into_iter().take(limit).map(|(p, _)| p.clone()).collect()
}

/// Đường dẫn an toàn để dán vào lệnh shell.
pub fn shell_escape(path: &str) -> String {
    let safe = |c: char| c.is_alphanumeric() || "_-./@%+=:,".contains(c);
    let path = if path.starts_with('-') { format!("./{path}") } else { path.to_owned() };
    if !path.is_empty() && path.chars().all(safe) {
        path
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_query_prefers_shallow_paths() {
        let e = entries(&["src/app.rs", "src/", "Cargo.toml", "src/editor/buffer.rs"]);
        assert_eq!(rank(&e, "", 3), ["Cargo.toml", "src/", "src/app.rs"]);
    }

    #[test]
    fn fuzzy_query_ranks_best_first() {
        let e = entries(&["docs/plans/x.md", "src/editor/buffer.rs", "src/app.rs"]);
        let r = rank(&e, "buf", 10);
        assert_eq!(r[0], "src/editor/buffer.rs");
        assert!(!r.contains(&"src/app.rs".to_string()));
    }

    #[test]
    fn limit_is_respected() {
        let e = entries(&["a1", "a2", "a3"]);
        assert_eq!(rank(&e, "a", 2).len(), 2);
    }

    #[test]
    fn escape_leaves_plain_paths_alone() {
        assert_eq!(shell_escape("src/main.rs"), "src/main.rs");
        assert_eq!(shell_escape("tài-liệu/ghi_chú.md"), "tài-liệu/ghi_chú.md");
    }

    #[test]
    fn escape_quotes_special_characters() {
        assert_eq!(shell_escape("my file.txt"), "'my file.txt'");
        assert_eq!(shell_escape("it's"), r"'it'\''s'");
        assert_eq!(shell_escape("$HOME"), "'$HOME'");
    }

    #[test]
    fn escape_guards_leading_dash() {
        assert_eq!(shell_escape("-rf"), "./-rf");
    }
}
