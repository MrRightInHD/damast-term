//! Farbschema von Damast.
//!
//! v0.1 enthält nur das Standard-Theme "Damast" (dunkler Stahl, kühles Blau).
//! Weitere Themes und eine Konfigurationsdatei folgen in v0.3.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use iced::Color;

#[derive(Debug, Clone)]
pub struct Theme {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub scrollbar: Rgb,
    /// Akzentfarbe der Oberfläche (aktiver Bereich, aktiver Tab)
    pub accent: Rgb,
    /// Farbe für den Sync-Modus
    pub sync: Rgb,
    /// Hintergrund der Tab-Leiste und Trennlinien
    pub chrome: Rgb,
    pub separator: Rgb,
    /// Gedämpfte Schrift für inaktive Tabs
    pub muted: Rgb,
    /// Die 16 Grundfarben (0-7 normal, 8-15 hell).
    pub ansi: [Rgb; 16],
}

const fn rgb(hex: u32) -> Rgb {
    Rgb { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: rgb(0x0f1216),
            foreground: rgb(0xd4d9e0),
            cursor: rgb(0x8fb4d8),
            selection: rgb(0x2b3d52),
            scrollbar: rgb(0x5a6b7d),
            accent: rgb(0x8fb4d8),
            sync: rgb(0xf0a04b),
            chrome: rgb(0x0a0d10),
            separator: rgb(0x252e38),
            muted: rgb(0x7d8896),
            ansi: [
                rgb(0x1b1f25), // schwarz
                rgb(0xe06c75), // rot
                rgb(0x98c379), // grün
                rgb(0xe5c07b), // gelb
                rgb(0x61afef), // blau
                rgb(0xc678dd), // magenta
                rgb(0x56b6c2), // cyan
                rgb(0xc8ccd4), // weiß
                rgb(0x4b5263), // hell schwarz (grau)
                rgb(0xff7b86), // hell rot
                rgb(0xb5e08a), // hell grün
                rgb(0xffd68a), // hell gelb
                rgb(0x7fc1ff), // hell blau
                rgb(0xd99bf0), // hell magenta
                rgb(0x6fd3df), // hell cyan
                rgb(0xffffff), // hell weiß
            ],
        }
    }
}

impl Theme {
    /// Wandelt eine Terminal-Farbe in eine Bildschirmfarbe um.
    /// Farben, die ein Programm per OSC 4/10/11 gesetzt hat, haben Vorrang.
    pub fn resolve(&self, color: AnsiColor, overrides: &Colors) -> Rgb {
        match color {
            AnsiColor::Spec(rgb) => rgb,
            AnsiColor::Indexed(index) => overrides[index as usize].unwrap_or_else(|| self.indexed(index)),
            AnsiColor::Named(named) => overrides[named].unwrap_or_else(|| self.named(named)),
        }
    }

    fn named(&self, named: NamedColor) -> Rgb {
        let index = named as usize;
        if index < 16 {
            return self.ansi[index];
        }
        match named {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.foreground, self.background),
            // DimBlack .. DimWhite
            _ => {
                let base = (index - NamedColor::DimBlack as usize).min(7);
                dim(self.ansi[base], self.background)
            }
        }
    }

    /// 256-Farben-Palette: 0-15 Theme, 16-231 Farbwürfel, 232-255 Graustufen.
    pub fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[index as usize],
            16..=231 => {
                let i = index - 16;
                let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb { r: step(i / 36), g: step((i / 6) % 6), b: step(i % 6) }
            }
            _ => {
                let v = 8 + (index - 232) * 10;
                Rgb { r: v, g: v, b: v }
            }
        }
    }
}

/// Abgedunkelte Variante einer Farbe (für "dim"-Text).
pub fn dim(color: Rgb, background: Rgb) -> Rgb {
    let mix = |a: u8, b: u8| ((a as f32) * 0.66 + (b as f32) * 0.34) as u8;
    Rgb { r: mix(color.r, background.r), g: mix(color.g, background.g), b: mix(color.b, background.b) }
}

pub fn to_iced(color: Rgb) -> Color {
    Color::from_rgb8(color.r, color.g, color.b)
}
