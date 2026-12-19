//! Tastenkürzel von Damast. Werden geprüft, bevor eine Taste an die Shell geht.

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
    /// Teilen nebeneinander (senkrechte Trennlinie)
    SplitSideBySide,
    /// Teilen untereinander (waagrechte Trennlinie)
    SplitStacked,
    FocusPane(Direction),
    ToggleSync,
    /// Befehlspalette
    Palette,
    /// Theme-Auswahl (über die Palette)
    ThemePicker,
    /// Suche im aktiven Bereich
    Search,
    /// SSH-Fenster öffnen
    SshManager,
    Copy,
    /// Befehl des markierten Blocks kopieren
    CopyCommand,
    /// Zum vorherigen/nächsten Befehl springen
    PrevBlock,
    NextBlock,
    Paste,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// KI: Markierung, markierten oder letzten Befehl erklären
    Ai,
    /// KI: "# Beschreibung" in der Eingabezeile -> Befehl
    AiCommand,
}

/// `key` ist die Taste ohne Modifikatoren (z. B. "t", nicht "T").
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

/// Kürzel zum Anzeigen (Palette, Hilfe). Leer, wenn es keins gibt.
pub fn label(action: Action) -> &'static str {
    match action {
        Action::NewTab => "Strg+Shift+T",
        Action::ClosePane => "Strg+Shift+W",
        Action::NextTab => "Strg+Bild↓",
        Action::PrevTab => "Strg+Bild↑",
        Action::GotoTab(_) => "Alt+1…9",
        Action::SplitSideBySide => "Strg+Shift+D",
        Action::SplitStacked => "Strg+Shift+E",
        Action::FocusPane(_) => "Alt+Pfeile",
        Action::ToggleSync => "Strg+Shift+S",
        Action::Palette => "Strg+Shift+P",
        Action::ThemePicker => "",
        Action::Search => "Strg+Shift+F",
        Action::SshManager => "Strg+Shift+H",
        Action::Copy => "Strg+Shift+C",
        Action::CopyCommand => "Strg+Shift+Alt+C",
        Action::PrevBlock => "Strg+Shift+↑",
        Action::NextBlock => "Strg+Shift+↓",
        Action::Paste => "Strg+Shift+V",
        Action::ZoomIn => "Strg+Shift+Plus",
        Action::ZoomOut => "Strg+Shift+Minus",
        Action::ZoomReset => "Strg+Shift+0",
        Action::Ai => "Strg+Shift+A",
        Action::AiCommand => "Strg+Enter",
    }
}
