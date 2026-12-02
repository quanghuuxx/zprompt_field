//! Undo/redo bằng snapshot. Các lần gõ (hoặc xoá) liên tiếp được gộp thành
//! một bước cho tới khi có hành động khác cắt nhóm.

use super::buffer::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    /// Gõ ký tự: gộp với lần gõ trước.
    Insert,
    /// Backspace/Delete: gộp với lần xoá trước.
    Delete,
    /// Paste, cut, chèn mention...: luôn là một bước riêng.
    Other,
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    group: Option<EditKind>,
}

impl History {
    /// Ghi lại trạng thái `before` của một thay đổi vừa xảy ra.
    pub fn record(&mut self, before: Snapshot, kind: EditKind) {
        if kind == EditKind::Other || self.group != Some(kind) {
            self.undo.push(before);
        }
        self.group = (kind != EditKind::Other).then_some(kind);
        self.redo.clear();
    }

    /// Kết thúc nhóm hiện tại (ví dụ khi di chuyển con trỏ).
    pub fn break_group(&mut self) {
        self.group = None;
    }

    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        self.group = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        self.group = None;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(text: &str) -> Snapshot {
        Snapshot { text: text.into(), head: text.len(), anchor: text.len() }
    }

    #[test]
    fn consecutive_inserts_are_one_step() {
        let mut h = History::default();
        h.record(snap(""), EditKind::Insert);
        h.record(snap("a"), EditKind::Insert);
        h.record(snap("ab"), EditKind::Insert);
        assert_eq!(h.undo(snap("abc")), Some(snap("")));
        assert_eq!(h.undo(snap("")), None);
    }

    #[test]
    fn break_group_starts_new_step() {
        let mut h = History::default();
        h.record(snap(""), EditKind::Insert);
        h.break_group();
        h.record(snap("a"), EditKind::Insert);
        assert_eq!(h.undo(snap("ab")), Some(snap("a")));
    }

    #[test]
    fn kind_change_starts_new_step() {
        let mut h = History::default();
        h.record(snap(""), EditKind::Insert);
        h.record(snap("ab"), EditKind::Delete);
        assert_eq!(h.undo(snap("a")), Some(snap("ab")));
    }

    #[test]
    fn other_never_merges() {
        let mut h = History::default();
        h.record(snap(""), EditKind::Other);
        h.record(snap("x"), EditKind::Other);
        assert_eq!(h.undo(snap("xy")), Some(snap("x")));
    }

    #[test]
    fn redo_after_undo_and_cleared_by_new_edit() {
        let mut h = History::default();
        h.record(snap(""), EditKind::Other);
        let back = h.undo(snap("a")).unwrap();
        assert_eq!(h.redo(back.clone()), Some(snap("a")));
        h.undo(snap("a"));
        h.record(snap(""), EditKind::Other);
        assert_eq!(h.redo(snap("b")), None);
    }
}
