# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

A fullscreen, mouse-first editor for zsh's `edit-command-line` widget — it replaces vim/nano for
editing the current command line. zsh invokes it with a temp file holding the command; on submit
the edited text is written back and the process exits 0, on cancel the file is left untouched and
it exits 1. See `README.md` for install/zshrc setup and the full key-binding table.

## Commands

```sh
cargo test                      # all unit tests (inline #[cfg(test)] modules)
cargo test up_recalls           # a single test by name substring
cargo test app::tests           # one module's tests
cargo clippy --all-targets      # lint; treat warnings as things to fix
cargo build                     # debug build; cargo install --path . to install the binary
```

Running it (`cargo run -- [--history <histfile>] <file>`) needs a real TTY and a target file — it
enters the alternate screen via ratatui, so it can't be exercised in a non-interactive shell.
Behavior is driven by unit tests instead; prefer adding/adjusting tests over manual runs.

## Architecture

Unidirectional (Elm-like) data flow, with a deliberately terminal-free core. Understanding these
boundaries is the key to being productive here:

- **`input.rs`** translates crossterm `Event` → `Action` (`app.rs`). Pure translation only; the one
  bit of state it holds is multi-click counting (needs a clock).
- **`app.rs`** is the single state reducer: `App::update(Action)` orchestrates everything. It owns a
  `Buffer`, `History`, `Clipboard`, `FileIndex`, `Suggester`, plus popup/ghost/recall state. `update`
  first lets an open `@` popup consume the action (`update_popup`), then runs the editor, then
  recomputes the mention popup and ghost text.
- **`view.rs`** renders `&App` with ratatui (editor text, `@` popup, lualine-style status bar). Read
  state only; never mutate.
- **`main.rs`** owns the event loop and terminal setup/teardown (`TerminalGuard` restores the
  terminal on drop/panic), plus arg parsing and reading/writing the command file.

**`src/editor/` is the core and must stay free of terminal/framework dependencies** (dependency
direction points inward — the README states this explicitly):
- `buffer.rs` — text + cursor (`head`) + selection (`anchor`). **All offsets are byte offsets snapped
  to grapheme boundaries.** Edits/motions are methods here.
- `history.rs` — undo/redo via snapshots, grouping consecutive inserts/deletes into one step
  (`EditKind`); `break_group()` cuts a group (e.g. on cursor motion).
- `layout.rs` — soft-wrap by display width and offset ↔ (row, col) mapping. This is what makes
  cursor drawing and mouse hit-testing line up with the screen.

**Everything outward sits behind a trait (port), with a real impl and a test impl:**
- `Clipboard` — `SystemClipboard` (arboard, OSC 52 fallback for SSH, always-kept internal copy);
  tests use a fake.
- `FileIndex` (`mention/index.rs`) — `CwdIndex` walks the cwd on a background thread honoring
  `.gitignore` (via the `ignore` crate) and streams results in; `StaticIndex` is the test double.

**Feature subsystems:**
- **`@` picker** (`mention/`): `trigger.rs` detects an `@query` only at a word start; `matcher.rs`
  ranks entries with nucleo and shell-escapes the chosen path; `app.rs` holds the live popup state.
- **History (`suggest/`):** `histfile.rs` parses the zsh histfile (unmetafy, extended-history, `\`
  line continuation) into oldest→newest; `Suggester` dedups newest-first. The same command list
  powers both the dimmed ghost-text autosuggestion (shown only when the cursor is at the end, with
  no selection and no popup) and the `↑`/`↓` command recall (`up-line-or-history` style — recall
  only at the top/bottom visual row; editing starts a fresh draft).
- **`syntax.rs`** — shell lexer (ported from termine) producing token kinds that `view.rs` maps to
  colors.

**Display invariant:** the on-screen string is `text + ghost` (`App::display()`), and layout, cursor
position and hit-testing are all computed on that same string so the screen always matches.

## Conventions

- **Code comments and user-facing strings are in Vietnamese with full diacritics** — match this.
- Tests are inline per module; `App` is tested end-to-end without a real terminal using the fake
  `Clipboard` / `StaticIndex`. Add tests alongside the code they cover.
- The `/git-workflow` skill governs branching and commits: work lands on `develop` (not `master`)
  via rebase + `--no-ff` merge, one topic per branch (`<type>/<snake_case>`), commit subjects
  `<type>: <imperative>`, and no `Co-Authored-By` trailer.

The original design document is in `docs/plans/`.
