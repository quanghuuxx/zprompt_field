# zprompt_field

A fullscreen, mouse-first text field for editing your zsh command line.

zsh's `edit-command-line` widget opens the current command in an external editor. Usually that
editor is vim or nano. zprompt_field replaces it with something that behaves like a text field
in a GUI app: click to place the cursor, drag to select, `Ctrl+C`/`Ctrl+V` to copy and paste,
`Enter` to send the command back to the prompt.

```
 cargo test --release \
   && cat @src/ma█
          ┌──────────────────────────┐
          │ src/main.rs              │
          │ src/mention/matcher.rs   │
          └──────────────────────────┘

 FILE  ↑↓ select  <Enter>/<Tab> insert  <Esc> close                     2:12
```

The bottom bar is styled after neovim's lualine: a mode block (`EDIT`, or `FILE` while the
`@` picker is open), key hints, and the cursor's `line:col`.

## Features

- **Mouse support.** Click to place the cursor, drag to select, double-click to select a word,
  triple-click to select a line, scroll with the wheel. Shift+click extends the selection.
- **Familiar shortcuts.** `Ctrl+A/C/X/V`, `Ctrl+Z` for undo, and `Ctrl+Shift+Z` or `Ctrl+Y` for
  redo. Uses the system clipboard, falling back to OSC 52 over SSH.
- **`@` file picker.** Type `@` at the start of a word to fuzzy-search files and folders in the
  current directory. The search skips files ignored by `.gitignore`. The chosen path is inserted
  relative to the current directory, with shell escaping where needed.
- **History suggestions.** The rest of the newest matching command from your zsh history
  appears as dimmed text after the cursor, like zsh-autosuggestions. Accept it with `Tab`, `→`
  or `End`.
- **Syntax highlighting.** Commands, subcommands, flags, paths, URLs, strings, operators and
  variables are colored.
- **Unicode-aware.** The cursor moves by whole characters, so combining marks, emoji and wide
  CJK characters behave correctly. Long lines wrap at word boundaries.

## Requirements

- zsh, using its built-in `edit-command-line` widget.
- A terminal with mouse reporting and 24-bit color. Rex, kitty, WezTerm, Ghostty, iTerm2 and
  most modern terminals support both.
- `Shift+Enter` needs the kitty keyboard protocol. Without it, use `Alt+Enter` for a newline.
- A Rust toolchain (Rust 1.88 or newer) to build it.

zprompt_field is developed and tested on macOS. It should also build on Linux, but this hasn't
been tested.

## Install

Build and install the binary into `~/.cargo/bin`:

```sh
git clone https://github.com/quanghuuxx/zprompt_field.git
cargo install --path zprompt_field
```

Make sure `~/.cargo/bin` is on your `PATH`.

Then add the following to `~/.zshrc`:

```sh
autoload -Uz edit-command-line
zle -N edit-command-line
zstyle :zle:edit-command-line editor zprompt_field --history "$HISTFILE"
bindkey '^[e' edit-command-line   # Alt+E

# Optional: write history after every command, so suggestions include
# commands from shells that are still open.
setopt INC_APPEND_HISTORY
```

Open a new shell or run `source ~/.zshrc`. Type part of a command, press `Alt+E`, edit it, then
press `Enter`.

### Notes

- **Why `zstyle` and not `VISUAL`?** `zstyle` makes only this widget use zprompt_field. Other
  tools that read `$VISUAL`, such as `git commit`, keep your usual editor. That matters because
  `Enter` in zprompt_field submits instead of inserting a newline.
- **Why `--history "$HISTFILE"`?** zsh doesn't export `HISTFILE`, so it has to be passed in.
  Without `--history`, suggestions are turned off.
- **Choosing a key.** Avoid `Ctrl+I`: terminals send it as `Tab`, so binding it would take over
  Tab completion. `Alt+E` and `Ctrl+X Ctrl+E` (`bindkey '^X^E' edit-command-line`) are usually
  free.
- **On macOS, `Option+E` types `´`.** Set your terminal to treat Option as Alt/Meta. In Rex:
  Settings → Terminal → Keyboard → Option Key → "Left Option sends Alt". In iTerm2: Profiles →
  Keys → Left Option key → "Esc+".

## Key bindings

| Key | Action |
| --- | --- |
| `Enter` | Submit: write the command back to the prompt |
| `Shift+Enter` / `Alt+Enter` | Insert a newline |
| `Esc` | Cancel: leave the prompt unchanged |
| `Tab`, `→`, `End` | Accept the history suggestion (`Tab` inserts a tab when there is none) |
| `@` | Open the file picker; `↑`/`↓` to choose, `Enter`/`Tab`/click to insert, `Esc` to close |
| `Shift+←/→/↑/↓`, `Shift+Home/End` | Extend the selection |
| `Ctrl+←/→`, `Alt+←/→` | Move by word |
| `Ctrl+Home` / `Ctrl+End` | Jump to the start / end of the text |
| `Ctrl+Backspace`, `Alt+Backspace`, `Ctrl+W` | Delete the previous word |
| `Ctrl+A` | Select all |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste |
| `Ctrl+Z` / `Ctrl+Shift+Z`, `Ctrl+Y` | Undo / redo |

`Ctrl+C` copies the selection, as in a GUI app. It doesn't cancel. Use `Esc` to cancel.

## Usage

```
zprompt_field [--history <histfile>] <file>
```

zsh calls it with a temporary file that holds the current command line. On submit,
zprompt_field writes the edited text back to that file and exits with status 0. On cancel, it
leaves the file untouched and exits with status 1. zsh then reloads the command line from the
file.

## Limitations

- The cursor always starts at the end of the text. zsh passes the cursor position only to vim
  and emacs.
- zsh completion and zle plugins don't run inside the editor, because zle is paused while it is
  open.
- Dropped files are inserted at the cursor, not where you drop them. The terminal sends the
  path as pasted text without a position.
- Suggestions match only the start of the command (no fuzzy matching). Without
  `INC_APPEND_HISTORY` or `SHARE_HISTORY`, they don't include commands from shells that are
  still open.

## Development

```sh
cargo test      # unit tests: editor core, layout, input mapping, rendering
cargo clippy --all-targets
```

The editor core (`src/editor/`) has no terminal dependencies. The terminal is handled only by
`input.rs` (events to actions), `view.rs` (rendering with ratatui) and `main.rs` (setup and
teardown). The design document is in `docs/plans/`.

The shell lexer in `src/syntax.rs` is ported from termine.
