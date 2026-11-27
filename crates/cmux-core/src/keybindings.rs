//! Keyboard shortcuts.
//!
//! Combos are written as strings such as `"ctrl+t"`, `"ctrl+shift+u"` or
//! `"alt+arrowup"`, and can be overridden in the config file under `[keys]`
//! with the action names below (e.g. `new_tab = "ctrl+t"`).

use std::collections::HashMap;

/// Actions the app can perform from a keyboard shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    NewTab,
    ClosePane,
    SplitRight,
    SplitDown,
    NextTab,
    PrevTab,
    TabNumber(u8),
    NextPane,
    PrevPane,
    FocusPaneUp,
    FocusPaneDown,
    FocusPaneLeft,
    FocusPaneRight,
    ToggleSidebar,
    ShowNotifications,
    JumpToLatestUnread,
    MarkAllNotificationsRead,
    IncreaseFont,
    DecreaseFont,
    ResetFont,
    ClearScrollback,
    Quit,
}

/// The config-file name of an action (also used in `[keys]` overrides).
pub fn action_name(action: Action) -> &'static str {
    match action {
        Action::NewTab => "new_tab",
        Action::ClosePane => "close_pane",
        Action::SplitRight => "split_right",
        Action::SplitDown => "split_down",
        Action::NextTab => "next_tab",
        Action::PrevTab => "prev_tab",
        Action::TabNumber(n) => match n {
            1 => "tab_1",
            2 => "tab_2",
            3 => "tab_3",
            4 => "tab_4",
            5 => "tab_5",
            6 => "tab_6",
            7 => "tab_7",
            8 => "tab_8",
            _ => "tab_9",
        },
        Action::NextPane => "next_pane",
        Action::PrevPane => "prev_pane",
        Action::FocusPaneUp => "focus_pane_up",
        Action::FocusPaneDown => "focus_pane_down",
        Action::FocusPaneLeft => "focus_pane_left",
        Action::FocusPaneRight => "focus_pane_right",
        Action::ToggleSidebar => "toggle_sidebar",
        Action::ShowNotifications => "show_notifications",
        Action::JumpToLatestUnread => "jump_to_latest_unread",
        Action::MarkAllNotificationsRead => "mark_all_notifications_read",
        Action::IncreaseFont => "increase_font",
        Action::DecreaseFont => "decrease_font",
        Action::ResetFont => "reset_font",
        Action::ClearScrollback => "clear_scrollback",
        Action::Quit => "quit",
    }
}

fn action_from_name(name: &str) -> Option<Action> {
    Some(match name {
        "new_tab" => Action::NewTab,
        "close_pane" => Action::ClosePane,
        "split_right" => Action::SplitRight,
        "split_down" => Action::SplitDown,
        "next_tab" => Action::NextTab,
        "prev_tab" => Action::PrevTab,
        "tab_1" => Action::TabNumber(1),
        "tab_2" => Action::TabNumber(2),
        "tab_3" => Action::TabNumber(3),
        "tab_4" => Action::TabNumber(4),
        "tab_5" => Action::TabNumber(5),
        "tab_6" => Action::TabNumber(6),
        "tab_7" => Action::TabNumber(7),
        "tab_8" => Action::TabNumber(8),
        "tab_9" => Action::TabNumber(9),
        "next_pane" => Action::NextPane,
        "prev_pane" => Action::PrevPane,
        "focus_pane_up" => Action::FocusPaneUp,
        "focus_pane_down" => Action::FocusPaneDown,
        "focus_pane_left" => Action::FocusPaneLeft,
        "focus_pane_right" => Action::FocusPaneRight,
        "toggle_sidebar" => Action::ToggleSidebar,
        "show_notifications" => Action::ShowNotifications,
        "jump_to_latest_unread" => Action::JumpToLatestUnread,
        "mark_all_notifications_read" => Action::MarkAllNotificationsRead,
        "increase_font" => Action::IncreaseFont,
        "decrease_font" => Action::DecreaseFont,
        "reset_font" => Action::ResetFont,
        "clear_scrollback" => Action::ClearScrollback,
        "quit" => Action::Quit,
        _ => return None,
    })
}

/// A parsed key combination: modifiers plus one key name, lowercased.
/// Key names follow egui's `Key` naming in lowercase, e.g. `"t"`, `"tab"`,
/// `"arrowup"`, `"f5"`, `"1"`, `"equals"`, `"minus"`, `"0"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

/// Parse `"ctrl+shift+t"` into a `KeyCombo`. Returns `None` for an empty
/// string or a combo without a key.
pub fn parse_combo(s: &str) -> Option<KeyCombo> {
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut key: Option<String> = None;
    for part in s.split('+') {
        let part = part.trim().to_lowercase();
        match part.as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            "" => return None,
            other => {
                if key.is_some() {
                    return None;
                }
                key = Some(other.to_string());
            }
        }
    }
    Some(KeyCombo {
        ctrl,
        shift,
        alt,
        key: key?,
    })
}

/// The active key map: defaults plus config overrides.
#[derive(Debug, Clone)]
pub struct KeyMap {
    map: HashMap<KeyCombo, Action>,
}

impl KeyMap {
    pub fn defaults() -> Self {
        let mut map = HashMap::new();
        let mut bind = |combo: &str, action: Action| {
            if let Some(parsed) = parse_combo(combo) {
                map.insert(parsed, action);
            }
        };
        bind("ctrl+t", Action::NewTab);
        bind("ctrl+w", Action::ClosePane);
        bind("ctrl+d", Action::SplitRight);
        bind("ctrl+shift+d", Action::SplitDown);
        bind("ctrl+tab", Action::NextTab);
        bind("ctrl+shift+tab", Action::PrevTab);
        for n in 1..=9u8 {
            bind(&format!("ctrl+{n}"), Action::TabNumber(n));
        }
        bind("ctrl+shift+o", Action::NextPane);
        bind("ctrl+shift+i", Action::PrevPane);
        bind("alt+arrowup", Action::FocusPaneUp);
        bind("alt+arrowdown", Action::FocusPaneDown);
        bind("alt+arrowleft", Action::FocusPaneLeft);
        bind("alt+arrowright", Action::FocusPaneRight);
        bind("ctrl+b", Action::ToggleSidebar);
        bind("ctrl+i", Action::ShowNotifications);
        bind("ctrl+shift+u", Action::JumpToLatestUnread);
        bind("ctrl+shift+m", Action::MarkAllNotificationsRead);
        bind("ctrl+equals", Action::IncreaseFont);
        bind("ctrl+minus", Action::DecreaseFont);
        bind("ctrl+0", Action::ResetFont);
        bind("ctrl+k", Action::ClearScrollback);
        bind("ctrl+q", Action::Quit);
        Self { map }
    }

    /// Defaults with `[keys]` overrides from the config file applied.
    pub fn from_config(overrides: &HashMap<String, String>) -> Self {
        let mut keymap = Self::defaults();
        for (name, combo) in overrides {
            if let (Some(action), Some(parsed)) = (action_from_name(name), parse_combo(combo)) {
                // Remove any existing binding for this combo first, so an
                // override replaces rather than duplicates.
                keymap.map.retain(|_, a| *a != action);
                keymap.map.insert(parsed, action);
            }
        }
        keymap
    }

    pub fn action_for(&self, combo: &KeyCombo) -> Option<Action> {
        self.map.get(combo).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_combos() {
        assert_eq!(
            parse_combo("ctrl+shift+t"),
            Some(KeyCombo {
                ctrl: true,
                shift: true,
                alt: false,
                key: "t".to_string()
            })
        );
        assert_eq!(
            parse_combo("alt+ArrowUp"),
            Some(KeyCombo {
                ctrl: false,
                shift: false,
                alt: true,
                key: "arrowup".to_string()
            })
        );
        assert_eq!(parse_combo("ctrl"), None);
        assert_eq!(parse_combo(""), None);
        assert_eq!(parse_combo("ctrl+t+x"), None);
    }

    #[test]
    fn defaults_resolve() {
        let map = KeyMap::defaults();
        let combo = parse_combo("ctrl+t").unwrap();
        assert_eq!(map.action_for(&combo), Some(Action::NewTab));
        let combo = parse_combo("ctrl+3").unwrap();
        assert_eq!(map.action_for(&combo), Some(Action::TabNumber(3)));
        let combo = parse_combo("ctrl+z").unwrap();
        assert_eq!(map.action_for(&combo), None);
    }

    #[test]
    fn config_override_replaces() {
        let mut overrides = HashMap::new();
        overrides.insert("new_tab".to_string(), "ctrl+n".to_string());
        let map = KeyMap::from_config(&overrides);
        assert_eq!(
            map.action_for(&parse_combo("ctrl+n").unwrap()),
            Some(Action::NewTab)
        );
        assert_eq!(map.action_for(&parse_combo("ctrl+t").unwrap()), None);
    }
}
