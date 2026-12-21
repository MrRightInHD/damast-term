//! Damast's color schemes: built-in themes and custom theme files.
//!
//! A theme consists of background, text, cursor, selection and the 16
//! base colors. The UI colors (tab bar, dividers, frames) are derived
//! from them so that every theme stays readable.

use std::path::Path;

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use iced::Color;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct Theme {
    /// Technical name (e.g. "tokyo-night"), as written in the config
    pub id: String,
    /// Display name (e.g. "Tokyo Night")
    pub label: String,
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Accent color of the UI (active pane, active tab)
    pub accent: Rgb,
    /// Color for sync mode
    pub sync: Rgb,
    /// Background of the tab bar
    pub chrome: Rgb,
    pub separator: Rgb,
    /// Muted text (inactive tabs, hints)
    pub muted: Rgb,
    pub scrollbar: Rgb,
    /// The 16 base colors (0-7 normal, 8-15 bright)
    pub ansi: [Rgb; 16],
    /// Background opacity (0.0-1.0), comes from the config
    pub opacity: f32,
}

const fn rgb(hex: u32) -> Rgb {
    Rgb { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8;
    Rgb { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b) }
}

fn luminance(c: Rgb) -> f32 {
    (0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32) / 255.0
}

/// Raw data of a theme from which the UI colors are derived.
struct Palette {
    id: &'static str,
    label: &'static str,
    background: u32,
    foreground: u32,
    cursor: u32,
    selection: u32,
    accent: u32,
    sync: u32,
    ansi: [u32; 16],
}

impl Theme {
    #[allow(clippy::too_many_arguments)]
    fn build(
        id: String,
        label: String,
        background: Rgb,
        foreground: Rgb,
        cursor: Rgb,
        selection: Rgb,
        accent: Rgb,
        sync: Rgb,
        ansi: [Rgb; 16],
    ) -> Self {
        let light = luminance(background) > 0.5;
        let black = Rgb { r: 0, g: 0, b: 0 };
        let chrome = if light { mix(background, black, 0.06) } else { mix(background, black, 0.3) };
        Self {
            id,
            label,
            background,
            foreground,
            cursor,
            selection,
            accent,
            sync,
            chrome,
            separator: mix(background, foreground, if light { 0.18 } else { 0.13 }),
            muted: mix(foreground, background, 0.42),
            scrollbar: mix(background, foreground, 0.4),
            ansi,
            opacity: 1.0,
        }
    }

    fn from_palette(p: &Palette) -> Self {
        Self::build(
            p.id.to_string(),
            p.label.to_string(),
            rgb(p.background),
            rgb(p.foreground),
            rgb(p.cursor),
            rgb(p.selection),
            rgb(p.accent),
            rgb(p.sync),
            p.ansi.map(rgb),
        )
    }

    pub fn is_light(&self) -> bool {
        luminance(self.background) > 0.5
    }

    /// Background color with the opacity from the config.
    pub fn background_color(&self) -> Color {
        Color { a: self.opacity, ..to_iced(self.background) }
    }

    /// The tab bar is less transparent than the terminal area.
    pub fn chrome_color(&self) -> Color {
        Color { a: self.chrome_opacity(), ..to_iced(self.chrome) }
    }

    pub fn chrome_opacity(&self) -> f32 {
        self.opacity + (1.0 - self.opacity) * 0.6
    }

    pub fn separator_color(&self) -> Color {
        Color { a: self.opacity, ..to_iced(self.separator) }
    }

    /// Converts a terminal color into a screen color.
    /// Colors a program set via OSC 4/10/11 take precedence.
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

    /// 256-color palette: 0-15 theme, 16-231 color cube, 232-255 grayscale.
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

impl Default for Theme {
    fn default() -> Self {
        Theme::from_palette(&BUILTIN[0])
    }
}

/// Dimmed variant of a color (for "dim" text).
pub fn dim(color: Rgb, background: Rgb) -> Rgb {
    mix(color, background, 0.34)
}

pub fn to_iced(color: Rgb) -> Color {
    Color::from_rgb8(color.r, color.g, color.b)
}

// --- Custom themes from files ------------------------------------------------------

#[derive(Deserialize)]
struct ThemeFile {
    name: Option<String>,
    background: String,
    foreground: String,
    cursor: Option<String>,
    selection: Option<String>,
    accent: Option<String>,
    sync: Option<String>,
    colors: Vec<String>,
}

fn parse_hex(value: &str) -> Result<Rgb, String> {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err(trf!("Color \"{value}\" must look like #rrggbb", "Farbe \"{value}\" muss die Form #rrggbb haben"));
    }
    u32::from_str_radix(hex, 16)
        .map(rgb)
        .map_err(|_| trf!("Color \"{value}\" is invalid", "Farbe \"{value}\" ist ungültig"))
}

/// Loads a theme from a TOML file. The file name is the technical name.
pub fn load_file(path: &Path) -> Result<Theme, String> {
    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("custom").to_lowercase();
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: ThemeFile = toml::from_str(&text).map_err(|e| e.to_string())?;
    if file.colors.len() != 16 {
        return Err(trf!(
            "\"colors\" needs exactly 16 colors, found: {}",
            "\"colors\" braucht genau 16 Farben, gefunden: {}",
            file.colors.len()
        ));
    }
    let mut ansi = [Rgb { r: 0, g: 0, b: 0 }; 16];
    for (slot, value) in ansi.iter_mut().zip(&file.colors) {
        *slot = parse_hex(value)?;
    }
    let background = parse_hex(&file.background)?;
    let foreground = parse_hex(&file.foreground)?;
    let opt = |value: &Option<String>, fallback: Rgb| value.as_deref().map(parse_hex).unwrap_or(Ok(fallback));
    let cursor = opt(&file.cursor, foreground)?;
    let selection = opt(&file.selection, mix(background, foreground, 0.25))?;
    let accent = opt(&file.accent, ansi[4])?;
    let sync = opt(&file.sync, ansi[3])?;
    let label = file.name.unwrap_or_else(|| id.clone());
    Ok(Theme::build(id, label, background, foreground, cursor, selection, accent, sync, ansi))
}

/// All built-in themes.
pub fn builtin() -> Vec<Theme> {
    BUILTIN.iter().map(Theme::from_palette).collect()
}

// --- Built-in themes ----------------------------------------------------------------

#[rustfmt::skip]
const BUILTIN: &[Palette] = &[
    Palette { id: "damast", label: "Damast", background: 0x0f1216, foreground: 0xd4d9e0, cursor: 0x8fb4d8, selection: 0x2b3d52, accent: 0x8fb4d8, sync: 0xf0a04b,
        ansi: [0x1b1f25, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xc8ccd4,
               0x4b5263, 0xff7b86, 0xb5e08a, 0xffd68a, 0x7fc1ff, 0xd99bf0, 0x6fd3df, 0xffffff] },
    Palette { id: "matrix", label: "Matrix", background: 0x020c02, foreground: 0x33ff66, cursor: 0x7cff9c, selection: 0x0c4020, accent: 0x00ff41, sync: 0xe6ff4d,
        ansi: [0x0a1f0a, 0xe05050, 0x00ff41, 0xb8ff4d, 0x1fbf5f, 0x4dcc88, 0x66ffb2, 0xa0f0b0,
               0x2a4a2a, 0xff7070, 0x66ff8a, 0xd4ff80, 0x33d977, 0x70e0a0, 0x99ffcc, 0xd8ffe0] },
    Palette { id: "cyberpunk", label: "Cyberpunk", background: 0x0d0221, foreground: 0xe6f0ff, cursor: 0xfcee0a, selection: 0x3d1a6e, accent: 0xfcee0a, sync: 0xff2a6d,
        ansi: [0x1a0b33, 0xff003c, 0x00ff9f, 0xfcee0a, 0x00b8ff, 0xd300c5, 0x00f0ff, 0xd8d8e8,
               0x4b3a6b, 0xff4d6d, 0x66ffc2, 0xfff35c, 0x4dd2ff, 0xf05ce8, 0x66f7ff, 0xffffff] },
    Palette { id: "neon", label: "Neon", background: 0x0a0a12, foreground: 0xf0f0ff, cursor: 0xff00ff, selection: 0x2a1a4a, accent: 0x04d9ff, sync: 0xfff01f,
        ansi: [0x14141f, 0xff2079, 0x39ff14, 0xfff01f, 0x1f51ff, 0xbc13fe, 0x04d9ff, 0xe0e0f0,
               0x44445a, 0xff5fa2, 0x7aff5c, 0xfff56b, 0x5c84ff, 0xd45cff, 0x5ce6ff, 0xffffff] },
    Palette { id: "pikachu", label: "Pikachu", background: 0x1e1a0e, foreground: 0xfff3b0, cursor: 0xffd800, selection: 0x4a3c12, accent: 0xf7d02c, sync: 0xe8412c,
        ansi: [0x2b2414, 0xe8412c, 0x9bc53d, 0xf7d02c, 0x4a90d9, 0xd9727a, 0x6fc2b0, 0xf0e6c8,
               0x5c4a1e, 0xff6b4a, 0xb8e05c, 0xffe45c, 0x6cb0ff, 0xf094a0, 0x8fdcc8, 0xfffaf0] },
    Palette { id: "gold", label: "Gold", background: 0x14110a, foreground: 0xf5e6b8, cursor: 0xffd700, selection: 0x4a3e12, accent: 0xffd700, sync: 0xf07a6f,
        ansi: [0x241f12, 0xd9534f, 0x9fb85a, 0xffd700, 0x5f8fc7, 0xc084c0, 0x6fb8a8, 0xe8dcb8,
               0x55482a, 0xf07a6f, 0xbcd47a, 0xffe55c, 0x85aee0, 0xd8a6d8, 0x92d4c4, 0xfff8e0] },
    Palette { id: "silber", label: "Silver", background: 0x16181b, foreground: 0xdfe3e8, cursor: 0xc0c7d0, selection: 0x3a3f47, accent: 0xc0c7d0, sync: 0xf0a04b,
        ansi: [0x25282d, 0xd07070, 0x8fbf8f, 0xd8c878, 0x7fa7d8, 0xb093c8, 0x7fc0c8, 0xc8ccd2,
               0x5a606a, 0xf09090, 0xa8d8a8, 0xf0e098, 0xa0c4f0, 0xc8b0e0, 0xa0dce4, 0xffffff] },
    Palette { id: "bronze", label: "Bronze", background: 0x1c140e, foreground: 0xe8cfb0, cursor: 0xcd7f32, selection: 0x4a3220, accent: 0xcd7f32, sync: 0xe07a5f,
        ansi: [0x2a1e15, 0xc8553d, 0x8a9a5b, 0xcd7f32, 0x6b8fa3, 0xa8746a, 0x7fa39a, 0xd9c2a3,
               0x5e4532, 0xe07a5f, 0xa8b878, 0xe0a060, 0x8fb3c7, 0xc4948a, 0xa0c4bb, 0xf5e6d3] },
    Palette { id: "catppuccin-mocha", label: "Catppuccin Mocha", background: 0x1e1e2e, foreground: 0xcdd6f4, cursor: 0xf5e0dc, selection: 0x45475a, accent: 0xcba6f7, sync: 0xfab387,
        ansi: [0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
               0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8] },
    Palette { id: "catppuccin-latte", label: "Catppuccin Latte", background: 0xeff1f5, foreground: 0x4c4f69, cursor: 0xdc8a78, selection: 0xccd0da, accent: 0x8839ef, sync: 0xfe640b,
        ansi: [0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
               0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc] },
    Palette { id: "dracula", label: "Dracula", background: 0x282a36, foreground: 0xf8f8f2, cursor: 0xf8f8f2, selection: 0x44475a, accent: 0xbd93f9, sync: 0xffb86c,
        ansi: [0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
               0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff] },
    Palette { id: "nord", label: "Nord", background: 0x2e3440, foreground: 0xd8dee9, cursor: 0xd8dee9, selection: 0x434c5e, accent: 0x88c0d0, sync: 0xd08770,
        ansi: [0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
               0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4] },
    Palette { id: "gruvbox-dark", label: "Gruvbox Dark", background: 0x282828, foreground: 0xebdbb2, cursor: 0xebdbb2, selection: 0x504945, accent: 0x83a598, sync: 0xfe8019,
        ansi: [0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
               0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2] },
    Palette { id: "gruvbox-light", label: "Gruvbox Light", background: 0xfbf1c7, foreground: 0x3c3836, cursor: 0x3c3836, selection: 0xd5c4a1, accent: 0x076678, sync: 0xaf3a03,
        ansi: [0xfbf1c7, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0x7c6f64,
               0x928374, 0x9d0006, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x3c3836] },
    Palette { id: "tokyo-night", label: "Tokyo Night", background: 0x1a1b26, foreground: 0xc0caf5, cursor: 0xc0caf5, selection: 0x283457, accent: 0x7aa2f7, sync: 0xff9e64,
        ansi: [0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
               0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5] },
    Palette { id: "rose-pine", label: "Rosé Pine", background: 0x191724, foreground: 0xe0def4, cursor: 0xebbcba, selection: 0x403d52, accent: 0xc4a7e7, sync: 0xf6c177,
        ansi: [0x26233a, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
               0x6e6a86, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4] },
    Palette { id: "one-dark", label: "One Dark", background: 0x282c34, foreground: 0xabb2bf, cursor: 0x528bff, selection: 0x3e4451, accent: 0x61afef, sync: 0xd19a66,
        ansi: [0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
               0x5c6370, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff] },
    Palette { id: "everforest", label: "Everforest", background: 0x2d353b, foreground: 0xd3c6aa, cursor: 0xd3c6aa, selection: 0x475258, accent: 0xa7c080, sync: 0xe69875,
        ansi: [0x475258, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa,
               0x7a8478, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa] },
    Palette { id: "kanagawa", label: "Kanagawa", background: 0x1f1f28, foreground: 0xdcd7ba, cursor: 0xc8c093, selection: 0x2d4f67, accent: 0x7e9cd8, sync: 0xffa066,
        ansi: [0x090618, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093,
               0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba] },
    Palette { id: "solarized-dark", label: "Solarized Dark", background: 0x002b36, foreground: 0x839496, cursor: 0x93a1a1, selection: 0x073642, accent: 0x268bd2, sync: 0xcb4b16,
        ansi: [0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
               0x586e75, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3] },
    Palette { id: "solarized-light", label: "Solarized Light", background: 0xfdf6e3, foreground: 0x657b83, cursor: 0x586e75, selection: 0xe4ddc8, accent: 0x268bd2, sync: 0xcb4b16,
        ansi: [0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
               0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3] },
    Palette { id: "synthwave", label: "Synthwave '84", background: 0x262335, foreground: 0xf0eff1, cursor: 0xff7edb, selection: 0x463465, accent: 0xff7edb, sync: 0xf97e72,
        ansi: [0x262335, 0xfe4450, 0x72f1b8, 0xfede5d, 0x03edf9, 0xff7edb, 0x03edf9, 0xffffff,
               0x614d85, 0xfe4450, 0x72f1b8, 0xf97e72, 0x03edf9, 0xff7edb, 0x03edf9, 0xffffff] },
    Palette { id: "monokai", label: "Monokai", background: 0x272822, foreground: 0xf8f8f2, cursor: 0xf8f8f0, selection: 0x49483e, accent: 0x66d9ef, sync: 0xfd971f,
        ansi: [0x272822, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf8f8f2,
               0x75715e, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf9f8f5] },
    Palette { id: "github-dark", label: "GitHub Dark", background: 0x0d1117, foreground: 0xc9d1d9, cursor: 0xc9d1d9, selection: 0x1f3a5f, accent: 0x58a6ff, sync: 0xd29922,
        ansi: [0x484f58, 0xff7b72, 0x3fb950, 0xd29922, 0x58a6ff, 0xbc8cff, 0x39c5cf, 0xb1bac4,
               0x6e7681, 0xffa198, 0x56d364, 0xe3b341, 0x79c0ff, 0xd2a8ff, 0x56d4dd, 0xf0f6fc] },
    Palette { id: "ayu-dark", label: "Ayu Dark", background: 0x0b0e14, foreground: 0xbfbdb6, cursor: 0xe6b450, selection: 0x273747, accent: 0xe6b450, sync: 0xf07178,
        ansi: [0x11151c, 0xea6c73, 0x7fd962, 0xf9af4f, 0x53bdfa, 0xcda1fa, 0x90e1c6, 0xc7c7c7,
               0x686868, 0xf07178, 0xaad94c, 0xffb454, 0x59c2ff, 0xd2a6ff, 0x95e6cb, 0xffffff] },
    Palette { id: "night-owl", label: "Night Owl", background: 0x011627, foreground: 0xd6deeb, cursor: 0x80a4c2, selection: 0x1d3b53, accent: 0x82aaff, sync: 0xf78c6c,
        ansi: [0x011627, 0xef5350, 0x22da6e, 0xaddb67, 0x82aaff, 0xc792ea, 0x21c7a8, 0xffffff,
               0x575656, 0xef5350, 0x22da6e, 0xffeb95, 0x82aaff, 0xc792ea, 0x7fdbca, 0xffffff] },
    Palette { id: "amber", label: "Amber (Retro)", background: 0x1a1200, foreground: 0xffb000, cursor: 0xffb000, selection: 0x4a3300, accent: 0xffb000, sync: 0xff6a00,
        ansi: [0x1a1200, 0xff6a00, 0xffb000, 0xffcc00, 0xcc8800, 0xff9500, 0xffc040, 0xffb000,
               0x664400, 0xff8533, 0xffc533, 0xffdd55, 0xe0a020, 0xffaa33, 0xffd27a, 0xffe0a0] },
    Palette { id: "paper", label: "Paper", background: 0xf5f1e8, foreground: 0x2b2b2b, cursor: 0x2b2b2b, selection: 0xd8d2c0, accent: 0x2c5d9c, sync: 0xc0601a,
        ansi: [0x2b2b2b, 0xc0392b, 0x3c7a3c, 0xa0700a, 0x2c5d9c, 0x8e44ad, 0x1f7a7a, 0x8a8680,
               0x6b675f, 0xe74c3c, 0x4e9a4e, 0xc49a1a, 0x3a78c9, 0xa560c8, 0x2a9d9d, 0xfdfaf3] },
];
