//! Đổi sự kiện crossterm thành `Action`. Chỉ dịch, không chứa logic soạn thảo
//! (ngoại trừ đếm click đôi/ba, vì việc đó cần đồng hồ).

use std::time::{Duration, Instant};

use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::app::Action;

const MULTI_CLICK: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Input {
    /// Lần click trước: thời điểm, vị trí, số click liên tiếp.
    last_click: Option<(Instant, u16, u16, u8)>,
}

impl Input {
    pub fn translate(&mut self, event: Event) -> Option<Action> {
        match event {
            Event::Key(key) => translate_key(key),
            Event::Mouse(mouse) => self.translate_mouse(mouse),
            Event::Paste(text) => Some(Action::Paste(text)),
            Event::Resize(width, height) => Some(Action::Resize { width, height }),
            _ => None,
        }
    }

    fn translate_mouse(&mut self, m: MouseEvent) -> Option<Action> {
        let (col, row) = (m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let now = Instant::now();
                let clicks = match self.last_click {
                    Some((t, c, r, n)) if now - t < MULTI_CLICK && (c, r) == (col, row) => n % 3 + 1,
                    _ => 1,
                };
                self.last_click = Some((now, col, row, clicks));
                let extend = m.modifiers.contains(KeyModifiers::SHIFT);
                Some(Action::Press { col, row, clicks, extend })
            }
            MouseEventKind::Drag(MouseButton::Left) => Some(Action::Drag { col, row }),
            MouseEventKind::Up(MouseButton::Left) => Some(Action::Release),
            MouseEventKind::ScrollUp => Some(Action::Scroll(-1)),
            MouseEventKind::ScrollDown => Some(Action::Scroll(1)),
            _ => None,
        }
    }
}

fn translate_key(key: KeyEvent) -> Option<Action> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let m = key.modifiers;
    let shift = m.contains(KeyModifiers::SHIFT);
    let ctrl = m.contains(KeyModifiers::CONTROL);
    let alt = m.contains(KeyModifiers::ALT);
    let extend = shift;

    let action = match key.code {
        KeyCode::Enter if shift || alt => Action::Newline,
        KeyCode::Enter => Action::Submit,
        KeyCode::Esc => Action::Cancel,
        KeyCode::Backspace if ctrl || alt => Action::DeleteWordBack,
        KeyCode::Backspace => Action::Backspace,
        KeyCode::Delete => Action::Delete,
        KeyCode::Left if ctrl || alt => Action::WordLeft { extend },
        KeyCode::Right if ctrl || alt => Action::WordRight { extend },
        KeyCode::Left => Action::Left { extend },
        KeyCode::Right => Action::Right { extend },
        KeyCode::Up => Action::Up { extend },
        KeyCode::Down => Action::Down { extend },
        KeyCode::Home if ctrl => Action::DocStart { extend },
        KeyCode::End if ctrl => Action::DocEnd { extend },
        KeyCode::Home => Action::Home { extend },
        KeyCode::End => Action::End { extend },
        KeyCode::Tab => Action::Type('\t'),
        KeyCode::Char(c) if ctrl => match c.to_ascii_lowercase() {
            'a' => Action::SelectAll,
            'c' => Action::Copy,
            'x' => Action::Cut,
            'v' => Action::PasteClipboard,
            'z' if shift || c.is_ascii_uppercase() => Action::Redo,
            'z' => Action::Undo,
            'y' => Action::Redo,
            'w' => Action::DeleteWordBack,
            _ => return None,
        },
        // Option+←/→ trên nhiều terminal macOS gửi ESC b / ESC f.
        KeyCode::Char('b') if alt => Action::WordLeft { extend: false },
        KeyCode::Char('f') if alt => Action::WordRight { extend: false },
        KeyCode::Char(_) if alt => return None,
        KeyCode::Char(c) => Action::Type(c),
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Option<Action> {
        translate_key(KeyEvent::new(code, modifiers))
    }

    fn click(input: &mut Input, col: u16) -> Option<Action> {
        input.translate(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }))
    }

    #[test]
    fn enter_variants() {
        assert_eq!(key(KeyCode::Enter, KeyModifiers::NONE), Some(Action::Submit));
        assert_eq!(key(KeyCode::Enter, KeyModifiers::SHIFT), Some(Action::Newline));
        assert_eq!(key(KeyCode::Enter, KeyModifiers::ALT), Some(Action::Newline));
    }

    #[test]
    fn ctrl_shortcuts() {
        assert_eq!(key(KeyCode::Char('c'), KeyModifiers::CONTROL), Some(Action::Copy));
        assert_eq!(key(KeyCode::Char('z'), KeyModifiers::CONTROL), Some(Action::Undo));
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        assert_eq!(key(KeyCode::Char('Z'), ctrl_shift), Some(Action::Redo));
        assert_eq!(key(KeyCode::Char('z'), ctrl_shift), Some(Action::Redo));
    }

    #[test]
    fn shift_char_types_it() {
        assert_eq!(key(KeyCode::Char('A'), KeyModifiers::SHIFT), Some(Action::Type('A')));
    }

    #[test]
    fn repeated_clicks_cycle_one_two_three() {
        let mut input = Input::default();
        let counts: Vec<_> = (0..4)
            .map(|_| match click(&mut input, 3) {
                Some(Action::Press { clicks, .. }) => clicks,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(counts, [1, 2, 3, 1]);
    }

    #[test]
    fn click_elsewhere_resets_count() {
        let mut input = Input::default();
        click(&mut input, 3);
        assert!(matches!(click(&mut input, 4), Some(Action::Press { clicks: 1, .. })));
    }
}
