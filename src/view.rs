//! Vẽ vùng soạn thảo, popup `@` và thanh phím tắt.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::App;
use crate::editor::layout::{TAB_WIDTH, grapheme_width};

const HELP: &str = " Enter xác nhận · Shift+Enter xuống dòng · Esc huỷ · @ file · Tab gợi ý";
const HELP_POPUP: &str = " ↑↓ chọn · Enter/Tab chèn · Esc đóng";
const MIN_WIDTH: u16 = 10;
const MIN_HEIGHT: u16 = 3;

pub fn render(app: &App, frame: &mut Frame) {
    let area = frame.area();
    let buf = frame.buffer_mut();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        buf.set_stringn(0, 0, "Terminal quá nhỏ", area.width as usize, Style::default());
        return;
    }

    let selected = Style::default().add_modifier(Modifier::REVERSED);
    let text = app.display();
    let real_len = app.text().len();
    let ghost = Style::default().add_modifier(Modifier::DIM);
    let sel = app.selection();
    let layout = app.layout();
    let visible = layout.rows().iter().skip(app.scroll()).take(app.editor_height());

    for (y, row) in visible.enumerate() {
        let y = y as u16;
        let mut x = 0u16;
        for (i, g) in text[row.start..row.end].grapheme_indices(true) {
            let off = row.start + i;
            let style = if off >= real_len {
                ghost
            } else if sel.contains(&off) {
                selected
            } else {
                Style::default()
            };
            let w = grapheme_width(g);
            let shown = match g {
                "\t" => " ".repeat(TAB_WIDTH),
                g if g.chars().any(char::is_control) => "?".into(),
                g => g.into(),
            };
            buf.set_stringn(x, y, shown, w, style);
            x += w as u16;
        }
        // Vùng chọn bao cả ký tự xuống dòng: tô thêm một ô.
        if row.line_end && sel.contains(&row.end) && x < area.width {
            buf.set_stringn(x, y, " ", 1, selected);
        }
    }

    render_popup(app, buf);

    let help = if app.mention().is_some() { HELP_POPUP } else { HELP };
    let bar_y = area.height - 1;
    let bar = Style::default().add_modifier(Modifier::DIM | Modifier::REVERSED);
    buf.set_stringn(0, bar_y, format!("{help:<width$}", width = area.width as usize), area.width as usize, bar);

    if let Some((x, y)) = app.cursor_screen_pos() {
        frame.set_cursor_position(Position::new(x, y));
    }
}

fn render_popup(app: &App, buf: &mut Buffer) {
    let (Some(m), Some(p)) = (app.mention(), app.popup_area()) else { return };
    let normal = Style::default().bg(Color::DarkGray).fg(Color::White);
    let selected = Style::default().bg(Color::Blue).fg(Color::White).add_modifier(Modifier::BOLD);
    let width = p.width as usize;
    let fill = |buf: &mut Buffer, y: u16, label: &str, style: Style| {
        buf.set_stringn(p.x, y, format!(" {label:<w$}", w = width - 1), width, style);
    };
    if m.matches.is_empty() {
        let label = if app.is_scanning() { "Đang quét…" } else { "Không có kết quả" };
        fill(buf, p.y, label, normal.add_modifier(Modifier::ITALIC));
        return;
    }
    for (i, path) in m.matches.iter().enumerate().skip(p.first).take(p.height as usize) {
        let style = if i == m.selected { selected } else { normal };
        fill(buf, p.y + (i - p.first) as u16, path, style);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::clipboard::Clipboard;
    use crate::mention::index::StaticIndex;
    use crate::suggest::Suggester;

    struct NoClipboard;
    impl Clipboard for NoClipboard {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: &str) {}
    }

    fn draw(app: &App, w: u16, h: u16) -> Terminal<TestBackend> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| render(app, f)).unwrap();
        t
    }

    fn lines(t: &Terminal<TestBackend>) -> Vec<String> {
        let buf = t.backend().buffer();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    #[test]
    fn renders_wrapped_text_and_help_bar() {
        let app = App::new("git commit --amend".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 12, 4);
        let t = draw(&app, 12, 4);
        let l = lines(&t);
        assert_eq!(l[0], "git commit  ");
        assert_eq!(l[1], "--amend     ");
        assert!(l[3].starts_with(" Enter"));
    }

    #[test]
    fn cursor_is_placed_at_end() {
        let app = App::new("abc".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 20, 4);
        let mut t = draw(&app, 20, 4);
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(3, 0));
    }

    #[test]
    fn selection_is_reversed() {
        let mut app = App::new("abc".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 20, 4);
        app.update(crate::app::Action::SelectAll);
        let t = draw(&app, 20, 4);
        let cell = &t.backend().buffer()[(1, 0)];
        assert!(cell.modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn too_small_terminal_shows_notice() {
        let app = App::new("abc".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 5, 2);
        let t = draw(&app, 5, 2);
        assert_eq!(lines(&t)[0], "Termi");
    }

    #[test]
    fn popup_lists_matches_below_at_and_switches_help() {
        let index = StaticIndex::new(&["src/app.rs", "src/main.rs"]);
        let mut app = App::new("cat ".into(), Box::new(NoClipboard), Box::new(index), Suggester::default(), 30, 6);
        for c in "@src".chars() {
            app.update(crate::app::Action::Type(c));
        }
        let t = draw(&app, 30, 6);
        let l = lines(&t);
        assert!(l[1].contains("src/app.rs"), "{l:?}");
        assert!(l[2].contains("src/main.rs"), "{l:?}");
        assert!(l[5].starts_with(" ↑↓ chọn"));
        assert_eq!(t.backend().buffer()[(5, 1)].bg, Color::Blue); // mục đầu đang chọn
    }

    #[test]
    fn ghost_text_is_dim_after_cursor() {
        let suggester = Suggester::new(vec!["git status".into()]);
        let index = Box::new(StaticIndex::default());
        let app = App::new("git st".into(), Box::new(NoClipboard), index, suggester, 20, 4);
        let mut t = draw(&app, 20, 4);
        assert_eq!(lines(&t)[0], "git status          ");
        let buf = t.backend().buffer();
        assert!(buf[(7, 0)].modifier.contains(Modifier::DIM));
        assert!(!buf[(5, 0)].modifier.contains(Modifier::DIM));
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(6, 0));
    }
}
