//! Vẽ vùng soạn thảo và thanh phím tắt.

use ratatui::Frame;
use ratatui::layout::Position;
use ratatui::style::{Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::App;
use crate::editor::layout::{TAB_WIDTH, grapheme_width};

const HELP: &str = " Enter xác nhận · Shift+Enter xuống dòng · Esc huỷ";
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
    let text = app.text();
    let sel = app.selection();
    let layout = app.layout();
    let visible = layout.rows().iter().skip(app.scroll()).take(app.editor_height());

    for (y, row) in visible.enumerate() {
        let y = y as u16;
        let mut x = 0u16;
        for (i, g) in text[row.start..row.end].grapheme_indices(true) {
            let off = row.start + i;
            let style = if sel.contains(&off) { selected } else { Style::default() };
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

    let bar_y = area.height - 1;
    let bar = Style::default().add_modifier(Modifier::DIM | Modifier::REVERSED);
    buf.set_stringn(0, bar_y, format!("{HELP:<width$}", width = area.width as usize), area.width as usize, bar);

    if let Some((x, y)) = app.cursor_screen_pos() {
        frame.set_cursor_position(Position::new(x, y));
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::clipboard::Clipboard;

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
        let app = App::new("git commit --amend".into(), Box::new(NoClipboard), 12, 4);
        let t = draw(&app, 12, 4);
        let l = lines(&t);
        assert_eq!(l[0], "git commit  ");
        assert_eq!(l[1], "--amend     ");
        assert!(l[3].starts_with(" Enter"));
    }

    #[test]
    fn cursor_is_placed_at_end() {
        let app = App::new("abc".into(), Box::new(NoClipboard), 20, 4);
        let mut t = draw(&app, 20, 4);
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(3, 0));
    }

    #[test]
    fn selection_is_reversed() {
        let mut app = App::new("abc".into(), Box::new(NoClipboard), 20, 4);
        app.update(crate::app::Action::SelectAll);
        let t = draw(&app, 20, 4);
        let cell = &t.backend().buffer()[(1, 0)];
        assert!(cell.modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn too_small_terminal_shows_notice() {
        let app = App::new("abc".into(), Box::new(NoClipboard), 5, 2);
        let t = draw(&app, 5, 2);
        assert_eq!(lines(&t)[0], "Termi");
    }
}
