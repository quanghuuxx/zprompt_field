//! Trạng thái tổng của editor và `update(Action)`: nơi điều phối buffer,
//! history, layout và clipboard.

use std::ops::Range;

use crate::clipboard::Clipboard;
use crate::editor::buffer::Buffer;
use crate::editor::history::{EditKind, History};
use crate::editor::layout::Layout;

/// Số hàng cuộn mỗi nấc con lăn.
const SCROLL_STEP: isize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Gõ ký tự.
    Type(char),
    /// Dán khối văn bản (bracketed paste).
    Paste(String),
    Newline,
    Submit,
    Cancel,
    Backspace,
    Delete,
    DeleteWordBack,
    Left { extend: bool },
    Right { extend: bool },
    Up { extend: bool },
    Down { extend: bool },
    WordLeft { extend: bool },
    WordRight { extend: bool },
    Home { extend: bool },
    End { extend: bool },
    DocStart { extend: bool },
    DocEnd { extend: bool },
    SelectAll,
    Copy,
    Cut,
    PasteClipboard,
    Undo,
    Redo,
    /// Nhấn chuột trái tại ô màn hình; `clicks` = 1, 2, 3 (đơn/đôi/ba).
    Press { col: u16, row: u16, clicks: u8, extend: bool },
    Drag { col: u16, row: u16 },
    Release,
    /// Cuộn theo nấc con lăn (âm = lên).
    Scroll(isize),
    Resize { width: u16, height: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Submit,
    Cancel,
}

/// Đơn vị mở rộng vùng chọn khi kéo chuột.
#[derive(Clone, Debug)]
enum Drag {
    Char,
    Word(Range<usize>),
    Line(Range<usize>),
}

pub struct App {
    buffer: Buffer,
    history: History,
    clipboard: Box<dyn Clipboard>,
    width: u16,
    height: u16,
    /// Hàng hiển thị đầu tiên trong vùng soạn thảo.
    scroll: usize,
    /// Cột muốn giữ khi đi lên/xuống qua các hàng ngắn.
    preferred_col: Option<usize>,
    drag: Option<Drag>,
    outcome: Option<Outcome>,
}

impl App {
    pub fn new(text: String, clipboard: Box<dyn Clipboard>, width: u16, height: u16) -> Self {
        let mut app = Self {
            buffer: Buffer::new(text),
            history: History::default(),
            clipboard,
            width,
            height,
            scroll: 0,
            preferred_col: None,
            drag: None,
            outcome: None,
        };
        app.ensure_cursor_visible();
        app
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn selection(&self) -> Range<usize> {
        self.buffer.selection()
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn layout(&self) -> Layout {
        Layout::new(self.buffer.text(), self.width as usize)
    }

    /// Số hàng của vùng soạn thảo (trừ thanh phím tắt ở đáy).
    pub fn editor_height(&self) -> usize {
        self.height.saturating_sub(1).max(1) as usize
    }

    /// Vị trí con trỏ trên màn hình, `None` nếu đang cuộn ra ngoài.
    pub fn cursor_screen_pos(&self) -> Option<(u16, u16)> {
        let (row, col) = self.layout().position_of(self.text(), self.buffer.cursor());
        let row = row.checked_sub(self.scroll).filter(|&r| r < self.editor_height())?;
        Some((col.min(self.width.saturating_sub(1) as usize) as u16, row as u16))
    }

    pub fn update(&mut self, action: Action) {
        let keeps_column = matches!(action, Action::Up { .. } | Action::Down { .. });
        match action {
            Action::Type(c) => self.edit(EditKind::Insert, |b| b.insert(c.encode_utf8(&mut [0; 4]))),
            Action::Newline => self.edit(EditKind::Insert, |b| b.insert("\n")),
            Action::Paste(s) => {
                let s = s.replace("\r\n", "\n").replace('\r', "\n");
                self.edit(EditKind::Other, |b| b.insert(&s));
            }
            Action::Backspace => self.edit(EditKind::Delete, Buffer::backspace),
            Action::Delete => self.edit(EditKind::Delete, Buffer::delete_forward),
            Action::DeleteWordBack => self.edit(EditKind::Other, Buffer::delete_word_back),
            Action::Submit => self.outcome = Some(Outcome::Submit),
            Action::Cancel => self.outcome = Some(Outcome::Cancel),
            Action::Left { extend } => self.motion(|b| b.move_left(extend)),
            Action::Right { extend } => self.motion(|b| b.move_right(extend)),
            Action::WordLeft { extend } => self.motion(|b| b.word_left(extend)),
            Action::WordRight { extend } => self.motion(|b| b.word_right(extend)),
            Action::Home { extend } => self.motion(|b| b.line_start(extend)),
            Action::End { extend } => self.motion(|b| b.line_end(extend)),
            Action::DocStart { extend } => self.motion(|b| b.set_cursor(0, extend)),
            Action::DocEnd { extend } => self.motion(|b| b.set_cursor(usize::MAX, extend)),
            Action::Up { extend } => self.vertical(-1, extend),
            Action::Down { extend } => self.vertical(1, extend),
            Action::SelectAll => self.motion(Buffer::select_all),
            Action::Copy => self.copy(),
            Action::Cut => {
                self.copy();
                self.edit(EditKind::Other, |b| b.insert(""));
            }
            Action::PasteClipboard => {
                if let Some(s) = self.clipboard.get() {
                    self.update(Action::Paste(s));
                }
            }
            Action::Undo => self.undo_redo(true),
            Action::Redo => self.undo_redo(false),
            Action::Press { col, row, clicks, extend } => self.press(col, row, clicks, extend),
            Action::Drag { col, row } => self.drag_to(col, row),
            Action::Release => self.drag = None,
            Action::Scroll(steps) => {
                let target = self.scroll as isize + steps * SCROLL_STEP;
                self.scroll = (target.max(0) as usize).min(self.max_scroll());
                return; // cuộn không kéo màn hình về con trỏ
            }
            Action::Resize { width, height } => {
                self.width = width;
                self.height = height;
            }
        }
        if !keeps_column {
            self.preferred_col = None;
        }
        self.ensure_cursor_visible();
    }

    /// Thay đổi văn bản; ghi history nếu văn bản thực sự đổi.
    fn edit(&mut self, kind: EditKind, f: impl FnOnce(&mut Buffer)) {
        let before = self.buffer.snapshot();
        f(&mut self.buffer);
        if self.buffer.text() != before.text {
            self.history.record(before, kind);
        }
    }

    fn motion(&mut self, f: impl FnOnce(&mut Buffer)) {
        f(&mut self.buffer);
        self.history.break_group();
    }

    fn vertical(&mut self, delta: isize, extend: bool) {
        let layout = self.layout();
        let (row, col) = layout.position_of(self.text(), self.buffer.cursor());
        let col = *self.preferred_col.get_or_insert(col);
        let target = row as isize + delta;
        let off = if target < 0 {
            0
        } else if target as usize >= layout.rows().len() {
            self.text().len()
        } else {
            layout.offset_at(self.text(), target as usize, col)
        };
        self.motion(|b| b.set_cursor(off, extend));
    }

    fn copy(&mut self) {
        if self.buffer.has_selection() {
            let text = self.buffer.selected_text().to_owned();
            self.clipboard.set(&text);
        }
    }

    fn undo_redo(&mut self, undo: bool) {
        let current = self.buffer.snapshot();
        let restored = if undo { self.history.undo(current) } else { self.history.redo(current) };
        if let Some(s) = restored {
            self.buffer.restore(s);
        }
    }

    /// Offset văn bản tại ô màn hình; hàng ngoài vùng soạn thảo bị kẹp lại.
    fn offset_at_screen(&self, col: u16, row: u16) -> usize {
        let row = (row as usize).min(self.editor_height() - 1) + self.scroll;
        self.layout().offset_at(self.text(), row, col as usize)
    }

    fn press(&mut self, col: u16, row: u16, clicks: u8, extend: bool) {
        if row as usize >= self.editor_height() {
            return; // click trên thanh phím tắt
        }
        let off = self.offset_at_screen(col, row);
        let drag = match clicks {
            1 => {
                self.buffer.set_cursor(off, extend);
                Drag::Char
            }
            2 => {
                let r = self.buffer.word_range_at(off);
                self.buffer.select(r.clone());
                Drag::Word(r)
            }
            _ => {
                let r = self.buffer.line_range_at(off);
                self.buffer.select(r.clone());
                Drag::Line(r)
            }
        };
        self.drag = Some(drag);
        self.history.break_group();
    }

    fn drag_to(&mut self, col: u16, row: u16) {
        let Some(drag) = self.drag.clone() else { return };
        // Kéo ra ngoài mép trên/dưới thì cuộn theo.
        if row == 0 && self.scroll > 0 {
            self.scroll -= 1;
        } else if row as usize >= self.editor_height() {
            self.scroll = (self.scroll + 1).min(self.max_scroll());
        }
        let off = self.offset_at_screen(col, row);
        let unit = match drag {
            Drag::Char => {
                self.buffer.set_cursor(off, true);
                return;
            }
            Drag::Word(r) => (r, self.buffer.word_range_at(off)),
            Drag::Line(r) => (r, self.buffer.line_range_at(off)),
        };
        let (origin, current) = unit;
        if current.start < origin.start {
            self.buffer.set_selection(origin.end, current.start);
        } else {
            self.buffer.set_selection(origin.start, current.end.max(origin.end));
        }
    }

    fn max_scroll(&self) -> usize {
        self.layout().rows().len().saturating_sub(self.editor_height())
    }

    fn ensure_cursor_visible(&mut self) {
        let (row, _) = self.layout().position_of(self.text(), self.buffer.cursor());
        let height = self.editor_height();
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + height {
            self.scroll = row + 1 - height;
        }
        self.scroll = self.scroll.min(self.max_scroll());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[derive(Clone, Default)]
    struct FakeClipboard(Rc<RefCell<Option<String>>>);

    impl Clipboard for FakeClipboard {
        fn get(&mut self) -> Option<String> {
            self.0.borrow().clone()
        }
        fn set(&mut self, text: &str) {
            *self.0.borrow_mut() = Some(text.to_owned());
        }
    }

    fn app(text: &str) -> (App, FakeClipboard) {
        let clip = FakeClipboard::default();
        (App::new(text.into(), Box::new(clip.clone()), 20, 5), clip)
    }

    fn run(app: &mut App, actions: impl IntoIterator<Item = Action>) {
        for a in actions {
            app.update(a);
        }
    }

    fn press(col: u16, row: u16, clicks: u8) -> Action {
        Action::Press { col, row, clicks, extend: false }
    }

    #[test]
    fn typing_and_submit() {
        let (mut a, _) = app("ls");
        run(&mut a, [Action::Type(' '), Action::Type('-'), Action::Type('l'), Action::Submit]);
        assert_eq!(a.text(), "ls -l");
        assert_eq!(a.outcome(), Some(Outcome::Submit));
    }

    #[test]
    fn click_places_cursor_and_drag_selects() {
        let (mut a, _) = app("echo hello");
        run(&mut a, [press(5, 0, 1), Action::Drag { col: 10, row: 0 }, Action::Release]);
        assert_eq!(a.selection(), 5..10);
    }

    #[test]
    fn shift_click_extends_selection() {
        let (mut a, _) = app("echo hello");
        run(&mut a, [press(2, 0, 1), Action::Press { col: 7, row: 0, clicks: 1, extend: true }]);
        assert_eq!(a.selection(), 2..7);
    }

    #[test]
    fn double_click_selects_word_and_drag_extends_by_word() {
        let (mut a, _) = app("git commit --amend");
        a.update(press(5, 0, 2));
        assert_eq!(a.selection(), 4..10);
        a.update(Action::Drag { col: 1, row: 0 });
        assert_eq!(a.selection(), 0..10);
    }

    #[test]
    fn triple_click_selects_line() {
        let (mut a, _) = app("one\ntwo three\nfour");
        a.update(press(5, 1, 3));
        assert_eq!(&a.text()[a.selection()], "two three");
    }

    #[test]
    fn click_on_status_bar_is_ignored() {
        let (mut a, _) = app("abc");
        a.update(press(0, 4, 1));
        assert_eq!(a.selection(), 3..3);
    }

    #[test]
    fn copy_cut_paste() {
        let (mut a, mut clip) = app("hello world");
        run(&mut a, [press(0, 0, 2), Action::Cut]);
        assert_eq!(clip.get().as_deref(), Some("hello"));
        assert_eq!(a.text(), " world");
        run(&mut a, [Action::DocEnd { extend: false }, Action::PasteClipboard]);
        assert_eq!(a.text(), " worldhello");
    }

    #[test]
    fn paste_normalizes_line_endings() {
        let (mut a, _) = app("");
        a.update(Action::Paste("a\r\nb\rc".into()));
        assert_eq!(a.text(), "a\nb\nc");
    }

    #[test]
    fn undo_typing_as_one_step_then_redo() {
        let (mut a, _) = app("x");
        run(&mut a, [Action::Type('a'), Action::Type('b'), Action::Undo]);
        assert_eq!(a.text(), "x");
        a.update(Action::Redo);
        assert_eq!(a.text(), "xab");
    }

    #[test]
    fn vertical_movement_keeps_column() {
        let (mut a, _) = app("abcdef\nab\nabcdef");
        run(&mut a, [Action::DocStart { extend: false }, Action::Right { extend: false }]);
        for _ in 0..4 {
            a.update(Action::Right { extend: false });
        }
        run(&mut a, [Action::Down { extend: false }, Action::Down { extend: false }]);
        assert_eq!(a.selection(), 15..15); // cột 5 của dòng 3
    }

    #[test]
    fn up_on_first_row_goes_to_start() {
        let (mut a, _) = app("abc");
        a.update(Action::Up { extend: false });
        assert_eq!(a.selection(), 0..0);
    }

    #[test]
    fn cursor_stays_visible_when_text_grows() {
        let (mut a, _) = app("");
        for _ in 0..10 {
            a.update(Action::Newline);
        }
        // 11 hàng, vùng soạn thảo cao 4 → cuộn tới hàng 7.
        assert_eq!(a.scroll(), 7);
        assert_eq!(a.cursor_screen_pos(), Some((0, 3)));
    }

    #[test]
    fn wheel_scroll_is_clamped() {
        let (mut a, _) = app("1\n2\n3\n4\n5\n6");
        a.update(Action::Scroll(-10));
        assert_eq!(a.scroll(), 0);
        a.update(Action::Scroll(10));
        assert_eq!(a.scroll(), 2);
    }
}
