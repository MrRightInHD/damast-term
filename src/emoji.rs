//! Emoji font choice.
//!
//! Fedora (and with it Bazzite) ships "Noto Color Emoji" only in the COLRv1 format,
//! which the text renderer cannot draw: emoji stayed empty. Damast checks the
//! installed emoji fonts once and uses the first one it can draw.

use iced::Font;
use iced::advanced::graphics::text::{cosmic_text::fontdb, font_system};
use std::sync::OnceLock;

/// Family to draw emoji with (None: leave it to the normal font fallback)
pub fn font() -> Option<Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    *FONT.get_or_init(|| {
        let choice = choose();
        crate::debug_log!("emoji font: {choice:?}");
        choice.map(|name| Font::with_name(Box::leak(name.into_boxed_str())))
    })
}

fn choose() -> Option<String> {
    let mut system = font_system().write().ok()?;
    let db = system.raw().db_mut();
    // Preferred order: color fonts first, the monochrome Noto Emoji last
    let preferred = ["Noto Color Emoji", "Twemoji", "Twitter Color Emoji", "JoyPixels", "Noto Emoji"];
    let mut usable_fonts: Vec<(usize, String)> = Vec::new();
    for face in db.faces() {
        let Some((family, _)) = face.families.first() else { continue };
        let Some(rank) = preferred.iter().position(|p| p == family) else { continue };
        let path = match &face.source {
            fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => path.clone(),
            _ => continue,
        };
        if std::fs::read(&path).is_ok_and(|data| usable(&data)) {
            usable_fonts.push((rank, family.clone()));
        }
    }
    usable_fonts.sort();
    // Only step in when the default choice is not drawable
    match usable_fonts.first() {
        Some((0, _)) | None => None,
        Some((_, family)) => Some(family.clone()),
    }
}

/// Can the renderer draw this font? Bitmap color (CBDT/sbix), COLR version 0 and
/// plain outlines are fine; COLR version 1 without a bitmap fallback is not.
fn usable(data: &[u8]) -> bool {
    let u16_at = |o: usize| data.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |o: usize| data.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if data.starts_with(b"ttcf") {
        return true;
    }
    let Some(tables) = u16_at(4) else { return false };
    let mut colr_version = None;
    let mut bitmap = false;
    for i in 0..tables as usize {
        let record = 12 + i * 16;
        let Some(tag) = data.get(record..record + 4) else { return false };
        let offset = u32_at(record + 8).unwrap_or(0) as usize;
        match tag {
            b"CBDT" | b"sbix" => bitmap = true,
            b"COLR" => colr_version = u16_at(offset),
            _ => {}
        }
    }
    bitmap || colr_version.is_none_or(|v| v == 0)
}

/// Characters that are drawn as emoji
pub fn is_emoji(c: char, wide: bool, extra: Option<&[char]>) -> bool {
    let c = c as u32;
    (0x1F000..=0x1FAFF).contains(&c)
        || (wide && (0x2300..=0x2BFF).contains(&c))
        || extra.is_some_and(|e| e.contains(&'\u{FE0F}'))
}

#[cfg(test)]
mod tests {
    #[test]
    fn colr_versions() {
        // Minimal font header with one COLR table at offset 28
        let mut data = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        data.extend_from_slice(b"COLR");
        data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 2]);
        data.extend_from_slice(&[0, 1]);
        assert!(!super::usable(&data));
        let n = data.len();
        data[n - 1] = 0;
        assert!(super::usable(&data));
    }
}
