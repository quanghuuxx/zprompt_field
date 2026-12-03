//! Vẽ vùng soạn thảo, popup `@` và thanh trạng thái kiểu lualine.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::App;
use crate::editor::layout::{TAB_WIDTH, grapheme_width, str_width};
use crate::syntax::{TokenKind, highlight};

/// Gợi ý phím (phím, mô tả), viết rõ tên phím trong `<...>`.
const HINTS: &[(&str, &str)] = &[
    ("<Enter>", "Submit"),
    ("<Shift-Enter>", "Newline"),
    ("<Esc>", "Cancel"),
    ("@", "Mention"),
    ("<Tab>", "Accept suggest"),
    ("↑↓", "History"),
];
const HINTS_POPUP: &[(&str, &str)] = &[("↑↓", "Select"), ("<Enter>/<Tab>", "Insert"), ("<Esc>", "Close")];

// Màu thanh trạng thái (Material Palenight, cùng tông với màu cú pháp).
const BAR_BG: Color = Color::Rgb(0x29, 0x2D, 0x3E);
const BAR_FG: Color = Color::Rgb(0xA6, 0xAC, 0xCD);
const EDIT_MODE: Color = Color::Rgb(0x82, 0xAA, 0xFF);
const FILE_MODE: Color = Color::Rgb(0xC7, 0x92, 0xEA);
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
    let colors = token_colors(app.text());
    let layout = app.layout();
    let visible = layout.rows().iter().skip(app.scroll()).take(app.editor_height());

    for (y, row) in visible.enumerate() {
        let y = y as u16;
        let mut x = 0u16;
        for (i, g) in text[row.start..row.end].grapheme_indices(true) {
            let off = row.start + i;
            let style = if off >= real_len {
                ghost
            } else {
                let base = colors[off].map_or(Style::default(), |c| Style::default().fg(c));
                if sel.contains(&off) { base.patch(selected) } else { base }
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

    render_status(app, buf, area.width, area.height - 1);

    if let Some((x, y)) = app.cursor_screen_pos() {
        frame.set_cursor_position(Position::new(x, y));
    }
}

/// Thanh trạng thái: `[ MODE ]` gợi ý phím ... `[ dòng:cột ]`. Khi hẹp, các gợi ý
/// cuối bị bỏ bớt, hai khối hai bên luôn hiện.
fn render_status(app: &App, buf: &mut Buffer, width: u16, y: u16) {
    let (mode, color, hints) = match app.mention() {
        Some(_) => (" FILE ", FILE_MODE, HINTS_POPUP),
        None => (" EDIT ", EDIT_MODE, HINTS),
    };
    let bar = Style::default().bg(BAR_BG).fg(BAR_FG);
    let block = Style::default().bg(color).fg(BAR_BG).add_modifier(Modifier::BOLD);
    let key = Style::default().bg(BAR_BG).fg(color).add_modifier(Modifier::BOLD);

    buf.set_stringn(0, y, " ".repeat(width as usize), width as usize, bar);
    let (line, col) = app.cursor_line_col();
    let position = format!(" {line}:{col} ");
    let position_x = width.saturating_sub(position.len() as u16);
    buf.set_stringn(position_x, y, &position, position.len(), block);

    let (mut x, _) = buf.set_stringn(0, y, mode, width as usize, block);
    let end = position_x.saturating_sub(1); // chừa một ô trước khối vị trí
    for (k, desc) in hints {
        // Không đủ chỗ thì bỏ cả gợi ý, không cắt giữa chữ.
        let w = str_width(k) + str_width(desc) + 3;
        if x as usize + w > end as usize {
            return;
        }
        for (text, style) in [(" ", bar), (*k, key), (" ", bar), (*desc, bar), (" ", bar)] {
            x = buf.set_stringn(x, y, text, w, style).0;
        }
    }
}

/// Màu theo từng byte của `text`, cùng bảng màu mặc định của termine.
fn token_colors(text: &str) -> Vec<Option<Color>> {
    let mut colors = vec![None; text.len()];
    for token in highlight(text) {
        let color = token_color(token.kind);
        colors[token.span].fill(color);
    }
    colors
}

fn token_color(kind: TokenKind) -> Option<Color> {
    let rgb = match kind {
        TokenKind::Command => 0x82AAFF,
        TokenKind::Subcommand | TokenKind::Operator => 0x89DDFF,
        TokenKind::Flag => 0xC792EA,
        TokenKind::Path => 0xC3E88D,
        TokenKind::Url => 0x80CBC4,
        TokenKind::String => 0xECC48D,
        TokenKind::Variable => 0xF78C6C,
        TokenKind::Plain => return None, // giữ màu chữ mặc định của terminal
    };
    Some(Color::from_u32(rgb))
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
        assert!(l[3].starts_with(" EDIT "), "{l:?}");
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
        assert!(l[5].starts_with(" FILE "), "{l:?}");
        assert!(l[5].contains("Select"), "{l:?}");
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

    #[test]
    fn shell_tokens_are_colored() {
        let app = App::new(
            "git commit -m \"x\" | wc".into(),
            Box::new(NoClipboard),
            Box::new(StaticIndex::default()),
            Suggester::default(),
            40,
            4,
        );
        let t = draw(&app, 40, 4);
        let fg = |x: u16| t.backend().buffer()[(x, 0)].fg;
        assert_eq!(fg(0), Color::from_u32(0x82AAFF)); // git: command
        assert_eq!(fg(4), Color::from_u32(0x89DDFF)); // commit: subcommand
        assert_eq!(fg(11), Color::from_u32(0xC792EA)); // -m: flag
        assert_eq!(fg(14), Color::from_u32(0xECC48D)); // "x": string
        assert_eq!(fg(3), Color::Reset); // khoảng trắng: mặc định
    }

    #[test]
    fn status_bar_shows_mode_hints_and_position() {
        let app = App::new(
            "ab\ncd".into(),
            Box::new(NoClipboard),
            Box::new(StaticIndex::default()),
            Suggester::default(),
            60,
            4,
        );
        let t = draw(&app, 60, 4);
        let bar = &lines(&t)[3];
        assert!(bar.starts_with(" EDIT  <Enter> Submit  <Shift-Enter> Newline"), "{bar:?}");
        assert!(bar.ends_with(" 2:3 "), "{bar:?}");
        let buf = t.backend().buffer();
        assert_eq!(buf[(1, 3)].bg, EDIT_MODE); // khối mode
        assert_eq!(buf[(7, 3)].fg, EDIT_MODE); // phím `<Enter>`
        assert_eq!(buf[(59, 3)].bg, EDIT_MODE); // khối vị trí
    }

    #[test]
    fn hints_that_do_not_fit_are_dropped_whole() {
        let app = App::new("x".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 80, 4);
        let t = draw(&app, 80, 4);
        let bar = &lines(&t)[3];
        assert!(bar.contains("@ Mention"), "{bar:?}");
        assert!(!bar.contains("<Tab>"), "{bar:?}"); // không vừa 80 cột → bỏ cả gợi ý
        assert!(bar.ends_with(" 1:2 "), "{bar:?}");
    }

    #[test]
    fn narrow_status_bar_keeps_mode_and_position() {
        let app = App::new("x".into(), Box::new(NoClipboard), Box::new(StaticIndex::default()), Suggester::default(), 20, 4);
        let t = draw(&app, 20, 4);
        let bar = &lines(&t)[3];
        assert!(bar.starts_with(" EDIT "), "{bar:?}");
        assert!(bar.ends_with(" 1:2 "), "{bar:?}");
    }
}
