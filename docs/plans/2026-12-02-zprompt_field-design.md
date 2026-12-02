# zprompt_field — Thiết kế

Trình soạn thảo TUI toàn màn hình dùng làm `$VISUAL` cho widget `edit-command-line`
của zsh, mang UX của một TextField GUI, ưu tiên chuột.

## Bối cảnh: zsh gọi editor thế nào

Đã kiểm tra trên zsh 5.9 (`/usr/share/zsh/5.9/functions/edit-command-line`):

- zsh tạo file tạm bằng `=(<<<"$prebuffer$buffer")` → file luôn có `\n` ở cuối.
- Gọi `"${editor[@]}" $1` với stdin là `/dev/tty`. Chỉ vim/emacs được truyền vị trí con trỏ.
- Sau khi editor thoát, zsh **luôn** đọc lại file bằng `$(<file)` (bỏ mọi `\n` cuối),
  **không kiểm tra mã thoát**.

Hệ quả:

- "Huỷ" = không ghi file → nội dung gốc được giữ.
- Khi nạp, bỏ một `\n` cuối để con trỏ không rơi vào dòng trống thừa.
- Con trỏ khởi đầu ở cuối văn bản (giữ vị trí con trỏ zsh cần widget riêng — ngoài v1).

Cài đặt: `export VISUAL=zprompt_field` (hoặc `zstyle :zle:edit-command-line editor zprompt_field`).

## Phần 1 — Hành vi và UX

**Luồng:** mở toàn màn hình (alternate screen), nạp file, con trỏ ở cuối.

| Hành động | Phím | Kết quả |
|---|---|---|
| Xác nhận | `Enter` | ghi file, thoát mã 0 |
| Xuống dòng | `Shift+Enter` (dự phòng `Alt+Enter`) | chèn `\n` |
| Huỷ | `Esc` | không ghi, thoát mã 1 |

`Shift+Enter` cần kitty keyboard protocol (kitty, WezTerm, Ghostty, iTerm2 mới);
terminal không hỗ trợ dùng `Alt+Enter`.

**Bố cục:**

```
┌──────────────────────────────────────────┐
│ git commit -m "fix: ..." \               │  vùng soạn thảo, soft wrap
│   && git push█                           │
├──────────────────────────────────────────┤
│ Enter xác nhận · Shift+Enter xuống dòng · Esc huỷ · @ chèn file │
└──────────────────────────────────────────┘
```

Không có nút bấm; thanh dưới chỉ mô tả phím tắt. Khi popup `@` mở, thanh dưới đổi thành
`↑↓ chọn · Enter/Tab chèn · Esc đóng`.

**Tính năng v1:**

- Chuột: click đặt con trỏ, kéo để chọn, double-click chọn từ, triple-click chọn dòng,
  con lăn để cuộn.
- Bàn phím: `Shift+mũi tên`, `Shift+Home/End` để chọn; `Alt+←/→` nhảy theo từ;
  `Ctrl+A` chọn tất cả.
- Clipboard: `Ctrl+C/X/V` (`Ctrl+C` là copy, **không** phải huỷ); bracketed paste.
  `Cmd` thường bị terminal macOS giữ lại nên không dựa vào nó.
- Undo/redo (`Ctrl+Z` / `Ctrl+Shift+Z`, `Ctrl+Y`).
- Unicode đúng: grapheme cluster, ký tự rộng (tiếng Việt có dấu, emoji).
- Soft wrap (không cuộn ngang).

**`@mention` file/thư mục:**

- Bật khi gõ `@` ở đầu từ (đầu dòng hoặc sau khoảng trắng) — `git@github.com`,
  `pkg@1.0` không bật.
- Popup nổi dưới con trỏ, fuzzy match theo chữ sau `@`, gồm file và thư mục trong cwd
  (đệ quy), tôn trọng `.gitignore`, luôn bỏ `.git/`. Thư mục hiển thị kèm `/` cuối.
- Chọn bằng `↑/↓` + `Enter`/`Tab` hoặc click → thay `@query` bằng đường dẫn tương đối,
  escape cho shell nếu cần.
- `Esc` chỉ đóng popup (giữ chữ đã gõ); khoảng trắng hoặc click ra ngoài cũng đóng.
- Khi popup mở, `Enter` chọn mục, không xác nhận lệnh.
- Index dựng lười ở lần gõ `@` đầu tiên, chạy nền, đổ kết quả dần; giới hạn 50.000 mục.

**Clipboard:** `arboard`; thất bại (ví dụ SSH) thì gửi OSC 52; cả hai lỗi thì dùng
clipboard nội bộ và báo ở thanh dưới.

## Phần 2 — Kiến trúc

Nguyên tắc: lõi soạn thảo không phụ thuộc terminal, test được không cần TTY.

```
src/
├── main.rs        tham số, bật/tắt terminal, mã thoát, panic hook
├── editor/        ── lõi, không phụ thuộc crossterm ──
│   ├── buffer.rs    String + con trỏ + vùng chọn (anchor/head), di chuyển grapheme/từ
│   ├── history.rs   undo/redo bằng snapshot, gộp các lần gõ liên tiếp
│   └── layout.rs    soft wrap theo độ rộng hiển thị; offset ↔ (hàng, cột) cho hit-test
├── mention/
│   ├── trigger.rs   phát hiện `@query` đầu từ
│   ├── index.rs     duyệt cwd chạy nền (`ignore`), gửi qua channel
│   └── matcher.rs   fuzzy match (`nucleo-matcher`) + shell escape
├── clipboard.rs   trait `Clipboard` + adapter arboard / OSC 52 / nội bộ
├── app.rs         trạng thái tổng + `update(Action)`
├── input.rs       crossterm `Event` → `Action` (adapter, không logic)
└── view.rs        vẽ vùng soạn thảo, popup, thanh dưới
```

**Luồng dữ liệu:** `Event → input → Action → app.update → editor/mention → view`.
Vòng lặp chính chờ đồng thời sự kiện terminal và kết quả index từ channel.

**Quyết định:**

- Vẽ bằng `ratatui` (backend crossterm) để có diff-render và popup dễ; TextField tự viết.
- Văn bản là một `String`, offset theo byte, luôn nằm trên ranh giới grapheme. Không dùng rope.

**Crate:** `crossterm`, `ratatui`, `unicode-segmentation`, `unicode-width`, `ignore`,
`nucleo-matcher`, `arboard`.

## Phần 3 — Lỗi, trường hợp biên, test

**Khôi phục terminal:** guard `Drop` + panic hook tắt raw mode, alternate screen,
mouse capture, bracketed paste, kitty keyboard flags. `SIGTERM`/`SIGHUP` xử lý như huỷ.

**Mã thoát:** 0 xác nhận · 1 huỷ · 2 lỗi (đọc/ghi file, không mở được TTY, sai tham số).
Lỗi được in ra stderr *sau khi* đã khôi phục terminal.

**Trường hợp biên:**

- File rỗng: bình thường. File không phải UTF-8: báo lỗi, thoát mã 2.
- Terminal < 10×3: hiện "Terminal quá nhỏ". Resize: tính lại wrap, giữ con trỏ trong tầm nhìn.
- Index: bỏ qua thư mục không có quyền và symlink vòng; không chặn UI.
- Unicode: con trỏ không bao giờ cắt grapheme; click nửa sau ký tự rộng đặt con trỏ đúng.

**Test:**

- Unit: `buffer`, `history`, `layout`, `trigger`, shell escape.
- `app`: chuỗi `Action` (click, kéo, gõ, Enter) → kiểm tra văn bản/vùng chọn; clipboard giả.
- `view`: snapshot bằng `ratatui::backend::TestBackend`.
- Smoke thủ công: đặt `VISUAL`, sửa lệnh thật trong zsh.

## Gợi ý từ history (ghost text)

- Bật bằng `--history <histfile>`:
  `zstyle :zle:edit-command-line editor zprompt_field --history "$HISTFILE"`
  (`HISTFILE` không được export nên phải truyền qua tham số).
- Đọc file history của zsh: bỏ tiền tố `: ts:dur;` (EXTENDED_HISTORY), nối lệnh nhiều dòng
  (dòng kết thúc bằng `\`), giải mã metafy (byte `0x83` + byte kế XOR `0x20`).
- Gợi ý = phần còn thiếu của lệnh mới nhất bắt đầu bằng toàn bộ văn bản đang gõ; chỉ hiện khi
  con trỏ ở cuối, không chọn gì, không có popup `@`. Hiển thị mờ sau con trỏ.
- `→`, `End` hoặc `Tab` nhận gợi ý (một bước undo). Không có gợi ý thì `Tab` chèn ký tự tab.
- Layout/hit-test tính trên văn bản + ghost để con trỏ luôn khớp màn hình.
- Lệnh của phiên đang mở chỉ có khi bật `INC_APPEND_HISTORY` (hoặc `SHARE_HISTORY`).

## Tô màu cú pháp

- Lexer port từ `termine_core/src/lexer.rs` (termine), offset theo byte: tầng cấu trúc
  (word, chuỗi, biến, toán tử...) rồi phân loại theo vị trí (command, subcommand, flag, path,
  url, string, operator, variable, plain). Bỏ phần trạng thái mở/đóng của Enter thông minh.
- Bảng màu truecolor giống `kDefaultTokenColors` của termine; `plain` dùng màu chữ mặc định.
- Vùng chọn vẫn đảo màu trên nền màu token; ghost text không tô màu (chỉ mờ).

## Ngoài phạm vi v1

Số dòng, menu chuột phải, kéo thả vùng chọn, giữ vị trí con trỏ của zsh,
file cấu hình.
