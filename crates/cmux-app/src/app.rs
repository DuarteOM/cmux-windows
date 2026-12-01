//! The cmux-windows GUI: a window with a sidebar of vertical tabs and a
//! main area of split terminal panes, built on eframe/egui.

use cmux_core::config::{parse_hex_color, Config};
use cmux_core::git::git_branch;
use cmux_core::keybindings::{Action, KeyCombo, KeyMap};
use cmux_core::model::{
    NotificationStore, PaneId, PaneInfo, SplitDirection, SplitNode, Tab, TabId,
};
use cmux_core::osc::{OscEvent, OscScanner};
use cmux_core::session::{self, SavedTab, SessionSnapshot};
use cmux_term::grid::TerminalGrid;
use cmux_term::pty::PtySession;
use egui::{Align, Align2, Color32, FontFamily, FontId, Frame, Key, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use crate::notify_server::NotifyMessage;
use crate::toast;

/// One live terminal pane: its PTY, its grid and its OSC scanner.
struct PaneSession {
    pty: Option<PtySession>,
    grid: TerminalGrid,
    scanner: OscScanner,
    cwd: Option<PathBuf>,
    cols: usize,
    rows: usize,
    exited: bool,
}

impl PaneSession {
    fn spawn(shell: &str, args: &[String], cwd: Option<PathBuf>, fg: [u8; 3], bg: [u8; 3]) -> Self {
        let mut grid = TerminalGrid::new(80, 24, fg, bg);
        let pty = match PtySession::spawn(shell, args, cwd.as_deref(), 80, 24) {
            Ok(pty) => Some(pty),
            Err(e) => {
                let msg = format!("cmux-windows: failed to start {shell}: {e}\r\n");
                grid.feed(msg.as_bytes());
                None
            }
        };
        Self {
            pty,
            grid,
            scanner: OscScanner::new(),
            cwd,
            cols: 80,
            rows: 24,
            exited: false,
        }
    }

    /// Drain PTY output into the grid; returns OSC events found.
    fn poll(&mut self) -> Vec<OscEvent> {
        let mut events = Vec::new();
        if let Some(pty) = self.pty.as_mut() {
            for chunk in pty.try_read() {
                events.extend(self.scanner.feed(&chunk));
                self.grid.feed(&chunk);
            }
            if !self.exited && !pty.is_alive() {
                self.exited = true;
                self.grid.feed(b"\r\n[process exited]\r\n");
            }
        }
        events
    }

    fn write(&mut self, data: &[u8]) {
        if let Some(pty) = self.pty.as_mut() {
            let _ = pty.write(data);
        }
        self.grid.scroll_to_bottom();
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.grid.resize(cols, rows);
        if let Some(pty) = self.pty.as_mut() {
            let _ = pty.resize(cols as u16, rows as u16);
        }
    }

    fn close(&mut self) {
        if let Some(pty) = self.pty.as_mut() {
            pty.kill();
        }
    }
}

/// Metrics and colours needed while drawing panes.
struct RenderCtx {
    font_id: FontId,
    font_id_bold: FontId,
    char_w: f32,
    line_h: f32,
    surface: Color32,
    border: Color32,
    accent: Color32,
    cursor_color: Color32,
}

fn egui_color(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Map an egui key to the lowercase name used in keybindings
/// (`"t"`, `"tab"`, `"arrowup"`, `"1"`, `"f5"`, ...).
fn key_name(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::Enter => "enter",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Space => "space",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Insert => "insert",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::ArrowUp => "arrowup",
        Key::ArrowDown => "arrowdown",
        Key::ArrowLeft => "arrowleft",
        Key::ArrowRight => "arrowright",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        Key::Equals => "equals",
        Key::Minus => "minus",
        Key::Comma => "comma",
        Key::Period => "period",
        Key::Slash => "slash",
        Key::Backslash => "backslash",
        Key::Semicolon => "semicolon",
        Key::Quote => "quote",
        Key::OpenBracket => "openbracket",
        Key::CloseBracket => "closebracket",
        Key::Backtick => "grave",
        _ => return None,
    })
}

/// Byte sequence a special (non-printable) key sends to the terminal.
fn special_key_bytes(key: Key) -> Option<&'static [u8]> {
    Some(match key {
        Key::Enter => b"\r",
        Key::Tab => b"\t",
        Key::Backspace => b"\x7f",
        Key::Escape => b"\x1b",
        Key::ArrowUp => b"\x1b[A",
        Key::ArrowDown => b"\x1b[B",
        Key::ArrowRight => b"\x1b[C",
        Key::ArrowLeft => b"\x1b[D",
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        Key::Delete => b"\x1b[3~",
        Key::Insert => b"\x1b[2~",
        Key::F1 => b"\x1bOP",
        Key::F2 => b"\x1bOQ",
        Key::F3 => b"\x1bOR",
        Key::F4 => b"\x1bOS",
        Key::F5 => b"\x1b[15~",
        Key::F6 => b"\x1b[17~",
        Key::F7 => b"\x1b[18~",
        Key::F8 => b"\x1b[19~",
        Key::F9 => b"\x1b[20~",
        Key::F10 => b"\x1b[21~",
        Key::F11 => b"\x1b[23~",
        Key::F12 => b"\x1b[24~",
        _ => return None,
    })
}

fn fmt_time(secs: u64) -> String {
    let s = secs % 86_400;
    format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)
}

pub struct CmuxApp {
    config: Config,
    keymap: KeyMap,
    tabs: Vec<Tab>,
    active_tab: usize,
    panes: HashMap<PaneId, PaneSession>,
    next_pane_id: PaneId,
    next_tab_id: TabId,
    sidebar_visible: bool,
    notifications_visible: bool,
    notifications: NotificationStore,
    font_scale: f32,
    notify_rx: Receiver<NotifyMessage>,
    pane_rects: HashMap<PaneId, Rect>,
    clipboard: Option<arboard::Clipboard>,
    last_branch_refresh: Instant,
    fg: [u8; 3],
    surface: [u8; 3],
    border: [u8; 3],
    accent: [u8; 3],
    cursor_color: [u8; 3],
}

impl CmuxApp {
    pub fn new(cc: &eframe::CreationContext<'_>, notify_rx: Receiver<NotifyMessage>) -> Self {
        // Terminal text uses egui's bundled monospace font (Hack), so
        // rendering is identical on every machine with no font files to
        // install.
        let config = Config::load();
        let keymap = KeyMap::from_config(&config.keys);
        let fg = parse_hex_color(&config.theme.foreground).unwrap_or([232, 232, 236]);
        let bg = parse_hex_color(&config.theme.background).unwrap_or([10, 10, 13]);
        let surface = parse_hex_color(&config.theme.surface).unwrap_or([20, 20, 25]);
        let border = parse_hex_color(&config.theme.border).unwrap_or([35, 35, 41]);
        let accent = parse_hex_color(&config.theme.accent).unwrap_or([76, 113, 242]);
        let cursor_color = parse_hex_color(&config.theme.cursor).unwrap_or([232, 232, 236]);
        let selection = parse_hex_color(&config.theme.selection).unwrap_or([38, 38, 51]);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui_color(bg);
        visuals.window_fill = egui_color(bg);
        visuals.extreme_bg_color = egui_color(bg);
        visuals.window_corner_radius = 6.0.into();
        visuals.selection.bg_fill = egui_color(selection);
        visuals.selection.stroke = Stroke::new(1.0_f32, egui_color(accent));
        visuals.widgets.inactive.bg_fill = egui_color(border);
        visuals.widgets.hovered.bg_fill = egui_color(selection);
        visuals.widgets.active.bg_fill = egui_color(selection);
        cc.egui_ctx.set_visuals(visuals);

        let mut app = Self {
            config,
            keymap,
            tabs: Vec::new(),
            active_tab: 0,
            panes: HashMap::new(),
            next_pane_id: 1,
            next_tab_id: 1,
            sidebar_visible: true,
            notifications_visible: false,
            notifications: NotificationStore::new(),
            font_scale: 1.0,
            notify_rx,
            pane_rects: HashMap::new(),
            clipboard: arboard::Clipboard::new().ok(),
            last_branch_refresh: Instant::now(),
            fg,
            surface,
            border,
            accent,
            cursor_color,
        };

        // Restore the previous session, or start with one tab.
        let mut restored = false;
        if app.config.restore_session {
            if let Some(snapshot) = session::load() {
                for saved in &snapshot.tabs {
                    let cwd = saved.cwd.as_ref().and_then(|c| {
                        let p = PathBuf::from(c);
                        if p.is_dir() {
                            Some(p)
                        } else {
                            None
                        }
                    });
                    app.new_tab(saved.name.clone(), cwd);
                }
                if !app.tabs.is_empty() {
                    app.active_tab = snapshot.active_tab.min(app.tabs.len() - 1);
                    restored = true;
                }
            }
        }
        if !restored {
            let home = dirs::home_dir();
            app.new_tab(tab_name_for(&home), home);
            // Open like cmux: two terminals side by side from the start.
            app.split_focused(SplitDirection::Vertical);
        }
        app
    }

    fn new_tab(&mut self, name: String, cwd: Option<PathBuf>) -> TabId {
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let session = PaneSession::spawn(
            &self.config.shell,
            &self.config.shell_args,
            cwd.clone(),
            self.fg,
            self.surface,
        );
        self.panes.insert(pane_id, session);
        self.tabs.push(Tab::new(tab_id, name, pane_id, cwd));
        self.active_tab = self.tabs.len() - 1;
        tab_id
    }

    fn new_tab_at_home(&mut self) {
        let home = dirs::home_dir();
        let name = tab_name_for(&home);
        self.new_tab(name, home);
    }

    fn close_pane(&mut self, pane_id: PaneId) {
        let Some(tab_idx) = self
            .tabs
            .iter()
            .position(|t| t.panes.contains_key(&pane_id))
        else {
            return;
        };
        let close_tab = !self.tabs[tab_idx].close_pane(pane_id);
        if let Some(mut session) = self.panes.remove(&pane_id) {
            session.close();
        }
        self.pane_rects.remove(&pane_id);
        if close_tab {
            self.tabs.remove(tab_idx);
            if self.tabs.is_empty() {
                self.new_tab_at_home();
            } else {
                self.active_tab = self.active_tab.min(self.tabs.len() - 1);
            }
        }
    }

    fn split_focused(&mut self, direction: SplitDirection) {
        if self.tabs.is_empty() {
            return;
        }
        let target = self.tabs[self.active_tab].focused;
        let cwd = self.tabs[self.active_tab]
            .panes
            .get(&target)
            .and_then(|p| p.cwd.clone());
        let new_id = self.next_pane_id;
        self.next_pane_id += 1;
        let shell = self.config.shell.clone();
        let shell_args = self.config.shell_args.clone();
        let session = PaneSession::spawn(&shell, &shell_args, cwd.clone(), self.fg, self.surface);
        self.panes.insert(new_id, session);
        self.tabs[self.active_tab].split_pane(target, direction, new_id, cwd);
    }

    fn focused_pane_id(&self) -> Option<PaneId> {
        self.tabs.get(self.active_tab).map(|t| t.focused)
    }

    fn write_focused(&mut self, data: &[u8]) {
        let Some(pane_id) = self.focused_pane_id() else {
            return;
        };
        if let Some(session) = self.panes.get_mut(&pane_id) {
            session.write(data);
        }
        // Typing in a pane clears its attention state.
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if let Some(pane) = tab.panes.get_mut(&pane_id) {
                pane.attention = false;
                pane.unread = 0;
            }
        }
    }

    fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // O egui-winit já converteu `\r\n` em `\n` no evento Paste;
        // repomos os fins de linha do Windows para um colar de várias
        // linhas executar linha a linha no PowerShell, como no
        // Windows Terminal.
        let normalized = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.write_focused(normalized.as_bytes());
    }

    fn paste_from_clipboard(&mut self) {
        if let Some(clipboard) = self.clipboard.as_mut() {
            if let Ok(text) = clipboard.get_text() {
                self.paste_text(&text);
            }
        }
    }

    fn clear_attention_of_active(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let focused = tab.focused;
            if let Some(pane) = tab.panes.get_mut(&focused) {
                pane.attention = false;
                pane.unread = 0;
            }
        }
    }

    fn jump_to_latest_unread(&mut self) {
        let Some(item) = self.notifications.latest_unread().cloned() else {
            return;
        };
        self.jump_to_notification(item.id);
    }

    fn jump_to_notification(&mut self, id: u64) {
        let Some(item) = self
            .notifications
            .items
            .iter()
            .find(|n| n.id == id)
            .cloned()
        else {
            return;
        };
        if let Some(idx) = self.tabs.iter().position(|t| t.id == item.tab_id) {
            self.active_tab = idx;
            self.tabs[idx].focused = item.pane_id;
            if let Some(pane) = self.tabs[idx].panes.get_mut(&item.pane_id) {
                pane.attention = false;
                pane.unread = 0;
            }
        }
        self.notifications.mark_read(id);
        self.notifications_visible = false;
    }

    fn focus_pane_direction(&mut self, dx: f32, dy: f32) {
        let Some(focused) = self.focused_pane_id() else {
            return;
        };
        let Some(focused_rect) = self.pane_rects.get(&focused).copied() else {
            return;
        };
        let center = focused_rect.center();
        let mut best: Option<(f32, PaneId)> = None;
        for (id, rect) in &self.pane_rects {
            if *id == focused {
                continue;
            }
            // Only panes in the same tab can be focused this way.
            if !self.tabs[self.active_tab].panes.contains_key(id) {
                continue;
            }
            let c = rect.center();
            let vx = c.x - center.x;
            let vy = c.y - center.y;
            let dot = vx * dx + vy * dy;
            if dot <= 0.0 {
                continue;
            }
            let dist = (vx * vx + vy * vy).sqrt();
            let off_axis = (vx * dy - vy * dx).abs();
            let score = dist + off_axis * 2.0;
            if best.map_or(true, |(s, _)| score < s) {
                best = Some((score, *id));
            }
        }
        if let Some((_, id)) = best {
            self.tabs[self.active_tab].focused = id;
            self.clear_attention_of_active();
        }
    }

    fn cycle_pane(&mut self, forward: bool) {
        if self.tabs.is_empty() {
            return;
        }
        let order = self.tabs[self.active_tab].pane_order();
        if order.len() < 2 {
            return;
        }
        let focused = self.tabs[self.active_tab].focused;
        let pos = order.iter().position(|p| *p == focused).unwrap_or(0);
        let next = if forward {
            order[(pos + 1) % order.len()]
        } else {
            order[(pos + order.len() - 1) % order.len()]
        };
        self.tabs[self.active_tab].focused = next;
        self.clear_attention_of_active();
    }

    fn do_action(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::NewTab => self.new_tab_at_home(),
            Action::ClosePane => {
                if let Some(id) = self.focused_pane_id() {
                    self.close_pane(id);
                }
            }
            Action::SplitRight => self.split_focused(SplitDirection::Vertical),
            Action::SplitDown => self.split_focused(SplitDirection::Horizontal),
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.clear_attention_of_active();
                }
            }
            Action::PrevTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + self.tabs.len() - 1) % self.tabs.len();
                    self.clear_attention_of_active();
                }
            }
            Action::TabNumber(n) => {
                let idx = (n - 1) as usize;
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.clear_attention_of_active();
                }
            }
            Action::NextPane => self.cycle_pane(true),
            Action::PrevPane => self.cycle_pane(false),
            Action::FocusPaneUp => self.focus_pane_direction(0.0, -1.0),
            Action::FocusPaneDown => self.focus_pane_direction(0.0, 1.0),
            Action::FocusPaneLeft => self.focus_pane_direction(-1.0, 0.0),
            Action::FocusPaneRight => self.focus_pane_direction(1.0, 0.0),
            Action::ToggleSidebar => self.sidebar_visible = !self.sidebar_visible,
            Action::ShowNotifications => self.notifications_visible = !self.notifications_visible,
            Action::JumpToLatestUnread => self.jump_to_latest_unread(),
            Action::MarkAllNotificationsRead => {
                self.notifications.mark_all_read();
                for tab in &mut self.tabs {
                    for pane in tab.panes.values_mut() {
                        pane.attention = false;
                        pane.unread = 0;
                    }
                }
            }
            Action::IncreaseFont => self.font_scale = (self.font_scale * 1.1).min(2.0),
            Action::DecreaseFont => self.font_scale = (self.font_scale / 1.1).max(0.5),
            Action::ResetFont => self.font_scale = 1.0,
            Action::ClearScrollback => {
                if let Some(id) = self.focused_pane_id() {
                    if let Some(session) = self.panes.get_mut(&id) {
                        session.grid.clear_scrollback();
                    }
                }
            }
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for event in &events {
            match event {
                // Colar: o egui-winit interceta o Ctrl+V / Ctrl+Shift+V /
                // Shift+Insert e transforma-o num evento Paste com o texto
                // do clipboard — nunca chega um evento Key com a tecla V,
                // por isso o ramo Ctrl+V em baixo, sozinho, nunca dispara.
                egui::Event::Paste(text) => {
                    self.paste_text(text);
                }
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } if *pressed => {
                    let Some(name) = key_name(*key) else {
                        continue;
                    };
                    // App shortcuts first (not on key repeat).
                    if !*repeat {
                        let combo = KeyCombo {
                            ctrl: modifiers.ctrl,
                            shift: modifiers.shift,
                            alt: modifiers.alt,
                            key: name.to_string(),
                        };
                        if let Some(action) = self.keymap.action_for(&combo) {
                            self.do_action(action, ctx);
                            continue;
                        }
                    }
                    // Terminal input.
                    if modifiers.ctrl && name.len() == 1 {
                        if name == "v" {
                            self.paste_from_clipboard();
                            continue;
                        }
                        let b = name.as_bytes()[0];
                        if b.is_ascii_lowercase() {
                            self.write_focused(&[b & 0x1f]);
                            continue;
                        }
                    }
                    if modifiers.alt && name.len() == 1 {
                        let mut bytes = vec![0x1b];
                        bytes.extend_from_slice(name.as_bytes());
                        self.write_focused(&bytes);
                        continue;
                    }
                    if let Some(bytes) = special_key_bytes(*key) {
                        self.write_focused(bytes);
                    }
                }
                egui::Event::Text(text) => {
                    self.write_focused(text.as_bytes());
                }
                _ => {}
            }
        }
    }

    fn poll_panes(&mut self) {
        let mut events: Vec<(TabId, PaneId, OscEvent)> = Vec::new();
        for tab in &self.tabs {
            for pane_id in tab.pane_order() {
                if let Some(session) = self.panes.get_mut(&pane_id) {
                    for event in session.poll() {
                        events.push((tab.id, pane_id, event));
                    }
                }
            }
        }
        for (tab_id, pane_id, event) in events {
            self.handle_osc(tab_id, pane_id, event);
        }
        if self.last_branch_refresh.elapsed() > Duration::from_secs(5) {
            self.last_branch_refresh = Instant::now();
            for tab in &mut self.tabs {
                for pane in tab.panes.values_mut() {
                    if let Some(cwd) = &pane.cwd {
                        pane.git_branch = git_branch(cwd);
                    }
                }
            }
        }
    }

    fn handle_osc(&mut self, tab_id: TabId, pane_id: PaneId, event: OscEvent) {
        match event {
            OscEvent::Notification { title, body } => {
                self.notifications
                    .push(tab_id, pane_id, title.clone(), body.clone());
                let active_tab_id = self.tabs.get(self.active_tab).map(|t| t.id);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let Some(pane) = tab.panes.get_mut(&pane_id) {
                        pane.last_notification = Some(body.clone());
                        pane.unread += 1;
                        let is_focused = tab.focused == pane_id && active_tab_id == Some(tab_id);
                        if !is_focused {
                            pane.attention = true;
                        }
                    }
                }
                toast::show(title.as_deref().unwrap_or("cmux-windows"), &body);
            }
            OscEvent::Cwd(path) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let Some(pane) = tab.panes.get_mut(&pane_id) {
                        pane.cwd = Some(path.clone());
                        pane.git_branch = git_branch(&path);
                    }
                }
                if let Some(session) = self.panes.get_mut(&pane_id) {
                    session.cwd = Some(path);
                }
            }
            OscEvent::Title(title) => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let Some(pane) = tab.panes.get_mut(&pane_id) {
                        pane.title = title;
                    }
                }
            }
        }
    }

    fn poll_notify(&mut self) {
        while let Ok(msg) = self.notify_rx.try_recv() {
            let (tab_id, pane_id) = match self.tabs.get(self.active_tab) {
                Some(tab) => (tab.id, tab.focused),
                None => continue,
            };
            self.notifications
                .push(tab_id, pane_id, msg.title.clone(), msg.body.clone());
            toast::show(msg.title.as_deref().unwrap_or("cmux-windows"), &msg.body);
        }
    }

    fn draw(&mut self, ctx: &egui::Context) {
        if self.sidebar_visible {
            self.draw_sidebar(ctx);
        }
        if self.notifications_visible {
            self.draw_notification_panel(ctx);
        }
        self.draw_status_bar(ctx);
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    return;
                }
                let area = ui.max_rect();
                let font_id = FontId::new(
                    self.config.font_size * self.font_scale,
                    FontFamily::Monospace,
                );
                // epaint bundles a single monospace weight (Hack); bold
                // cells use the same face, distinguished by colour.
                let font_id_bold = font_id.clone();
                let (char_w, line_h) =
                    ctx.fonts(|f| (f.glyph_width(&font_id, 'M'), f.row_height(&font_id)));
                let rc = RenderCtx {
                    font_id,
                    font_id_bold,
                    char_w: char_w.max(1.0),
                    line_h: line_h.max(1.0),
                    surface: egui_color(self.surface),
                    border: egui_color(self.border),
                    accent: egui_color(self.accent),
                    cursor_color: egui_color(self.cursor_color),
                };
                // Disjoint borrows: the tab tree and the pane sessions.
                let active = self.active_tab;
                let tab = &mut self.tabs[active];
                let focused = tab.focused;
                let root = &mut tab.root;
                let infos = &mut tab.panes;
                let panes = &mut self.panes;
                let pane_rects = &mut self.pane_rects;
                let mut paste_request = false;
                let clicked = render_node(
                    ui,
                    root,
                    focused,
                    infos,
                    panes,
                    &rc,
                    pane_rects,
                    area,
                    &mut paste_request,
                );
                if let Some(id) = clicked {
                    tab.focused = id;
                    if let Some(pane) = tab.panes.get_mut(&id) {
                        pane.attention = false;
                        pane.unread = 0;
                    }
                }
                // Botão direito num painel: cola o clipboard nesse painel
                // (o foco já foi atualizado em cima). É o comportamento do
                // Windows Terminal quando não há texto selecionado.
                if paste_request {
                    self.paste_from_clipboard();
                }
            });
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let mut switch_to: Option<usize> = None;
        let mut close_tab: Option<usize> = None;
        let mut new_tab = false;
        let mut show_notifications = false;
        let unread = self.notifications.unread_count();

        // cmux look: near-black sidebar, tab rows with a status dot, a
        // title line and a dim subtitle line, like the macOS app.
        let white = Color32::from_rgb(232, 232, 236);
        let dim = Color32::from_rgb(138, 138, 150);
        let row_active = Color32::from_rgb(31, 31, 39);
        let row_hover = Color32::from_rgb(22, 22, 28);
        let dot_green = Color32::from_rgb(53, 196, 141);
        let dot_grey = Color32::from_rgb(90, 90, 100);
        let accent = egui_color(self.accent);

        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(248.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("cmux").size(18.0).strong().color(white));
                    ui.label(RichText::new("windows").size(11.0).color(dim));
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, tab) in self.tabs.iter().enumerate() {
                        let active = idx == self.active_tab;
                        let focused = tab.panes.get(&tab.focused);
                        let title = focused
                            .map(|p| p.title.clone())
                            .unwrap_or_else(|| tab.name.clone());
                        let cwd = focused
                            .and_then(|p| p.cwd.as_ref())
                            .and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()))
                            .unwrap_or_default();
                        let branch = focused
                            .and_then(|p| p.git_branch.clone())
                            .unwrap_or_default();
                        let note = focused.and_then(|p| p.last_notification.clone());
                        let tab_unread: u32 = tab.panes.values().map(|p| p.unread).sum();
                        let attention = tab.panes.values().any(|p| p.attention);
                        let exited = self
                            .panes
                            .get(&tab.focused)
                            .map(|s| s.exited)
                            .unwrap_or(false);
                        let subtitle = if let Some(note) = &note {
                            note.clone()
                        } else if !branch.is_empty() {
                            format!("{cwd}  \u{e0a0} {branch}")
                        } else {
                            cwd.clone()
                        };

                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 48.0),
                            Sense::click(),
                        );
                        let hovered = resp.hovered();
                        if active {
                            ui.painter().rect_filled(rect, 6.0, row_active);
                            // Blue bar on the left edge of the active row.
                            let bar = Rect::from_min_size(
                                egui::pos2(rect.min.x, rect.min.y + 8.0),
                                Vec2::new(3.0, rect.height() - 16.0),
                            );
                            ui.painter().rect_filled(bar, 1.5, accent);
                        } else if hovered {
                            ui.painter().rect_filled(rect, 6.0, row_hover);
                        }
                        // Status dot: blue when a pane needs attention,
                        // green while the shell runs, grey when it exited.
                        let dot_color = if attention {
                            accent
                        } else if exited {
                            dot_grey
                        } else {
                            dot_green
                        };
                        ui.painter().circle_filled(
                            egui::pos2(rect.min.x + 16.0, rect.min.y + 15.0),
                            3.5,
                            dot_color,
                        );
                        // Title + subtitle, truncated to the row width.
                        let text_rect = Rect::from_min_max(
                            egui::pos2(rect.min.x + 30.0, rect.min.y + 5.0),
                            egui::pos2(rect.max.x - 10.0, rect.max.y - 5.0),
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(text_rect)
                                .layout(Layout::top_down(Align::LEFT)),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(title.clone()).size(13.0).color(white),
                                    )
                                    .truncate(),
                                );
                                if !subtitle.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(subtitle).size(11.0).color(dim),
                                        )
                                        .truncate(),
                                    );
                                }
                            },
                        );
                        // Unread badge on the right.
                        if tab_unread > 0 {
                            let center =
                                egui::pos2(rect.max.x - 16.0, rect.center().y);
                            ui.painter().circle_filled(center, 8.0, accent);
                            ui.painter().text(
                                center,
                                Align2::CENTER_CENTER,
                                tab_unread.to_string(),
                                egui::FontId::new(10.0, FontFamily::Proportional),
                                white,
                            );
                        } else if self.tabs.len() > 1 && hovered {
                            ui.painter().text(
                                egui::pos2(rect.max.x - 14.0, rect.center().y),
                                Align2::CENTER_CENTER,
                                "\u{d7}",
                                egui::FontId::new(14.0, FontFamily::Proportional),
                                dim,
                            );
                        }
                        if resp.clicked() {
                            let close_zone = tab_unread == 0
                                && self.tabs.len() > 1
                                && hovered
                                && resp
                                    .interact_pointer_pos()
                                    .map(|p| p.x > rect.max.x - 24.0)
                                    .unwrap_or(false);
                            if close_zone {
                                close_tab = Some(idx);
                            } else {
                                switch_to = Some(idx);
                            }
                        }
                        ui.add_space(2.0);
                    }
                });
                ui.separator();
                ui.add_space(4.0);
                if ui
                    .add_sized(
                        Vec2::new(ui.available_width(), 30.0),
                        egui::Button::new("+  New Tab"),
                    )
                    .clicked()
                {
                    new_tab = true;
                }
                let notif_label = if unread > 0 {
                    format!("Notifications  ({unread})")
                } else {
                    "Notifications".to_string()
                };
                if ui
                    .add_sized(
                        Vec2::new(ui.available_width(), 30.0),
                        egui::Button::new(notif_label),
                    )
                    .clicked()
                {
                    show_notifications = true;
                }
            });

        if let Some(idx) = switch_to {
            self.active_tab = idx;
            self.clear_attention_of_active();
        }
        if let Some(idx) = close_tab {
            // Close every pane of the tab.
            let pane_ids: Vec<PaneId> = self.tabs[idx].pane_order();
            for id in pane_ids {
                self.close_pane(id);
            }
        }
        if new_tab {
            self.new_tab_at_home();
        }
        if show_notifications {
            self.notifications_visible = true;
        }
    }

    fn draw_notification_panel(&mut self, ctx: &egui::Context) {
        let mut jump_to: Option<u64> = None;
        let mut mark_all = false;
        let mut clear_all = false;

        egui::Window::new("Notifications")
            .open(&mut self.notifications_visible)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Mark all read").clicked() {
                        mark_all = true;
                    }
                    if ui.button("Clear").clicked() {
                        clear_all = true;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.notifications.items.is_empty() {
                        ui.weak("No notifications yet. Agents ask for attention here when they finish a task or need input (OSC 9/99/777, or `cmux-windows notify`).");
                    }
                    for item in self.notifications.items.clone() {
                        let title = item
                            .title
                            .clone()
                            .unwrap_or_else(|| "Notification".to_string());
                        let label = format!(
                            "[{}] {}{}{}",
                            fmt_time(item.timestamp_secs),
                            title,
                            if item.read { "" } else { "  •" },
                            format!("\n{}", item.body)
                        );
                        if ui.button(label).clicked() {
                            jump_to = Some(item.id);
                        }
                    }
                });
            });

        if mark_all {
            self.notifications.mark_all_read();
            for tab in &mut self.tabs {
                for pane in tab.panes.values_mut() {
                    pane.attention = false;
                    pane.unread = 0;
                }
            }
        }
        if clear_all {
            self.notifications.clear();
        }
        if let Some(id) = jump_to {
            self.jump_to_notification(id);
        }
    }

    fn draw_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment(
                [r.left_top(), r.right_top()],
                Stroke::new(1.0_f32, egui_color(self.border)),
            );
            ui.horizontal(|ui| {
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    if let Some(pane) = tab.panes.get(&tab.focused) {
                        if let Some(cwd) = &pane.cwd {
                            ui.weak(cwd.to_string_lossy());
                        }
                        if let Some(branch) = &pane.git_branch {
                            ui.weak(format!(" {branch}"));
                        }
                    }
                    ui.weak(format!("Tab {}/{}", self.active_tab + 1, self.tabs.len()));
                }
                let unread = self.notifications.unread_count();
                if unread > 0 {
                    ui.weak(format!("{unread} unread"));
                }
            });
        });
    }

    fn save_session(&self) {
        let tabs: Vec<SavedTab> = self
            .tabs
            .iter()
            .map(|tab| {
                let cwd = tab
                    .panes
                    .get(&tab.focused)
                    .and_then(|p| p.cwd.clone())
                    .map(|c| c.to_string_lossy().into_owned());
                SavedTab {
                    name: tab.name.clone(),
                    cwd,
                }
            })
            .collect();
        let snapshot = SessionSnapshot {
            version: 1,
            tabs,
            active_tab: self.active_tab,
        };
        let _ = session::save(&snapshot);
    }
}

impl eframe::App for CmuxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_panes();
        self.poll_notify();
        self.handle_input(ctx);
        self.draw(ctx);
        // Terminal output arrives continuously; keep polling.
        ctx.request_repaint_after(Duration::from_millis(30));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session();
    }
}

fn tab_name_for(cwd: &Option<PathBuf>) -> String {
    cwd.as_ref()
        .and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Terminal".to_string())
}

/// Render one split-tree node into `rect`. Returns the id of a pane the
/// user clicked, if any.
fn render_node(
    ui: &mut Ui,
    node: &mut SplitNode,
    focused: PaneId,
    infos: &mut HashMap<PaneId, PaneInfo>,
    panes: &mut HashMap<PaneId, PaneSession>,
    rc: &RenderCtx,
    pane_rects: &mut HashMap<PaneId, Rect>,
    rect: Rect,
    paste_request: &mut bool,
) -> Option<PaneId> {
    match node {
        SplitNode::Pane(id) => render_pane(
            ui,
            *id,
            focused,
            infos,
            panes,
            rc,
            pane_rects,
            rect,
            paste_request,
        ),
        SplitNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let gap = 6.0;
            let (r1, r2) = match direction {
                SplitDirection::Vertical => {
                    let w1 = (rect.width() * *ratio - gap / 2.0).max(0.0);
                    (
                        Rect::from_min_size(rect.min, Vec2::new(w1, rect.height())),
                        Rect::from_min_size(
                            egui::pos2(rect.min.x + w1 + gap, rect.min.y),
                            Vec2::new((rect.width() - w1 - gap).max(0.0), rect.height()),
                        ),
                    )
                }
                SplitDirection::Horizontal => {
                    let h1 = (rect.height() * *ratio - gap / 2.0).max(0.0);
                    (
                        Rect::from_min_size(rect.min, Vec2::new(rect.width(), h1)),
                        Rect::from_min_size(
                            egui::pos2(rect.min.x, rect.min.y + h1 + gap),
                            Vec2::new(rect.width(), (rect.height() - h1 - gap).max(0.0)),
                        ),
                    )
                }
            };
            render_node(ui, first, focused, infos, panes, rc, pane_rects, r1, paste_request)
                .or_else(|| {
                    render_node(ui, second, focused, infos, panes, rc, pane_rects, r2, paste_request)
                })
        }
    }
}

/// Draw one terminal pane into `rect`. Returns the pane id when clicked.
fn render_pane(
    ui: &mut Ui,
    pane_id: PaneId,
    focused: PaneId,
    infos: &HashMap<PaneId, PaneInfo>,
    panes: &mut HashMap<PaneId, PaneSession>,
    rc: &RenderCtx,
    pane_rects: &mut HashMap<PaneId, Rect>,
    rect: Rect,
    paste_request: &mut bool,
) -> Option<PaneId> {
    let Some(session) = panes.get_mut(&pane_id) else {
        return None;
    };
    let Some(info) = infos.get(&pane_id) else {
        return None;
    };
    let focused = focused == pane_id;
    let attention = info.attention;

    // Terminal text sits on the pane surface, inset from the rounded border.
    let pad_x = 8.0;
    let pad_y = 6.0;
    let cols = (((rect.width() - 2.0 * pad_x) / rc.char_w) as usize).max(1);
    let rows = (((rect.height() - 2.0 * pad_y) / rc.line_h) as usize).max(1);
    session.resize(cols, rows);

    // Background.
    ui.painter().rect_filled(rect, 6.0, rc.surface);

    // Cells, grouped into runs of equal style on the same line.
    let cells = session.grid.cells();
    let mut run: Option<(
        usize,
        usize,
        usize,
        [u8; 3],
        Option<[u8; 3]>,
        bool,
        bool,
        String,
    )> = None;
    let flush = |run: &mut Option<(
        usize,
        usize,
        usize,
        [u8; 3],
        Option<[u8; 3]>,
        bool,
        bool,
        String,
    )>,
                 ui: &Ui,
                 rc: &RenderCtx| {
        if let Some((line, col0, col1, fg, bg, bold, underline, text)) = run.take() {
            let x = rect.min.x + pad_x + col0 as f32 * rc.char_w;
            let y = rect.min.y + pad_y + line as f32 * rc.line_h;
            if let Some(bg) = bg {
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        egui::pos2(x, y),
                        Vec2::new((col1 - col0) as f32 * rc.char_w, rc.line_h),
                    ),
                    0.0,
                    egui_color(bg),
                );
            }
            if !text.trim().is_empty() {
                let font_id = if bold { &rc.font_id_bold } else { &rc.font_id };
                ui.painter().text(
                    egui::pos2(x, y),
                    Align2::LEFT_TOP,
                    text.clone(),
                    font_id.clone(),
                    egui_color(fg),
                );
            }
            if underline {
                ui.painter().line_segment(
                    [
                        egui::pos2(x, y + rc.line_h - 1.0),
                        egui::pos2(x + (col1 - col0) as f32 * rc.char_w, y + rc.line_h - 1.0),
                    ],
                    Stroke::new(1.0_f32, egui_color(fg)),
                );
            }
        }
    };
    for cell in &cells {
        let same_style = match &run {
            Some((line, _, col1, fg, bg, bold, underline, _)) => {
                *line == cell.line
                    && *col1 == cell.col
                    && *fg == cell.fg
                    && *bg == cell.bg
                    && *bold == cell.bold
                    && *underline == cell.underline
            }
            None => false,
        };
        if same_style {
            let run = run.as_mut().unwrap();
            run.2 = cell.col + 1;
            run.7.push(cell.ch);
        } else {
            flush(&mut run, ui, rc);
            run = Some((
                cell.line,
                cell.col,
                cell.col + 1,
                cell.fg,
                cell.bg,
                cell.bold,
                cell.underline,
                cell.ch.to_string(),
            ));
        }
    }
    flush(&mut run, ui, rc);

    // Cursor block.
    let (cursor_line, cursor_col) = session.grid.cursor();
    if cursor_line < session.grid.rows() && cursor_col < session.grid.cols() {
        let cx = rect.min.x + pad_x + cursor_col as f32 * rc.char_w;
        let cy = rect.min.y + pad_y + cursor_line as f32 * rc.line_h;
        ui.painter().rect_filled(
            Rect::from_min_size(egui::pos2(cx, cy), Vec2::new(rc.char_w, rc.line_h)),
            0.0,
            rc.cursor_color,
        );
        if let Some(cell) = cells
            .iter()
            .find(|c| c.line == cursor_line && c.col == cursor_col)
        {
            ui.painter().text(
                egui::pos2(cx, cy),
                Align2::LEFT_TOP,
                cell.ch.to_string(),
                rc.font_id.clone(),
                rc.surface,
            );
        }
    }

    // Border: blue ring when a pane needs attention, blue when focused,
    // subtle otherwise.
    let (border_w, border_color) = if attention {
        (2.0_f32, rc.accent)
    } else if focused {
        (1.5_f32, rc.accent)
    } else {
        (1.0_f32, rc.border)
    };
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        6.0,
        Stroke::new(border_w, border_color),
        egui::StrokeKind::Outside,
    );

    // Interaction: click to focus, wheel to scroll back.
    let response = ui.interact(rect, ui.id().with(pane_id), Sense::click());
    if response.hovered() {
        let delta = ui.input(|i| i.smooth_scroll_delta);
        if delta.y != 0.0 {
            let lines = (delta.y / 20.0).round() as i32;
            if lines != 0 {
                session.grid.scroll(lines);
            }
        }
    }
    pane_rects.insert(pane_id, rect);

    if response.secondary_clicked() {
        *paste_request = true;
        return Some(pane_id);
    }
    if response.clicked() {
        Some(pane_id)
    } else {
        None
    }
}
