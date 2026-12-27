//! Translates key presses into the byte sequences shells and programs expect
//! (xterm compatible).

use alacritty_terminal::term::TermMode;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};

/// xterm modifier parameter: 1 + Shift(1) + Alt(2) + Ctrl(4)
fn modifier_param(mods: Modifiers) -> u8 {
    1 + mods.shift() as u8 + 2 * mods.alt() as u8 + 4 * mods.control() as u8
}

/// Cursor-like keys: ESC [ X or ESC O X (application mode) or ESC [ 1;m X
fn cursor_key(letter: char, mods: Modifiers, mode: TermMode) -> Vec<u8> {
    let m = modifier_param(mods);
    if m > 1 {
        format!("\x1b[1;{m}{letter}").into_bytes()
    } else if mode.contains(TermMode::APP_CURSOR) {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

/// Keys of the form ESC [ n ~ or ESC [ n;m ~
fn tilde_key(number: u8, mods: Modifiers) -> Vec<u8> {
    let m = modifier_param(mods);
    if m > 1 { format!("\x1b[{number};{m}~").into_bytes() } else { format!("\x1b[{number}~").into_bytes() }
}

/// F1-F4: ESC O P..S or ESC [ 1;m P..S
fn ss3_key(letter: char, mods: Modifiers) -> Vec<u8> {
    let m = modifier_param(mods);
    if m > 1 { format!("\x1b[1;{m}{letter}").into_bytes() } else { format!("\x1bO{letter}").into_bytes() }
}

fn with_alt(mods: Modifiers, mut bytes: Vec<u8>) -> Vec<u8> {
    if mods.alt() {
        bytes.insert(0, 0x1b);
    }
    bytes
}

/// Returns the bytes to send for a key press, or `None`
/// if the key sends nothing to the terminal.
pub fn encode(key: &Key, text: Option<&str>, mods: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    // macOS: Cmd combinations belong to the app, never to the shell
    if cfg!(target_os = "macos") && mods.logo() {
        return None;
    }
    if let Key::Named(named) = key {
        let bytes = match named {
            Named::Enter => with_alt(mods, b"\r".to_vec()),
            Named::Backspace => with_alt(mods, if mods.control() { vec![0x08] } else { vec![0x7f] }),
            Named::Tab => {
                if mods.shift() {
                    b"\x1b[Z".to_vec()
                } else {
                    with_alt(mods, b"\t".to_vec())
                }
            }
            Named::Escape => with_alt(mods, vec![0x1b]),
            Named::Space => {
                if mods.control() {
                    vec![0]
                } else {
                    with_alt(mods, b" ".to_vec())
                }
            }
            Named::ArrowUp => cursor_key('A', mods, mode),
            Named::ArrowDown => cursor_key('B', mods, mode),
            Named::ArrowRight => cursor_key('C', mods, mode),
            Named::ArrowLeft => cursor_key('D', mods, mode),
            Named::Home => cursor_key('H', mods, mode),
            Named::End => cursor_key('F', mods, mode),
            Named::Insert => tilde_key(2, mods),
            Named::Delete => tilde_key(3, mods),
            Named::PageUp => tilde_key(5, mods),
            Named::PageDown => tilde_key(6, mods),
            Named::F1 => ss3_key('P', mods),
            Named::F2 => ss3_key('Q', mods),
            Named::F3 => ss3_key('R', mods),
            Named::F4 => ss3_key('S', mods),
            Named::F5 => tilde_key(15, mods),
            Named::F6 => tilde_key(17, mods),
            Named::F7 => tilde_key(18, mods),
            Named::F8 => tilde_key(19, mods),
            Named::F9 => tilde_key(20, mods),
            Named::F10 => tilde_key(21, mods),
            Named::F11 => tilde_key(23, mods),
            Named::F12 => tilde_key(24, mods),
            _ => return None,
        };
        return Some(bytes);
    }

    // Ctrl + key -> control character
    if mods.control()
        && let Key::Character(c) = key
    {
        let mut chars = c.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            let control = match ch.to_ascii_lowercase() {
                c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
                '@' | '2' | ' ' => Some(0),
                '[' | '3' => Some(0x1b),
                '\\' | '4' => Some(0x1c),
                ']' | '5' => Some(0x1d),
                '^' | '6' => Some(0x1e),
                '_' | '-' | '7' | '/' => Some(0x1f),
                '8' | '?' => Some(0x7f),
                _ => None,
            };
            if let Some(byte) = control {
                return Some(with_alt(mods, vec![byte]));
            }
        }
    }

    // Normal text (incl. Shift, AltGr, umlauts ...)
    let text = text.filter(|t| !t.is_empty() && !t.chars().all(char::is_control))?;
    // On macOS Option types characters (Option+L = @ on German keyboards): send the character
    // as it is, without the ESC prefix that Alt adds elsewhere
    if cfg!(target_os = "macos") {
        return Some(text.as_bytes().to_vec());
    }
    Some(with_alt(mods, text.as_bytes().to_vec()))
}
