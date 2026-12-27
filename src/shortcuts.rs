//! Damast's keyboard shortcuts. Checked before a key goes to the shell.

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::pane_grid::Direction;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    NewTab,
    ClosePane,
    NextTab,
    PrevTab,
    GotoTab(usize),
    /// Split side by side (vertical divider)
    SplitSideBySide,
    /// Split stacked (horizontal divider)
    SplitStacked,
    FocusPane(Direction),
    ToggleSync,
    /// Command palette
    Palette,
    /// Theme picker (via the palette)
    ThemePicker,
    /// Search in the active pane
    Search,
    /// Open the SSH window
    SshManager,
    Copy,
    /// Copy the command of the selected block
    CopyCommand,
    /// Jump to the previous/next command
    PrevBlock,
    NextBlock,
    Paste,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// AI: explain the selection, the selected or the last command
    Ai,
    /// AI: "# description" in the input line -> command
    AiCommand,
}

/// `key` is the key without modifiers (e.g. "t", not "T").
pub fn lookup(key: &Key, mods: Modifiers) -> Option<Action> {
    if cfg!(target_os = "macos") { lookup_mac(key, mods) } else { lookup_linux(key, mods) }
}

/// macOS: Cmd instead of Ctrl+Shift, like other Mac terminals. Ctrl stays free for the shell
/// (Ctrl+C), Option for typing characters (@ { [ | on many keyboards), so neither is used here.
fn lookup_mac(key: &Key, mods: Modifiers) -> Option<Action> {
    let cmd = mods.logo();
    let ctrl = mods.control();
    let shift = mods.shift();
    let alt = mods.alt();

    match key {
        Key::Character(c) => {
            let c = c.to_lowercase();
            if cmd && !ctrl && !alt {
                if !shift && let Ok(n @ 1..=9) = c.parse::<usize>() {
                    return Some(Action::GotoTab(n - 1));
                }
                return match (c.as_str(), shift) {
                    ("t", false) => Some(Action::NewTab),
                    ("w", false) => Some(Action::ClosePane),
                    ("d", false) => Some(Action::SplitSideBySide),
                    ("d", true) => Some(Action::SplitStacked),
                    ("s", true) => Some(Action::ToggleSync),
                    ("p", true) => Some(Action::Palette),
                    ("f", false) => Some(Action::Search),
                    // Cmd+H hides the app on macOS
                    ("h", true) => Some(Action::SshManager),
                    ("c", false) => Some(Action::Copy),
                    ("v", false) => Some(Action::Paste),
                    ("+" | "=", _) => Some(Action::ZoomIn),
                    ("-", false) => Some(Action::ZoomOut),
                    ("0", false) => Some(Action::ZoomReset),
                    ("a", true) => Some(Action::Ai),
                    _ => None,
                };
            }
            if cmd && alt && !ctrl && !shift && c == "c" {
                return Some(Action::CopyCommand);
            }
            None
        }
        Key::Named(named) => {
            if cmd && shift && !ctrl && !alt {
                match named {
                    Named::ArrowUp => return Some(Action::PrevBlock),
                    Named::ArrowDown => return Some(Action::NextBlock),
                    _ => {}
                }
            }
            if cmd && !shift && !ctrl && !alt && *named == Named::Enter {
                return Some(Action::AiCommand);
            }
            if cmd && alt && !ctrl && !shift {
                return match named {
                    Named::ArrowLeft => Some(Action::FocusPane(Direction::Left)),
                    Named::ArrowRight => Some(Action::FocusPane(Direction::Right)),
                    Named::ArrowUp => Some(Action::FocusPane(Direction::Up)),
                    Named::ArrowDown => Some(Action::FocusPane(Direction::Down)),
                    _ => None,
                };
            }
            if ctrl && !cmd && !alt && *named == Named::Tab {
                return Some(if shift { Action::PrevTab } else { Action::NextTab });
            }
            None
        }
        _ => None,
    }
}

fn lookup_linux(key: &Key, mods: Modifiers) -> Option<Action> {
    let ctrl = mods.control();
    let shift = mods.shift();
    let alt = mods.alt();

    match key {
        Key::Character(c) => {
            let c = c.to_lowercase();
            if ctrl && shift && !alt {
                return match c.as_str() {
                    "t" => Some(Action::NewTab),
                    "w" => Some(Action::ClosePane),
                    "d" => Some(Action::SplitSideBySide),
                    "e" => Some(Action::SplitStacked),
                    "s" => Some(Action::ToggleSync),
                    "p" => Some(Action::Palette),
                    "f" => Some(Action::Search),
                    "h" => Some(Action::SshManager),
                    "c" => Some(Action::Copy),
                    "v" => Some(Action::Paste),
                    "+" | "=" => Some(Action::ZoomIn),
                    "-" => Some(Action::ZoomOut),
                    "0" => Some(Action::ZoomReset),
                    "a" => Some(Action::Ai),
                    _ => None,
                };
            }
            if ctrl && shift && alt && c == "c" {
                return Some(Action::CopyCommand);
            }
            if alt
                && !ctrl
                && !shift
                && let Ok(n @ 1..=9) = c.parse::<usize>()
            {
                return Some(Action::GotoTab(n - 1));
            }
            None
        }
        Key::Named(named) => {
            if ctrl && shift && !alt {
                match named {
                    Named::ArrowUp => return Some(Action::PrevBlock),
                    Named::ArrowDown => return Some(Action::NextBlock),
                    _ => {}
                }
            }
            if ctrl && !shift && !alt {
                return match named {
                    Named::Enter => Some(Action::AiCommand),
                    Named::PageUp => Some(Action::PrevTab),
                    Named::PageDown => Some(Action::NextTab),
                    _ => None,
                };
            }
            if alt && !ctrl && !shift {
                return match named {
                    Named::ArrowLeft => Some(Action::FocusPane(Direction::Left)),
                    Named::ArrowRight => Some(Action::FocusPane(Direction::Right)),
                    Named::ArrowUp => Some(Action::FocusPane(Direction::Up)),
                    Named::ArrowDown => Some(Action::FocusPane(Direction::Down)),
                    _ => None,
                };
            }
            if shift && !ctrl && !alt && *named == Named::Insert {
                return Some(Action::Paste);
            }
            None
        }
        _ => None,
    }
}

/// Shortcut for display (palette, help). Empty if there is none.
pub fn label(action: Action) -> String {
    if cfg!(target_os = "macos") {
        return label_mac(action);
    }
    let english = match action {
        Action::NewTab => "Ctrl+Shift+T",
        Action::ClosePane => "Ctrl+Shift+W",
        Action::NextTab => "Ctrl+PgDn",
        Action::PrevTab => "Ctrl+PgUp",
        Action::GotoTab(_) => "Alt+1…9",
        Action::SplitSideBySide => "Ctrl+Shift+D",
        Action::SplitStacked => "Ctrl+Shift+E",
        Action::FocusPane(_) => "Alt+Arrows",
        Action::ToggleSync => "Ctrl+Shift+S",
        Action::Palette => "Ctrl+Shift+P",
        Action::ThemePicker => "",
        Action::Search => "Ctrl+Shift+F",
        Action::SshManager => "Ctrl+Shift+H",
        Action::Copy => "Ctrl+Shift+C",
        Action::CopyCommand => "Ctrl+Shift+Alt+C",
        Action::PrevBlock => "Ctrl+Shift+↑",
        Action::NextBlock => "Ctrl+Shift+↓",
        Action::Paste => "Ctrl+Shift+V",
        Action::ZoomIn => "Ctrl+Shift+Plus",
        Action::ZoomOut => "Ctrl+Shift+Minus",
        Action::ZoomReset => "Ctrl+Shift+0",
        Action::Ai => "Ctrl+Shift+A",
        Action::AiCommand => "Ctrl+Enter",
    };
    if crate::i18n::de() {
        english.replace("Ctrl+", "Strg+").replace("PgDn", "Bild↓").replace("PgUp", "Bild↑").replace("Arrows", "Pfeile")
    } else {
        english.to_string()
    }
}

/// macOS spelling with the usual symbols (⌃ Control, ⌥ Option, ⇧ Shift, ⌘ Command)
fn label_mac(action: Action) -> String {
    let label = match action {
        Action::NewTab => "⌘T",
        Action::ClosePane => "⌘W",
        Action::NextTab => "⌃Tab",
        Action::PrevTab => "⌃⇧Tab",
        Action::GotoTab(_) => "⌘1…9",
        Action::SplitSideBySide => "⌘D",
        Action::SplitStacked => "⇧⌘D",
        Action::FocusPane(_) => "⌥⌘←→↑↓",
        Action::ToggleSync => "⇧⌘S",
        Action::Palette => "⇧⌘P",
        Action::ThemePicker => "",
        Action::Search => "⌘F",
        Action::SshManager => "⇧⌘H",
        Action::Copy => "⌘C",
        Action::CopyCommand => "⌥⌘C",
        Action::PrevBlock => "⇧⌘↑",
        Action::NextBlock => "⇧⌘↓",
        Action::Paste => "⌘V",
        Action::ZoomIn => "⌘+",
        Action::ZoomOut => "⌘-",
        Action::ZoomReset => "⌘0",
        Action::Ai => "⇧⌘A",
        Action::AiCommand => "⌘↩",
    };
    label.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_keys() {
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(lookup_linux(&Key::Character("t".into()), ctrl_shift), Some(Action::NewTab));
        assert_eq!(lookup_linux(&Key::Character("t".into()), Modifiers::LOGO), None);
    }

    #[test]
    fn mac_keys() {
        let t = Key::Character("t".into());
        assert_eq!(lookup_mac(&t, Modifiers::LOGO), Some(Action::NewTab));
        assert_eq!(lookup_mac(&t, Modifiers::CTRL | Modifiers::SHIFT), None);
        // Option+digit types characters on many keyboards ([ ] | { }), it must not switch tabs
        assert_eq!(lookup_mac(&Key::Character("5".into()), Modifiers::ALT), None);
        assert_eq!(lookup_mac(&Key::Character("5".into()), Modifiers::LOGO), Some(Action::GotoTab(4)));
        assert_eq!(lookup_mac(&Key::Character("h".into()), Modifiers::LOGO), None);
        assert_eq!(
            lookup_mac(&Key::Character("d".into()), Modifiers::LOGO | Modifiers::SHIFT),
            Some(Action::SplitStacked)
        );
    }
}
