# cmux-windows

A terminal with **vertical tabs** and **notifications for AI coding agents**, for Windows — written from scratch in Rust.

Inspired by [cmux](https://github.com/manaflow-ai/cmux) by Manaflow, Inc. (a Ghostty-based macOS terminal). cmux is macOS-only, and Ghostty does not run on Windows, so this is a reimplementation of the idea for Windows: it contains no cmux source code. The goal is the same — run several coding agents in parallel and always know which one needs you.

## What it does

- **Terminal panes** — each pane runs a real shell (PowerShell by default) through Windows ConPTY, with a full terminal grid (colours, scrollback, resize).
- **Vertical tabs (sidebar)** — every tab shows its title, working directory, git branch and latest notification text. Unread notifications show a count; panes that need attention get a blue ring.
- **Split panes** — split right (`Ctrl+D`) or down (`Ctrl+Shift+D`), move focus with `Alt+Arrow keys`.
- **Notification system** — the same triggers cmux uses:
  - terminal sequences **OSC 9 / 99 / 777** emitted by the shell or an agent (e.g. a Claude Code hook),
  - the CLI: `cmux-windows notify --title "Build finished" --body "All tests passed"`,
  - every notification lands in the **notification panel** (`Ctrl+I`), shows a **Windows toast**, and `Ctrl+Shift+U` jumps to the latest unread.
- **Session restore** — tabs and working directories reopen on launch (fresh shells, like cmux).
- **Config file** — `%APPDATA%\cmux-windows\config.toml`: shell, font size, theme colours, keybinding overrides. Font and colour settings are also read from your Ghostty config (`%APPDATA%\ghostty\config`) when present.

## Build and run (on Windows)

Requirements: [Rust](https://rustup.rs/) (stable) and the MSVC build tools (installed with Visual Studio or `winget install Microsoft.VisualStudio.2022.BuildTools`).

```powershell
git clone https://github.com/DuarteOM/cmux-windows.git
cd cmux-windows
cargo build --release
.\target\release\cmux-windows.exe
```

To install it somewhere on your `PATH`:

```powershell
cargo install --path crates/cmux-app
```

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close pane (closes the tab when it is the last pane) |
| `Ctrl+D` | Split right |
| `Ctrl+Shift+D` | Split down |
| `Ctrl+1`–`Ctrl+9` | Jump to tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Alt+← ↑ ↓ →` | Focus pane in that direction |
| `Ctrl+Shift+O` / `Ctrl+Shift+I` | Next / previous pane |
| `Ctrl+B` | Toggle sidebar |
| `Ctrl+I` | Notification panel |
| `Ctrl+Shift+U` | Jump to latest unread notification |
| `Ctrl+Shift+M` | Mark all notifications read |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Font bigger / smaller / reset |
| `Ctrl+K` | Clear scrollback |
| `Ctrl+V` / `Ctrl+Shift+V` / `Shift+Insert` / right-click | Paste clipboard into the focused pane |
| `Ctrl+Q` | Quit |

Shortcuts can be overridden in the config file, e.g.:

```toml
[keys]
new_tab = "ctrl+n"
```

## Wiring an agent to notifications

Anything that can print an OSC sequence to the terminal can notify. For example, a Claude Code hook (in `.claude/settings.json` or the Stop hook) can run:

```powershell
cmux-windows notify --title "Claude Code" --body "Agent finished — needs your input"
```

Or print the sequence directly from the shell:

```powershell
Write-Host "`e]9;Agent finished — needs your input`a"
```

(`OSC 777;notify;<title>;<body>` also works.)

## Configuration

`%APPDATA%\cmux-windows\config.toml` (all fields optional):

```toml
shell = "powershell.exe"      # or "pwsh.exe"
shell_args = ["-NoLogo"]
font_size = 13.0
notify_port = 45931           # localhost port for `cmux-windows notify`
restore_session = true

[theme]
background = "#1e1e2e"
foreground = "#cdd6f4"
cursor = "#f5e0dc"
accent = "#4c71f2"
selection = "#45475a"
```

## Architecture

Cargo workspace, three crates:

- `crates/cmux-core` — config, tab/split model, notification store, OSC 7/9/99/777 scanner, keybindings, git branch, session persistence. Platform-independent, unit-tested.
- `crates/cmux-term` — PTY via `portable-pty` (ConPTY on Windows) and terminal grid via `alacritty_terminal`.
- `crates/cmux-app` — the `cmux-windows` binary: `winit` + `egui` UI, sidebar, splits, Windows toast notifications, `notify` CLI and its localhost listener.

## Not ported (yet)

Compared with cmux on macOS, this MVP does not have: the in-app browser, SSH workspaces, Claude Code Teams, cloud VMs, iOS app, the full socket/CLI API, tmux integration, listening-ports display, text selection, or draggable split dividers. See the issues for the roadmap.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
