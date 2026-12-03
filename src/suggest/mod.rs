//! Gợi ý lệnh từ history (ghost text), khớp theo phần đầu như
//! zsh-autosuggestions.

pub mod histfile;

#[derive(Debug, Default)]
pub struct Suggester {
    /// Lệnh không trùng lặp, mới nhất trước.
    commands: Vec<String>,
}

impl Suggester {
    /// `history` theo thứ tự cũ trước, mới sau (như trong file history).
    pub fn new(history: Vec<String>) -> Self {
        let mut seen = std::collections::HashSet::new();
        let commands = history.into_iter().rev().filter(|c| seen.insert(c.clone())).collect();
        Self { commands }
    }

    /// Danh sách lệnh, mới nhất trước, đã khử trùng lặp.
    pub fn commands(&self) -> &[String] {
        &self.commands
    }

    /// Phần còn thiếu của lệnh mới nhất bắt đầu bằng `typed`.
    pub fn suggest(&self, typed: &str) -> Option<&str> {
        if typed.trim().is_empty() {
            return None;
        }
        self.commands
            .iter()
            .find(|c| c.len() > typed.len() && c.starts_with(typed))
            .map(|c| &c[typed.len()..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suggester(history: &[&str]) -> Suggester {
        Suggester::new(history.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn newest_prefix_match_wins() {
        let s = suggester(&["git status", "git commit -m wip", "ls"]);
        assert_eq!(s.suggest("git "), Some("commit -m wip"));
        assert_eq!(s.suggest("git s"), Some("tatus"));
    }

    #[test]
    fn no_suggestion_for_blank_exact_or_unknown() {
        let s = suggester(&["ls -la"]);
        assert_eq!(s.suggest(""), None);
        assert_eq!(s.suggest("  "), None);
        assert_eq!(s.suggest("ls -la"), None);
        assert_eq!(s.suggest("cd"), None);
    }

    #[test]
    fn duplicates_keep_newest_position() {
        let s = suggester(&["echo a", "echo b", "echo a"]);
        assert_eq!(s.suggest("echo "), Some("a"));
    }
}
