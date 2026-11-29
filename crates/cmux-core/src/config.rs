//! Configuration for cmux-windows.
//!
//! Loaded from `%APPDATA%\cmux-windows\config.toml` on Windows
//! (`~/.config/cmux-windows/config.toml` elsewhere). Every field has a
//! default, so an empty or missing file works fine.
//!
//! As a convenience, font and colour settings are also read from the
//! Ghostty config (`%APPDATA%\ghostty\config` / `~/.config/ghostty/config`)
//! when present, mirroring what cmux does on macOS. Explicit
//! cmux-windows settings always win over Ghostty's.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// Default shell on Windows.
#[cfg(windows)]
pub const DEFAULT_SHELL: &str = "powershell.exe";
/// Default shell elsewhere (only used for host-side checks).
#[cfg(not(windows))]
pub const DEFAULT_SHELL: &str = "powershell.exe";

/// Default font size in points.
pub const DEFAULT_FONT_SIZE: f32 = 13.0;
/// Default TCP port (localhost) the app listens on for `cmux-windows notify`.
pub const DEFAULT_NOTIFY_PORT: u16 = 45931;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// Window background (gaps, sidebar, status bar), `#rrggbb`.
    pub background: String,
    /// Terminal pane background, `#rrggbb`.
    pub surface: String,
    /// Terminal foreground, `#rrggbb`.
    pub foreground: String,
    /// Cursor colour, `#rrggbb`.
    pub cursor: String,
    /// Accent colour used for attention rings and badges (cmux blue), `#rrggbb`.
    pub accent: String,
    /// Selection background, `#rrggbb`.
    pub selection: String,
    /// Subtle border colour for panes and separators, `#rrggbb`.
    pub border: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: "#0a0a0d".to_string(),
            surface: "#141419".to_string(),
            foreground: "#e8e8ec".to_string(),
            cursor: "#e8e8ec".to_string(),
            accent: "#4c71f2".to_string(),
            selection: "#262633".to_string(),
            border: "#232329".to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Shell executable to spawn in new panes.
    pub shell: String,
    /// Extra arguments passed to the shell.
    pub shell_args: Vec<String>,
    /// Terminal font size in points.
    pub font_size: f32,
    /// Colours.
    pub theme: Theme,
    /// Keybinding overrides: action name -> combo, e.g. `new_tab = "ctrl+t"`.
    /// See `keybindings::action_name` for the action names.
    pub keys: HashMap<String, String>,
    /// Localhost TCP port the app listens on for `cmux-windows notify`.
    pub notify_port: u16,
    /// Restore the previous session (tabs and working directories) on launch.
    pub restore_session: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shell: DEFAULT_SHELL.to_string(),
            shell_args: Vec::new(),
            font_size: DEFAULT_FONT_SIZE,
            theme: Theme::default(),
            keys: HashMap::new(),
            notify_port: DEFAULT_NOTIFY_PORT,
            restore_session: true,
        }
    }
}

/// Partial config used when loading from disk, so that only fields the
/// user actually wrote override the defaults (and the Ghostty settings).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PartialConfig {
    shell: Option<String>,
    shell_args: Option<Vec<String>>,
    font_size: Option<f32>,
    theme: Option<PartialTheme>,
    keys: Option<HashMap<String, String>>,
    notify_port: Option<u16>,
    restore_session: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PartialTheme {
    background: Option<String>,
    surface: Option<String>,
    foreground: Option<String>,
    cursor: Option<String>,
    accent: Option<String>,
    selection: Option<String>,
    border: Option<String>,
}

/// Parse a `#rrggbb` colour into `[r, g, b]`. Accepts an optional leading `#`.
pub fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Path of the cmux-windows config file.
pub fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("cmux-windows").join("config.toml"))
}

/// Path of the Ghostty config file, if the user has one.
pub fn ghostty_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("ghostty").join("config"))
}

impl Config {
    /// Load the config file if it exists, otherwise return defaults.
    /// Ghostty font/colour settings are applied first, then overridden by
    /// any field the cmux-windows config file actually sets.
    pub fn load() -> Self {
        let mut cfg = Config::default();
        cfg.apply_ghostty_config();
        if let Some(path) = config_path() {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(file_cfg) = toml::from_str::<PartialConfig>(&text) {
                    cfg.apply_partial(file_cfg);
                }
            }
        }
        cfg
    }

    fn apply_partial(&mut self, p: PartialConfig) {
        if let Some(shell) = p.shell {
            self.shell = shell;
        }
        if let Some(args) = p.shell_args {
            self.shell_args = args;
        }
        if let Some(size) = p.font_size {
            self.font_size = size;
        }
        if let Some(theme) = p.theme {
            if let Some(v) = theme.background {
                self.theme.background = v;
            }
            if let Some(v) = theme.surface {
                self.theme.surface = v;
            }
            if let Some(v) = theme.foreground {
                self.theme.foreground = v;
            }
            if let Some(v) = theme.cursor {
                self.theme.cursor = v;
            }
            if let Some(v) = theme.accent {
                self.theme.accent = v;
            }
            if let Some(v) = theme.selection {
                self.theme.selection = v;
            }
            if let Some(v) = theme.border {
                self.theme.border = v;
            }
        }
        if let Some(keys) = p.keys {
            for (action, combo) in keys {
                self.keys.insert(action, combo);
            }
        }
        if let Some(port) = p.notify_port {
            self.notify_port = port;
        }
        if let Some(restore) = p.restore_session {
            self.restore_session = restore;
        }
    }

    /// Read font/colour keys from the Ghostty config, if present.
    /// Keys understood: `font-family`, `font-size`, `background`,
    /// `foreground`, `cursor-color`.
    fn apply_ghostty_config(&mut self) {
        let Some(path) = ghostty_config_path() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "font-size" => {
                    if let Ok(size) = value.parse::<f32>() {
                        self.font_size = size;
                    }
                }
                "background" => {
                    if parse_hex_color(value).is_some() {
                        self.theme.background = value.to_string();
                    }
                }
                "foreground" => {
                    if parse_hex_color(value).is_some() {
                        self.theme.foreground = value.to_string();
                    }
                }
                "cursor-color" => {
                    if parse_hex_color(value).is_some() {
                        self.theme.cursor = value.to_string();
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex_color("#4c71f2"), Some([0x4c, 0x71, 0xf2]));
        assert_eq!(parse_hex_color("1e1e2e"), Some([0x1e, 0x1e, 0x2e]));
        assert_eq!(parse_hex_color("#xyz"), None);
        assert_eq!(parse_hex_color("#12345"), None);
    }

    #[test]
    fn config_from_toml() {
        let cfg: Config = toml::from_str(
            r##"
            shell = "pwsh.exe"
            font_size = 14.0
            [theme]
            background = "#000000"
            "##,
        )
        .unwrap();
        assert_eq!(cfg.shell, "pwsh.exe");
        assert_eq!(cfg.font_size, 14.0);
        assert_eq!(cfg.theme.background, "#000000");
        // Untouched theme keys keep their defaults.
        assert_eq!(cfg.theme.foreground, "#e8e8ec");
        assert_eq!(cfg.notify_port, DEFAULT_NOTIFY_PORT);
    }

    #[test]
    fn config_defaults() {
        let cfg = Config::default();
        assert_eq!(cfg.shell, "powershell.exe");
        assert_eq!(cfg.restore_session, true);
    }
}
