mod app;
mod clipboard;
mod editor;
mod input;
mod mention;
mod suggest;
mod syntax;
mod view;

use std::io::{self, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{env, fs};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use app::{App, Outcome};
use clipboard::SystemClipboard;
use input::Input;
use mention::index::CwdIndex;
use suggest::{Suggester, histfile};

const USAGE: &str = "\
usage: zprompt_field [--history <histfile>] <file>

Trình soạn thảo cho widget edit-command-line của zsh.
Cài đặt: zstyle :zle:edit-command-line editor zprompt_field --history \"$HISTFILE\"

--history  file history của zsh để gợi ý lệnh (ghost text); → hoặc End để nhận

Enter xác nhận · Shift+Enter (hoặc Alt+Enter) xuống dòng · Esc huỷ";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (history, path) = match args.as_slice() {
        [a] if a == "-h" || a == "--help" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [p] => (None, PathBuf::from(p)),
        [flag, h, p] if flag == "--history" => (Some(PathBuf::from(h)), PathBuf::from(p)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&path, history.as_deref()) {
        Ok(Outcome::Submit) => ExitCode::SUCCESS,
        Ok(Outcome::Cancel) => ExitCode::from(1),
        Err(e) => {
            eprintln!("zprompt_field: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(path: &Path, history: Option<&Path>) -> Result<Outcome, String> {
    let shown = path.display();
    let bytes = fs::read(path).map_err(|e| format!("không đọc được {shown}: {e}"))?;
    let mut text = String::from_utf8(bytes).map_err(|_| format!("{shown} không phải UTF-8"))?;
    // zsh tạo file bằng `<<<` nên luôn có một `\n` thừa ở cuối.
    if text.ends_with('\n') {
        text.pop();
    }

    let (outcome, text) = {
        let _guard = TerminalGuard::enter().map_err(|e| format!("không mở được terminal: {e}"))?;
        edit(text, load_suggester(history)).map_err(|e| format!("lỗi terminal: {e}"))?
    }; // guard được drop ở đây → terminal đã khôi phục trước khi ghi file

    if outcome == Outcome::Submit {
        fs::write(path, text + "\n").map_err(|e| format!("không ghi được {shown}: {e}"))?;
    }
    Ok(outcome)
}

/// File history thiếu hoặc không đọc được thì chỉ đơn giản là không có gợi ý.
fn load_suggester(history: Option<&Path>) -> Suggester {
    let commands = history.and_then(|p| fs::read(p).ok()).map(|b| histfile::parse(&b));
    Suggester::new(commands.unwrap_or_default())
}

fn edit(text: String, suggester: Suggester) -> io::Result<(Outcome, String)> {
    let terminated = Arc::new(AtomicBool::new(false));
    for sig in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
        signal_hook::flag::register(sig, Arc::clone(&terminated))?;
    }

    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let size = terminal.size()?;
    let index = Box::new(CwdIndex::new(env::current_dir()?));
    let clipboard = Box::new(SystemClipboard::new());
    let mut app = App::new(text, clipboard, index, suggester, size.width, size.height);
    let mut input = Input::default();

    loop {
        terminal.draw(|f| view::render(&app, f))?;
        // Đang quét cwd thì thức dậy thường hơn để popup cập nhật kết quả.
        let timeout = if app.is_scanning() { 30 } else { 250 };
        if !event::poll(Duration::from_millis(timeout))? {
            app.tick();
            if terminated.load(Ordering::Relaxed) {
                return Ok((Outcome::Cancel, String::new()));
            }
            continue;
        }
        // Xử lý hết các sự kiện đang chờ rồi mới vẽ lại (kéo chuột sinh rất nhiều sự kiện).
        loop {
            if let Some(action) = input.translate(event::read()?) {
                app.update(action);
            }
            if let Some(outcome) = app.outcome() {
                return Ok((outcome, app.text().to_owned()));
            }
            if !event::poll(Duration::ZERO)? {
                break;
            }
        }
    }
}

/// Bật chế độ toàn màn hình; khôi phục terminal khi drop, kể cả khi panic.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous_hook(info);
        }));

        enable_raw_mode()?;
        let guard = TerminalGuard; // từ đây mọi lỗi đều được dọn bởi Drop
        // Không truy vấn trước bằng `supports_keyboard_enhancement`: câu truy vấn
        // có thể treo trên một số terminal. Terminal không hỗ trợ sẽ bỏ qua flag.
        execute!(
            stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste,
            SetCursorStyle::SteadyBar,
            // Cần để phân biệt Shift+Enter với Enter.
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn restore_terminal() {
    let _ = execute!(
        stdout(),
        PopKeyboardEnhancementFlags,
        DisableBracketedPaste,
        DisableMouseCapture,
        SetCursorStyle::DefaultUserShape,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}
