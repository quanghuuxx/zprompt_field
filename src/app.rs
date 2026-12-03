//! Trạng thái tổng của editor và `update(Action)`: nơi điều phối buffer,
//! history, layout và clipboard.

use std::borrow::Cow;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::clipboard::Clipboard;
use crate::editor::buffer::Buffer;
use crate::editor::history::{EditKind, History};
use crate::editor::layout::{Layout, str_width};
use crate::mention::index::FileIndex;
use crate::mention::matcher::{rank, shell_escape};
use crate::mention::trigger::mention_at;
use crate::suggest::Suggester;

/// Số hàng cuộn mỗi nấc con lăn.
const SCROLL_STEP: isize = 3;
/// Số mục popup hiển thị cùng lúc.
const POPUP_ROWS: usize = 8;
/// Số kết quả tối đa giữ lại cho popup.
const POPUP_RESULTS: usize = 50;
const POPUP_MIN_WIDTH: usize = 24;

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
    index: Box<dyn FileIndex>,
    mention: Option<Mention>,
    /// Offset của `@` mà người dùng đã đóng popup bằng Esc.
    dismissed_at: Option<usize>,
    suggester: Suggester,
    /// Ghost text từ history, hiện sau con trỏ khi con trỏ ở cuối văn bản.
    ghost: Option<String>,
    /// Trạng thái duyệt lịch sử lệnh bằng ↑/↓; `None` khi đang ở bản nháp.
    recall: Option<Recall>,
}

/// Đang lật qua các lệnh cũ bằng ↑/↓.
#[derive(Debug)]
struct Recall {
    /// Bản nháp người dùng đang gõ trước khi bắt đầu duyệt lịch sử.
    draft: String,
    /// Vị trí trong danh sách lệnh (1 = mới nhất); 0 nghĩa là bản nháp.
    pos: usize,
}

/// Popup `@` đang mở.
#[derive(Debug)]
pub struct Mention {
    /// Dải `@query` sẽ bị thay khi chọn.
    range: Range<usize>,
    pub matches: Vec<String>,
    pub selected: usize,
    /// Số mục index đã thấy lúc tính `matches`.
    entries_seen: usize,
}

/// Vị trí popup trên màn hình; `first` là mục đầu tiên đang hiển thị.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupArea {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub first: usize,
}

impl App {
    pub fn new(
        text: String,
        clipboard: Box<dyn Clipboard>,
        index: Box<dyn FileIndex>,
        suggester: Suggester,
        width: u16,
        height: u16,
    ) -> Self {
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
            index,
            mention: None,
            dismissed_at: None,
            suggester,
            ghost: None,
            recall: None,
        };
        app.refresh_ghost();
        app.ensure_cursor_visible();
        app
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn selection(&self) -> Range<usize> {
        self.buffer.selection()
    }

    /// Dòng và cột (đếm theo ký tự) của con trỏ, bắt đầu từ 1.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let before = &self.text()[..self.buffer.cursor()];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let line = before.matches('\n').count() + 1;
        (line, before[line_start..].graphemes(true).count() + 1)
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Văn bản đang hiển thị: nội dung thật + ghost text (nếu có). Layout,
    /// con trỏ và hit-test đều tính trên chuỗi này để luôn khớp với màn hình.
    pub fn display(&self) -> Cow<'_, str> {
        match &self.ghost {
            Some(g) => Cow::Owned(format!("{}{g}", self.text())),
            None => Cow::Borrowed(self.text()),
        }
    }

    pub fn layout(&self) -> Layout {
        Layout::new(&self.display(), self.width as usize)
    }

    /// Số hàng của vùng soạn thảo (trừ thanh phím tắt ở đáy).
    pub fn editor_height(&self) -> usize {
        self.height.saturating_sub(1).max(1) as usize
    }

    /// Vị trí con trỏ trên màn hình, `None` nếu đang cuộn ra ngoài.
    pub fn cursor_screen_pos(&self) -> Option<(u16, u16)> {
        let (row, col) = self.layout().position_of(&self.display(), self.buffer.cursor());
        let row = row.checked_sub(self.scroll).filter(|&r| r < self.editor_height())?;
        Some((col.min(self.width.saturating_sub(1) as usize) as u16, row as u16))
    }

    pub fn mention(&self) -> Option<&Mention> {
        self.mention.as_ref()
    }

    pub fn is_scanning(&self) -> bool {
        self.index.is_scanning()
    }

    /// Nhận kết quả index mới và cập nhật popup.
    pub fn tick(&mut self) {
        if self.index.poll() {
            self.refresh_mention();
            self.refresh_ghost();
        }
    }

    /// Vị trí popup: ngay dưới `@`, hoặc phía trên nếu bên dưới không đủ chỗ.
    pub fn popup_area(&self) -> Option<PopupArea> {
        let m = self.mention.as_ref()?;
        let layout = self.layout();
        let (row, col) = layout.position_of(&self.display(), m.range.start);
        let row = row.checked_sub(self.scroll).filter(|&r| r < self.editor_height())?;
        let rows = m.matches.len().clamp(1, POPUP_ROWS);
        let widest = m.matches.iter().map(|p| str_width(p)).max().unwrap_or(0);
        let width = (widest.max(POPUP_MIN_WIDTH) + 2).min(self.width as usize);
        let below = self.editor_height() - row - 1;
        let y = if below >= rows || below >= row { row + 1 } else { row.saturating_sub(rows) };
        let height = rows.min(below.max(row));
        Some(PopupArea {
            x: col.min(self.width as usize - width) as u16,
            y: y as u16,
            width: width as u16,
            height: height.max(1) as u16,
            first: m.selected.saturating_sub(height.max(1) - 1),
        })
    }

    pub fn update(&mut self, action: Action) {
        if self.mention.is_some() && self.update_popup(&action) {
            return;
        }
        self.update_editor(action);
        self.refresh_mention();
        self.refresh_ghost();
    }

    /// Tính lại ghost text: chỉ khi con trỏ ở cuối, không chọn gì, không có popup.
    fn refresh_ghost(&mut self) {
        let at_end = self.buffer.cursor() == self.text().len() && !self.buffer.has_selection();
        let ghost = (at_end && self.mention.is_none())
            .then(|| self.suggester.suggest(self.text()).map(str::to_owned))
            .flatten();
        if ghost != self.ghost {
            self.ghost = ghost;
            // Ghost có thể làm từ cuối bị wrap xuống hàng mới.
            self.ensure_cursor_visible();
        }
    }

    /// `→`/`End`/`Tab` khi có ghost text: nhận nó. `true` nếu đã nhận.
    fn accept_ghost(&mut self) -> bool {
        let Some(ghost) = self.ghost.take() else { return false };
        self.edit(EditKind::Other, |b| b.insert(&ghost));
        self.history.break_group();
        true
    }

    /// Phím/chuột dành cho popup; `true` nếu đã xử lý.
    fn update_popup(&mut self, action: &Action) -> bool {
        let Some(m) = &mut self.mention else { return false };
        let count = m.matches.len();
        match *action {
            Action::Up { extend: false } if count > 0 => m.selected = (m.selected + count - 1) % count,
            Action::Down { extend: false } if count > 0 => m.selected = (m.selected + 1) % count,
            Action::Submit | Action::Type('\t') => {
                if count == 0 {
                    return matches!(action, Action::Type('\t'));
                }
                let i = m.selected;
                self.accept_mention(i);
            }
            Action::Cancel => {
                self.dismissed_at = Some(m.range.start);
                self.mention = None;
            }
            Action::Press { col, row, .. } => {
                let Some(area) = self.popup_area() else { return false };
                let inside = (area.x..area.x + area.width).contains(&col)
                    && (area.y..area.y + area.height).contains(&row);
                if !inside {
                    return false; // click ra ngoài: xử lý như editor, popup tự đóng
                }
                let i = area.first + (row - area.y) as usize;
                if i < count {
                    self.accept_mention(i);
                }
            }
            _ => return false,
        }
        true
    }

    fn accept_mention(&mut self, i: usize) {
        let Some(m) = self.mention.take() else { return };
        let path = &m.matches[i];
        let mut insert = shell_escape(path);
        if !path.ends_with('/') {
            insert.push(' ');
        }
        self.edit(EditKind::Other, |b| b.replace_range(m.range, &insert));
        self.history.break_group();
        self.ensure_cursor_visible();
    }

    /// Mở/đóng/cập nhật popup theo vị trí con trỏ hiện tại.
    fn refresh_mention(&mut self) {
        let range = (!self.buffer.has_selection())
            .then(|| mention_at(self.text(), self.buffer.cursor()))
            .flatten();
        let Some(range) = range else {
            self.mention = None;
            self.dismissed_at = None;
            return;
        };
        if self.dismissed_at == Some(range.start) {
            self.mention = None;
            return;
        }
        self.index.start();
        let seen = self.index.entries().len();
        if let Some(m) = &self.mention
            && m.range == range
            && m.entries_seen == seen
        {
            return;
        }
        let query = &self.text()[range.start + 1..range.end];
        let matches = rank(self.index.entries(), query, POPUP_RESULTS);
        // Giữ mục đang chọn khi chỉ có thêm kết quả index; về đầu khi query đổi.
        let selected = match &self.mention {
            Some(m) if m.range == range => m.selected.min(matches.len().saturating_sub(1)),
            _ => 0,
        };
        self.mention = Some(Mention { range, matches, selected, entries_seen: seen });
    }

    fn update_editor(&mut self, action: Action) {
        let accepts = matches!(
            action,
            Action::Right { extend: false } | Action::End { extend: false } | Action::Type('\t')
        );
        if accepts && self.accept_ghost() {
            self.ensure_cursor_visible();
            return;
        }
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
            Action::Up { extend } => self.up(extend),
            Action::Down { extend } => self.down(extend),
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
            self.recall = None; // sửa văn bản thì bắt đầu lại từ bản nháp mới
        }
    }

    fn motion(&mut self, f: impl FnOnce(&mut Buffer)) {
        f(&mut self.buffer);
        self.history.break_group();
    }

    fn vertical(&mut self, delta: isize, extend: bool) {
        let layout = self.layout();
        let display = self.display().into_owned();
        let (row, col) = layout.position_of(&display, self.buffer.cursor());
        let col = *self.preferred_col.get_or_insert(col);
        let target = row as isize + delta;
        let off = if target < 0 {
            0
        } else if target as usize >= layout.rows().len() {
            self.text().len()
        } else {
            layout.offset_at(&display, target as usize, col)
        };
        self.motion(|b| b.set_cursor(off, extend));
    }

    /// ↑: ở dòng trên cùng thì gọi lệnh cũ hơn, nếu không thì lên một dòng.
    fn up(&mut self, extend: bool) {
        if !extend && !self.buffer.has_selection() && self.on_first_row() && self.history_prev() {
            return;
        }
        self.vertical(-1, extend);
    }

    /// ↓: ở dòng cuối thì về lệnh mới hơn/bản nháp, nếu không thì xuống một dòng.
    fn down(&mut self, extend: bool) {
        if !extend && !self.buffer.has_selection() && self.on_last_row() && self.history_next() {
            return;
        }
        self.vertical(1, extend);
    }

    fn on_first_row(&self) -> bool {
        self.layout().position_of(&self.display(), self.buffer.cursor()).0 == 0
    }

    fn on_last_row(&self) -> bool {
        let layout = self.layout();
        layout.position_of(&self.display(), self.buffer.cursor()).0 + 1 >= layout.rows().len()
    }

    /// Lật tới lệnh cũ hơn; `false` nếu không có hoặc đã tới lệnh cũ nhất.
    fn history_prev(&mut self) -> bool {
        let len = self.suggester.commands().len();
        let pos = self.recall.as_ref().map_or(0, |r| r.pos);
        if pos >= len {
            return false;
        }
        let cmd = self.suggester.commands()[pos].clone();
        match &mut self.recall {
            Some(r) => r.pos += 1,
            None => self.recall = Some(Recall { draft: self.text().to_owned(), pos: 1 }),
        }
        self.show_recalled(&cmd);
        true
    }

    /// Lật tới lệnh mới hơn, cuối cùng về bản nháp; `false` nếu đang ở bản nháp.
    fn history_next(&mut self) -> bool {
        let Some(pos) = self.recall.as_ref().map(|r| r.pos) else {
            return false;
        };
        if pos <= 1 {
            let draft = self.recall.take().unwrap().draft;
            self.show_recalled(&draft);
        } else {
            let cmd = self.suggester.commands()[pos - 2].clone();
            self.recall.as_mut().unwrap().pos = pos - 1;
            self.show_recalled(&cmd);
        }
        true
    }

    /// Thay toàn bộ văn bản bằng lệnh được gọi lại, con trỏ về cuối.
    fn show_recalled(&mut self, text: &str) {
        self.buffer.select_all();
        self.buffer.insert(text);
        self.history.break_group();
        self.preferred_col = None;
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
        self.layout().offset_at(&self.display(), row, col as usize)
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
        let (row, _) = self.layout().position_of(&self.display(), self.buffer.cursor());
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
    use crate::mention::index::StaticIndex;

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

    const HISTORY: &[&str] = &["git status", "git commit --amend"];
    const FILES: &[&str] = &["Cargo.toml", "src/", "src/app.rs", "src/main.rs", "my file.txt"];

    fn app(text: &str) -> (App, FakeClipboard) {
        let clip = FakeClipboard::default();
        let index = Box::new(StaticIndex::new(FILES));
        let suggester = Suggester::new(HISTORY.iter().map(|s| s.to_string()).collect());
        (App::new(text.into(), Box::new(clip.clone()), index, suggester, 20, 5), clip)
    }

    fn typed(app: &mut App, s: &str) {
        for c in s.chars() {
            app.update(Action::Type(c));
        }
    }

    fn matches(app: &App) -> Vec<&str> {
        app.mention().map_or(vec![], |m| m.matches.iter().map(String::as_str).collect())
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
    fn up_on_first_row_without_history_goes_to_start() {
        let clip = FakeClipboard::default();
        let index = Box::new(StaticIndex::new(FILES));
        let mut a = App::new("abc".into(), Box::new(clip), index, Suggester::default(), 20, 5);
        a.update(Action::Up { extend: false });
        assert_eq!(a.selection(), 0..0);
    }

    #[test]
    fn up_recalls_previous_commands_oldest_last() {
        // commands (mới nhất trước): ["git commit --amend", "git status"].
        let (mut a, _) = app("");
        a.update(Action::Up { extend: false });
        assert_eq!(a.text(), "git commit --amend");
        a.update(Action::Up { extend: false });
        assert_eq!(a.text(), "git status");
        a.update(Action::Up { extend: false }); // không còn lệnh cũ hơn → giữ nguyên
        assert_eq!(a.text(), "git status");
    }

    #[test]
    fn down_walks_back_to_the_draft() {
        let (mut a, _) = app("my draft");
        run(&mut a, [Action::Up { extend: false }, Action::Up { extend: false }]);
        assert_eq!(a.text(), "git status");
        a.update(Action::Down { extend: false });
        assert_eq!(a.text(), "git commit --amend");
        a.update(Action::Down { extend: false });
        assert_eq!(a.text(), "my draft");
    }

    #[test]
    fn editing_a_recalled_command_resets_history() {
        let (mut a, _) = app("");
        a.update(Action::Up { extend: false }); // "git commit --amend"
        a.update(Action::Type('!')); // sửa → bản nháp mới, reset vị trí lịch sử
        a.update(Action::Up { extend: false }); // lại từ bản nháp "git commit --amend!"
        assert_eq!(a.text(), "git commit --amend");
        a.update(Action::Down { extend: false });
        assert_eq!(a.text(), "git commit --amend!");
    }

    #[test]
    fn up_moves_between_lines_before_recalling() {
        let (mut a, _) = app("line one\nline two");
        a.update(Action::Up { extend: false }); // con trỏ ở dòng cuối → lên dòng trên
        assert_eq!(a.text(), "line one\nline two");
        assert_eq!(a.cursor_line_col().0, 1);
        a.update(Action::Up { extend: false }); // giờ ở dòng đầu → recall
        assert_eq!(a.text(), "git commit --amend");
    }

    #[test]
    fn shift_up_extends_selection_without_recall() {
        let (mut a, _) = app("abc");
        a.update(Action::Up { extend: true });
        assert_eq!(a.text(), "abc");
        assert_eq!(a.selection(), 0..3);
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

    #[test]
    fn at_word_start_opens_popup_and_filters() {
        let (mut a, _) = app("cat ");
        typed(&mut a, "@");
        assert_eq!(matches(&a)[0], "Cargo.toml");
        typed(&mut a, "main");
        assert_eq!(matches(&a), ["src/main.rs"]);
    }

    #[test]
    fn at_inside_word_does_not_open_popup() {
        let (mut a, _) = app("git");
        typed(&mut a, "@");
        assert!(a.mention().is_none());
    }

    #[test]
    fn enter_inserts_file_with_trailing_space_and_does_not_submit() {
        let (mut a, _) = app("cat ");
        typed(&mut a, "@main");
        a.update(Action::Submit);
        assert_eq!(a.text(), "cat src/main.rs ");
        assert_eq!(a.outcome(), None);
        assert!(a.mention().is_none());
    }

    #[test]
    fn directory_is_inserted_without_space_and_paths_are_escaped() {
        let (mut a, _) = app("ls ");
        typed(&mut a, "@src/");
        a.update(Action::Type('\t'));
        assert_eq!(a.text(), "ls src/");

        let (mut a, _) = app("");
        typed(&mut a, "@myfile");
        a.update(Action::Submit);
        assert_eq!(a.text(), "'my file.txt' ");
    }

    #[test]
    fn arrows_move_selection_and_wrap() {
        let (mut a, _) = app("");
        typed(&mut a, "@src");
        let first = matches(&a)[0].to_string();
        a.update(Action::Up { extend: false });
        let m = a.mention().unwrap();
        assert_eq!(m.selected, m.matches.len() - 1);
        a.update(Action::Down { extend: false });
        assert_eq!(a.mention().unwrap().matches[a.mention().unwrap().selected], first);
    }

    #[test]
    fn esc_closes_popup_only_and_space_resets_it() {
        let (mut a, _) = app("");
        typed(&mut a, "@ma");
        a.update(Action::Cancel);
        assert!(a.mention().is_none());
        assert_eq!(a.outcome(), None);
        typed(&mut a, "i");
        assert!(a.mention().is_none()); // vẫn là @ đã đóng
        typed(&mut a, " @");
        assert!(a.mention().is_some()); // @ mới thì mở lại
    }

    #[test]
    fn click_on_popup_item_inserts_it() {
        let (mut a, _) = app("");
        typed(&mut a, "@src");
        let area = a.popup_area().unwrap();
        assert_eq!(area.y, 1);
        let second = a.mention().unwrap().matches[1].clone();
        a.update(Action::Press { col: area.x, row: area.y + 1, clicks: 1, extend: false });
        assert!(a.text().starts_with(&second));
    }

    #[test]
    fn click_outside_popup_closes_it() {
        let (mut a, _) = app("echo ");
        typed(&mut a, "@");
        a.update(Action::Press { col: 0, row: 0, clicks: 1, extend: false });
        assert!(a.mention().is_none());
        assert_eq!(a.text(), "echo @");
    }

    #[test]
    fn index_starts_lazily() {
        let (a, _) = app("echo");
        assert!(a.index.entries().is_empty());
    }

    #[test]
    fn insert_is_one_undo_step() {
        let (mut a, _) = app("cat ");
        typed(&mut a, "@main");
        a.update(Action::Submit);
        a.update(Action::Undo);
        assert_eq!(a.text(), "cat @main");
    }

    #[test]
    fn ghost_shows_right_after_opening() {
        let (a, _) = app("git s");
        assert_eq!(a.ghost.as_deref(), Some("tatus"));
    }

    #[test]
    fn ghost_appears_for_history_prefix() {
        let (mut a, _) = app("");
        typed(&mut a, "git c");
        assert_eq!(a.ghost.as_deref(), Some("ommit --amend"));
        assert_eq!(a.display(), "git commit --amend");
        assert_eq!(a.text(), "git c");
    }

    #[test]
    fn right_or_end_accepts_ghost() {
        for key in [Action::Right { extend: false }, Action::End { extend: false }] {
            let (mut a, _) = app("");
            typed(&mut a, "git s");
            a.update(key);
            assert_eq!(a.text(), "git status");
            assert_eq!(a.ghost.as_deref(), None);
        }
    }

    #[test]
    fn tab_accepts_ghost_otherwise_inserts_tab() {
        let (mut a, _) = app("");
        typed(&mut a, "git s");
        a.update(Action::Type('\t'));
        assert_eq!(a.text(), "git status");
        a.update(Action::Type('\t')); // hết gợi ý → chèn tab
        assert_eq!(a.text(), "git status\t");
    }

    #[test]
    fn ghost_hidden_when_cursor_not_at_end_or_selection() {
        let (mut a, _) = app("");
        typed(&mut a, "git s");
        a.update(Action::Left { extend: false });
        assert_eq!(a.ghost.as_deref(), None);
        a.update(Action::Right { extend: false }); // chỉ di chuyển, không nhận
        assert_eq!(a.text(), "git s");
        assert!(a.ghost.as_deref().is_some());
        a.update(Action::SelectAll);
        assert_eq!(a.ghost.as_deref(), None);
    }

    #[test]
    fn ghost_hidden_while_mention_popup_open() {
        let (mut a, _) = app("");
        typed(&mut a, "git @");
        assert!(a.mention().is_some());
        assert_eq!(a.ghost.as_deref(), None);
    }

    #[test]
    fn accepting_ghost_is_one_undo_step() {
        let (mut a, _) = app("");
        typed(&mut a, "git s");
        a.update(Action::End { extend: false });
        a.update(Action::Undo);
        assert_eq!(a.text(), "git s");
    }

    #[test]
    fn click_on_ghost_puts_cursor_at_end_of_text() {
        let (mut a, _) = app("");
        typed(&mut a, "git c");
        a.update(Action::Press { col: 15, row: 0, clicks: 1, extend: false });
        assert_eq!(a.selection(), 5..5);
        assert_eq!(a.text(), "git c");
    }

    #[test]
    fn cursor_line_col_counts_characters_from_one() {
        let (mut a, _) = app("ab\nxin chào");
        assert_eq!(a.cursor_line_col(), (2, 9));
        a.update(Action::DocStart { extend: false });
        assert_eq!(a.cursor_line_col(), (1, 1));
    }
}
