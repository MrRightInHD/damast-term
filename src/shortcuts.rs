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
