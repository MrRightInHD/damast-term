//! Bilder im Terminal: Kitty-Grafikprotokoll, Sixel und iTerm2-Inline-Bilder.
//!
//! Der Filter in `shell.rs` fängt die Bildsequenzen ab, bevor der Terminal-Parser sie
//! sieht. Das Bild wandert hierher in den Speicher, ins Zeichenraster kommen dafür
//! Leerzeichen mit einem unsichtbaren Link ("dmst-i-<bild>-<zeile>"). Diese Zellen
//! scrollen mit dem Text, und das Widget zeichnet das Bild an ihrer Stelle.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::widget::image::Handle;

/// Präfix der Platzhalter-Links
pub const IMAGE_LINK: &str = "dmst-i-";
/// Größte Bildkante in Pixeln (Schutz vor riesigen Bildern)
const MAX_DIMENSION: u32 = 10_000;
/// Größte Datenmenge einer einzelnen Bildsequenz
pub const MAX_SEQUENCE: usize = 128 * 1024 * 1024;

pub struct Frame {
    pub handle: Handle,
    pub delay: Duration,
}

pub struct StoredImage {
    pub frames: Vec<Frame>,
    /// Gesamtdauer einer Runde (Animation), 0 = Standbild
    pub cycle: Duration,
    /// Größe auf dem Bildschirm in logischen Pixeln
    pub display: (f32, f32),
    bytes: usize,
    created: Instant,
}

impl StoredImage {
    /// Bild, das gerade gezeigt wird (bei Animationen abhängig von der Zeit).
    pub fn current(&self) -> &Handle {
        if self.frames.len() <= 1 || self.cycle.is_zero() {
            return &self.frames[0].handle;
        }
        let mut t = Duration::from_nanos((self.created.elapsed().as_nanos() % self.cycle.as_nanos()) as u64);
        for frame in &self.frames {
            if t < frame.delay {
                return &frame.handle;
            }
            t -= frame.delay;
        }
        &self.frames[0].handle
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }
}

/// Dekodiertes Bild vor dem Ablegen im Speicher.
pub struct Decoded {
    pub frames: Vec<(image::RgbaImage, Duration)>,
}

impl Decoded {
    fn single(image: image::RgbaImage) -> Self {
        Self { frames: vec![(image, Duration::ZERO)] }
    }

    fn size(&self) -> (u32, u32) {
        self.frames.first().map(|(i, _)| i.dimensions()).unwrap_or((0, 0))
    }
}

/// Gewünschte Größe in Zellen oder Pixeln (aus dem Protokoll).
#[derive(Debug, Clone, Copy, Default)]
pub struct Sizing {
    pub columns: Option<f32>,
    pub rows: Option<f32>,
    pub width_px: Option<f32>,
    pub height_px: Option<f32>,
    pub width_percent: Option<f32>,
    pub height_percent: Option<f32>,
    /// Seitenverhältnis beibehalten, wenn nur eine Seite vorgegeben ist
    pub keep_aspect: bool,
}

/// Wo und wie groß ein Bild ins Raster kommt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub id: u32,
    pub columns: usize,
    pub rows: usize,
}

#[derive(Default)]
pub struct ImageStore {
    pub images: HashMap<u32, StoredImage>,
    /// Kitty-Bildnummer -> eigene Nummer
    kitty: HashMap<u32, u32>,
    next: u32,
    bytes: usize,
    limit: usize,
    /// Zellgröße und Breite des Terminals (setzt das Terminal bei jeder Größenänderung)
    pub cell: (f32, f32),
    pub columns: usize,
    pub lines: usize,
}

pub type SharedImages = Arc<Mutex<ImageStore>>;

impl ImageStore {
    pub fn new(limit_mb: usize) -> Self {
        Self { limit: limit_mb.max(1) * 1024 * 1024, cell: (8.0, 16.0), columns: 80, lines: 24, ..Default::default() }
    }

    pub fn set_limit(&mut self, limit_mb: usize) {
        self.limit = limit_mb.max(1) * 1024 * 1024;
        self.evict();
    }

    pub fn has_animation(&self) -> bool {
        self.images.values().any(StoredImage::is_animated)
    }

    /// Legt ein Bild ab und berechnet seine Größe in Zellen.
    pub fn store(&mut self, decoded: Decoded, sizing: Sizing, kitty_id: Option<u32>) -> Placement {
        let (w, h) = decoded.size();
        let (cw, ch) = self.cell;
        let max_width = self.columns as f32 * cw;
        let max_height = self.lines as f32 * ch;
        let (mut dw, mut dh) = target_size(w as f32, h as f32, sizing, (cw, ch), (max_width, max_height));
        // Nie breiter als das Terminal (sonst würde der Platzhalter umbrechen)
        if dw > max_width && dw > 0.0 {
            dh *= max_width / dw;
            dw = max_width;
        }
        let columns = ((dw / cw).ceil() as usize).clamp(1, self.columns.max(1));
        let rows = ((dh / ch).ceil() as usize).max(1);

        let mut bytes = 0;
        let mut cycle = Duration::ZERO;
        let frames: Vec<Frame> = decoded
            .frames
            .into_iter()
            .map(|(image, delay)| {
                bytes += image.as_raw().len();
                cycle += delay;
                let (fw, fh) = image.dimensions();
                Frame { handle: Handle::from_rgba(fw, fh, image.into_raw()), delay }
            })
            .collect();

        self.next = self.next.wrapping_add(1).max(1);
        let id = self.next;
        self.images.insert(id, StoredImage { frames, cycle, display: (dw, dh), bytes, created: Instant::now() });
        self.bytes += bytes;
        if let Some(kitty_id) = kitty_id {
            self.kitty.insert(kitty_id, id);
        }
        self.evict();
        Placement { id, columns, rows }
    }

    /// Ein schon übertragenes Kitty-Bild noch einmal anzeigen.
    pub fn place_kitty(&mut self, kitty_id: u32, sizing: Sizing) -> Option<Placement> {
        let id = *self.kitty.get(&kitty_id)?;
        let image = self.images.get(&id)?;
        let (cw, ch) = self.cell;
        let (w, h) = image.display;
        let (dw, dh) = target_size(w, h, sizing, (cw, ch), (self.columns as f32 * cw, self.lines as f32 * ch));
        if (dw, dh) == (w, h) {
            return Some(Placement {
                id,
                columns: ((w / cw).ceil() as usize).clamp(1, self.columns.max(1)),
                rows: ((h / ch).ceil() as usize).max(1),
            });
        }
        // Andere Größe: eigener Eintrag mit denselben Bilddaten
        let frames = image.frames.iter().map(|f| Frame { handle: f.handle.clone(), delay: f.delay }).collect();
        let cycle = image.cycle;
        self.next = self.next.wrapping_add(1).max(1);
        let new = self.next;
        self.images.insert(new, StoredImage { frames, cycle, display: (dw, dh), bytes: 0, created: Instant::now() });
        Some(Placement {
            id: new,
            columns: ((dw / cw).ceil() as usize).clamp(1, self.columns.max(1)),
            rows: ((dh / ch).ceil() as usize).max(1),
        })
    }

    pub fn has_kitty(&self, kitty_id: u32) -> bool {
        self.kitty.get(&kitty_id).is_some_and(|id| self.images.contains_key(id))
    }

    pub fn delete_kitty(&mut self, kitty_id: u32) {
        if let Some(id) = self.kitty.remove(&kitty_id) {
            self.remove(id);
        }
    }

    pub fn clear(&mut self) {
        self.images.clear();
        self.kitty.clear();
        self.bytes = 0;
    }

    fn remove(&mut self, id: u32) {
        if let Some(image) = self.images.remove(&id) {
            self.bytes = self.bytes.saturating_sub(image.bytes);
        }
    }

    /// Entfernt Bilder, die nicht mehr im Raster stehen (Kitty-Bilder bleiben,
    /// die können später noch einmal platziert werden).
    pub fn retain_visible(&mut self, alive: &std::collections::HashSet<u32>) {
        let kitty: std::collections::HashSet<u32> = self.kitty.values().copied().collect();
        let dead: Vec<u32> =
            self.images.keys().copied().filter(|id| !alive.contains(id) && !kitty.contains(id)).collect();
        for id in dead {
            self.remove(id);
        }
    }

    /// Älteste Bilder fallen heraus, wenn die Obergrenze überschritten ist.
    fn evict(&mut self) {
        while self.bytes > self.limit && self.images.len() > 1 {
            let Some(oldest) = self.images.iter().min_by_key(|(_, i)| i.created).map(|(id, _)| *id) else { break };
            self.remove(oldest);
            self.kitty.retain(|_, id| *id != oldest);
        }
    }
}

/// Anzeigegröße in Pixeln aus Originalgröße und Vorgaben.
fn target_size(w: f32, h: f32, sizing: Sizing, cell: (f32, f32), max: (f32, f32)) -> (f32, f32) {
    let width =
        sizing.width_px.or(sizing.columns.map(|c| c * cell.0)).or(sizing.width_percent.map(|p| max.0 * p / 100.0));
    let height =
        sizing.height_px.or(sizing.rows.map(|r| r * cell.1)).or(sizing.height_percent.map(|p| max.1 * p / 100.0));
    match (width, height) {
        (Some(dw), Some(dh)) if sizing.keep_aspect && w > 0.0 && h > 0.0 => {
            // In die vorgegebene Fläche einpassen
            let scale = (dw / w).min(dh / h);
            (w * scale, h * scale)
        }
        (Some(dw), Some(dh)) => (dw, dh),
        (Some(dw), None) if w > 0.0 => (dw, h * dw / w),
        (None, Some(dh)) if h > 0.0 => (w * dh / h, dh),
        _ => (w, h),
    }
}

// --- Dekodieren --------------------------------------------------------------------

/// PNG, JPEG, GIF (mit Animation), WebP oder BMP.
pub fn decode_file_bytes(bytes: &[u8]) -> Result<Decoded, String> {
    let format = image::guess_format(bytes).map_err(|_| "unbekanntes Bildformat".to_string())?;
    if format == image::ImageFormat::Gif {
        use image::AnimationDecoder;
        let decoder =
            image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| format!("GIF: {e}"))?;
        let mut frames = Vec::new();
        for frame in decoder.into_frames().take(1000) {
            let frame = frame.map_err(|e| format!("GIF: {e}"))?;
            let (num, den) = frame.delay().numer_denom_ms();
            // Browser behandeln sehr kurze Verzögerungen als 100 ms
            let ms = num.checked_div(den).unwrap_or(100);
            let delay = Duration::from_millis(if ms < 20 { 100 } else { ms as u64 });
            frames.push((frame.into_buffer(), delay));
        }
        if frames.is_empty() {
            return Err("GIF ohne Bilder".into());
        }
        check_size(frames[0].0.dimensions())?;
        if frames.len() == 1 {
            frames[0].1 = Duration::ZERO;
        }
        return Ok(Decoded { frames });
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let image = reader.decode().map_err(|e| format!("Bild: {e}"))?;
    check_size((image.width(), image.height()))?;
    Ok(Decoded::single(image.into_rgba8()))
}

fn check_size((w, h): (u32, u32)) -> Result<(), String> {
    if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION {
        return Err(format!("Bildgröße {w}x{h} nicht unterstützt"));
    }
    Ok(())
}

/// Rohdaten RGB (24) oder RGBA (32).
fn decode_raw(data: &[u8], format: u32, w: u32, h: u32) -> Result<Decoded, String> {
    check_size((w, h))?;
    let pixels = (w * h) as usize;
    let image = match format {
        32 if data.len() >= pixels * 4 => image::RgbaImage::from_raw(w, h, data[..pixels * 4].to_vec()),
        24 if data.len() >= pixels * 3 => {
            let mut rgba = Vec::with_capacity(pixels * 4);
            for px in data[..pixels * 3].chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            image::RgbaImage::from_raw(w, h, rgba)
        }
        _ => None,
    };
    image.map(Decoded::single).ok_or_else(|| "Rohdaten passen nicht zur Bildgröße".into())
}

// --- Kitty-Grafikprotokoll -----------------------------------------------------------

/// Schlüssel einer Kitty-Steuersequenz ("a=T,f=100,i=3").
#[derive(Debug, Clone, Default)]
pub struct KittyCommand {
    keys: HashMap<char, String>,
}

impl KittyCommand {
    pub fn parse(control: &str) -> Self {
        let keys = control
            .split(',')
            .filter_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                let mut chars = k.chars();
                let key = chars.next()?;
                chars.next().is_none().then(|| (key, v.to_string()))
            })
            .collect();
        Self { keys }
    }

    fn char(&self, key: char, default: char) -> char {
        self.keys.get(&key).and_then(|v| v.chars().next()).unwrap_or(default)
    }

    fn num(&self, key: char) -> Option<u32> {
        self.keys.get(&key).and_then(|v| v.parse().ok())
    }

    fn int(&self, key: char) -> Option<i64> {
        self.keys.get(&key).and_then(|v| v.parse().ok())
    }

    pub fn more_chunks(&self) -> bool {
        self.num('m') == Some(1)
    }

    pub fn action(&self) -> char {
        self.char('a', 't')
    }

    pub fn id(&self) -> u32 {
        self.num('i').unwrap_or(0)
    }

    pub fn quiet(&self) -> u32 {
        self.num('q').unwrap_or(0)
    }

    /// Cursor nach dem Bild nicht bewegen (C=1)
    pub fn keep_cursor(&self) -> bool {
        self.num('C') == Some(1)
    }

    pub fn delete_target(&self) -> char {
        self.char('d', 'a')
    }

    pub fn sizing(&self) -> Sizing {
        Sizing {
            columns: self.num('c').filter(|v| *v > 0).map(|v| v as f32),
            rows: self.num('r').filter(|v| *v > 0).map(|v| v as f32),
            keep_aspect: false,
            ..Default::default()
        }
    }

    /// Antwort an das Programm, falls gewünscht. `None` = keine Antwort.
    pub fn reply(&self, result: &Result<(), String>) -> Option<Vec<u8>> {
        let id = self.id();
        let quiet = self.quiet();
        if id == 0 || quiet >= 2 || (quiet == 1 && result.is_ok()) {
            return None;
        }
        let mut head = format!("i={id}");
        if let Some(p) = self.num('p') {
            head.push_str(&format!(",p={p}"));
        }
        let message = match result {
            Ok(()) => "OK".to_string(),
            Err(err) if err.contains(':') => err.clone(),
            Err(err) => format!("EINVAL:{err}"),
        };
        Some(format!("\x1b_G{head};{message}\x1b\\").into_bytes())
    }

    /// Dekodiert die Nutzdaten (schon base64-dekodiert) nach Format und Übertragungsart.
    pub fn decode(&self, payload: &[u8]) -> Result<Decoded, String> {
        let medium = self.char('t', 'd');
        let mut data = match medium {
            'd' => payload.to_vec(),
            'f' | 't' => {
                let path = String::from_utf8(payload.to_vec()).map_err(|_| "EINVAL:Pfad".to_string())?;
                let data = read_image_file(&path)?;
                // Temporäre Dateien löscht das Terminal (so will es das Protokoll)
                if medium == 't' && path.contains("tty-graphics-protocol") {
                    let _ = std::fs::remove_file(&path);
                }
                data
            }
            _ => return Err("EINVAL:Übertragungsart nicht unterstützt".into()),
        };
        if self.char('o', ' ') == 'z' {
            let mut inflated = Vec::new();
            flate2::read::ZlibDecoder::new(&data[..])
                .take(MAX_SEQUENCE as u64)
                .read_to_end(&mut inflated)
                .map_err(|_| "EINVAL:zlib".to_string())?;
            data = inflated;
        }
        match self.num('f').unwrap_or(32) {
            100 => decode_file_bytes(&data),
            format @ (24 | 32) => {
                let w = self.num('s').ok_or("EINVAL:Breite fehlt")?;
                let h = self.num('v').ok_or("EINVAL:Höhe fehlt")?;
                decode_raw(&data, format, w, h)
            }
            _ => Err("EINVAL:Format nicht unterstützt".into()),
        }
    }

    /// Unterstützte Teile prüfen, bevor etwas dekodiert wird.
    pub fn unsupported(&self) -> Option<String> {
        if self.num('U') == Some(1) {
            return Some("EINVAL:Unicode-Platzhalter nicht unterstützt".into());
        }
        if self.int('z').is_some_and(|z| z < -1_073_741_824) {
            return Some("EINVAL:z".into());
        }
        None
    }
}

/// Liest eine Bilddatei für Kitty (t=f/t). Nur normale Dateien, keine Systempfade.
fn read_image_file(path: &str) -> Result<Vec<u8>, String> {
    if ["/proc/", "/sys/", "/dev/"].iter().any(|p| path.starts_with(p)) {
        return Err("EPERM:Pfad nicht erlaubt".into());
    }
    let meta = std::fs::metadata(path).map_err(|_| "ENOENT:Datei nicht gefunden".to_string())?;
    if !meta.is_file() || meta.len() as usize > MAX_SEQUENCE {
        return Err("EINVAL:keine normale Datei".into());
    }
    std::fs::read(path).map_err(|_| "ENOENT:Datei nicht lesbar".into())
}

// --- iTerm2 (OSC 1337) ---------------------------------------------------------------

/// Kopf einer iTerm2-Datei: "File=name=...;size=...;inline=1;width=auto".
pub struct ItermHeader {
    pub inline: bool,
    pub sizing: Sizing,
}

pub fn parse_iterm_header(header: &str) -> ItermHeader {
    let mut inline = false;
    let mut sizing = Sizing { keep_aspect: true, ..Default::default() };
    for pair in header.split(';') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        match key {
            "inline" => inline = value == "1",
            "preserveAspectRatio" => sizing.keep_aspect = value != "0",
            "width" | "height" => {
                let (cells, px, percent) = parse_iterm_dimension(value);
                if key == "width" {
                    (sizing.columns, sizing.width_px, sizing.width_percent) = (cells, px, percent);
                } else {
                    (sizing.rows, sizing.height_px, sizing.height_percent) = (cells, px, percent);
                }
            }
            _ => {}
        }
    }
    ItermHeader { inline, sizing }
}

fn parse_iterm_dimension(value: &str) -> (Option<f32>, Option<f32>, Option<f32>) {
    if value == "auto" || value.is_empty() {
        (None, None, None)
    } else if let Some(px) = value.strip_suffix("px") {
        (None, px.parse().ok(), None)
    } else if let Some(percent) = value.strip_suffix('%') {
        (None, None, percent.parse().ok())
    } else {
        (value.parse().ok(), None, None)
    }
}

// --- Sixel -----------------------------------------------------------------------------

/// Dekodiert Sixel-Daten (alles nach dem "q" bis vor das Ende der Sequenz).
pub fn decode_sixel(params: &str, data: &[u8]) -> Result<Decoded, String> {
    // P2 = 1: nicht gesetzte Pixel bleiben durchsichtig
    let transparent = params.split(';').nth(1).is_some_and(|p| p == "1");
    let mut palette: Vec<[u8; 4]> = default_sixel_palette();
    palette.resize(256, [0, 0, 0, 255]);
    let mut color = 0usize;
    let (mut x, mut y) = (0usize, 0usize);
    let (mut width, mut height) = (0usize, 0usize);
    let mut pixels: Vec<[u8; 4]> = Vec::new();
    let mut stride = 0usize;
    let background = if transparent { [0, 0, 0, 0] } else { [0, 0, 0, 255] };

    // Fläche bei Bedarf vergrößern
    let ensure = |pixels: &mut Vec<[u8; 4]>, stride: &mut usize, w: usize, h: usize| -> Result<(), String> {
        if w > MAX_DIMENSION as usize || h > MAX_DIMENSION as usize {
            return Err("Sixel-Bild zu groß".into());
        }
        let rows = pixels.len().checked_div(*stride).unwrap_or(0);
        if w > *stride || h > rows {
            let new_stride = w.max(*stride).next_power_of_two().min(MAX_DIMENSION as usize).max(w);
            let new_rows = h.max(rows);
            let mut grown = vec![background; new_stride * new_rows];
            for row in 0..rows {
                grown[row * new_stride..row * new_stride + *stride]
                    .copy_from_slice(&pixels[row * *stride..(row + 1) * *stride]);
            }
            *pixels = grown;
            *stride = new_stride;
        }
        Ok(())
    };

    let mut i = 0;
    let number = |data: &[u8], i: &mut usize| -> Option<usize> {
        let start = *i;
        while *i < data.len() && data[*i].is_ascii_digit() {
            *i += 1;
        }
        std::str::from_utf8(&data[start..*i]).ok()?.parse().ok()
    };
    while i < data.len() {
        let c = data[i];
        match c {
            b'"' => {
                // Rasterangaben: Pan;Pad;Ph;Pv (Größe als Hinweis)
                i += 1;
                let mut values = Vec::new();
                loop {
                    values.push(number(data, &mut i).unwrap_or(0));
                    if i < data.len() && data[i] == b';' {
                        i += 1;
                    } else {
                        break;
                    }
                }
                if let (Some(&w), Some(&h)) = (values.get(2), values.get(3))
                    && w > 0
                    && h > 0
                {
                    ensure(&mut pixels, &mut stride, w, h)?;
                    width = width.max(w);
                    height = height.max(h);
                }
            }
            b'#' => {
                i += 1;
                let index = number(data, &mut i).unwrap_or(0).min(255);
                if i < data.len() && data[i] == b';' {
                    let mut values = Vec::new();
                    while i < data.len() && data[i] == b';' {
                        i += 1;
                        values.push(number(data, &mut i).unwrap_or(0));
                    }
                    if values.len() >= 4 {
                        let rgb = if values[0] == 1 {
                            hls_to_rgb(values[1], values[2], values[3])
                        } else {
                            let p = |v: usize| (v.min(100) * 255 / 100) as u8;
                            [p(values[1]), p(values[2]), p(values[3])]
                        };
                        palette[index] = [rgb[0], rgb[1], rgb[2], 255];
                    }
                }
                color = index;
            }
            b'!' => {
                i += 1;
                let count = number(data, &mut i).unwrap_or(1).clamp(1, MAX_DIMENSION as usize);
                if i < data.len() && (0x3f..=0x7e).contains(&data[i]) {
                    let bits = data[i] - 0x3f;
                    ensure(&mut pixels, &mut stride, x + count, y + 6)?;
                    for dx in 0..count {
                        paint(&mut pixels, stride, x + dx, y, bits, palette[color]);
                    }
                    x += count;
                    width = width.max(x);
                    if bits != 0 {
                        height = height.max(y + (8 - bits.leading_zeros() as usize));
                    }
                    i += 1;
                }
            }
            b'$' => {
                x = 0;
                i += 1;
            }
            b'-' => {
                x = 0;
                y += 6;
                i += 1;
            }
            0x3f..=0x7e => {
                let bits = c - 0x3f;
                ensure(&mut pixels, &mut stride, x + 1, y + 6)?;
                paint(&mut pixels, stride, x, y, bits, palette[color]);
                x += 1;
                width = width.max(x);
                if bits != 0 {
                    // Höchstes gesetztes Bit bestimmt die tatsächliche Höhe
                    height = height.max(y + (8 - bits.leading_zeros() as usize));
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    if width == 0 || height == 0 {
        return Err("leeres Sixel-Bild".into());
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        for col in 0..width {
            let px = pixels.get(row * stride + col).copied().unwrap_or(background);
            rgba.extend_from_slice(&px);
        }
    }
    image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .map(Decoded::single)
        .ok_or_else(|| "Sixel-Bild ungültig".into())
}

fn paint(pixels: &mut [[u8; 4]], stride: usize, x: usize, y: usize, bits: u8, color: [u8; 4]) {
    for bit in 0..6 {
        if bits & (1 << bit) != 0
            && let Some(px) = pixels.get_mut((y + bit) * stride + x)
        {
            *px = color;
        }
    }
}

/// Sixel-HLS (Farbton 0-360 mit Blau bei 0, Helligkeit und Sättigung 0-100) nach RGB.
fn hls_to_rgb(h: usize, l: usize, s: usize) -> [u8; 3] {
    let h = ((h + 240) % 360) as f32 / 360.0;
    let l = l.min(100) as f32 / 100.0;
    let s = s.min(100) as f32 / 100.0;
    if s == 0.0 {
        let v = (l * 255.0) as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

/// Startfarben wie beim VT340.
fn default_sixel_palette() -> Vec<[u8; 4]> {
    let pct = |r: u32, g: u32, b: u32| [(r * 255 / 100) as u8, (g * 255 / 100) as u8, (b * 255 / 100) as u8, 255];
    vec![
        pct(0, 0, 0),
        pct(20, 20, 80),
        pct(80, 13, 13),
        pct(20, 80, 20),
        pct(80, 20, 80),
        pct(20, 80, 80),
        pct(80, 80, 20),
        pct(53, 53, 53),
        pct(26, 26, 26),
        pct(33, 33, 60),
        pct(60, 26, 26),
        pct(33, 60, 33),
        pct(60, 33, 60),
        pct(33, 60, 60),
        pct(60, 60, 33),
        pct(80, 80, 80),
    ]
}

/// Platzhalter ins Raster: pro Bildzeile Leerzeichen mit Link, danach Cursor wie vom
/// Protokoll verlangt. `output_link`: Ausgabe-Markierung eines Befehls, die danach
/// wieder geöffnet werden muss.
/// Wo der Cursor nach einem Bild steht.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CursorAfter {
    /// Rechts neben der letzten Bildzeile (Kitty, iTerm2)
    Right,
    /// Am Anfang der Zeile unter dem Bild (Sixel, wie xterm und foot)
    Below,
    /// Wo er vorher war (Kitty mit C=1)
    Stay,
}

pub fn placeholder(placement: Placement, cursor: CursorAfter, output_link: Option<&str>) -> String {
    let Placement { id, columns, rows } = placement;
    let mut out = String::new();
    // Automatischen Umbruch kurz aus: das Bild darf nie in die nächste Zeile laufen
    out.push_str("\x1b[?7l");
    for row in 0..rows {
        out.push_str(&format!("\x1b]8;id={IMAGE_LINK}{id}-{row};damast:i\x1b\\"));
        out.push_str(&" ".repeat(columns));
        out.push_str("\x1b]8;;\x1b\\");
        if let Some(link) = output_link {
            out.push_str(link);
        }
        if row + 1 < rows {
            // Eine Zeile tiefer (scrollt bei Bedarf), zurück an den Anfang des Bildes
            out.push_str(&format!("\n\x1b[{columns}D"));
        }
    }
    out.push_str("\x1b[?7h");
    match cursor {
        CursorAfter::Right => {}
        CursorAfter::Below => out.push_str(&format!("\n\x1b[{columns}D")),
        CursorAfter::Stay => {
            if rows > 1 {
                out.push_str(&format!("\x1b[{}A", rows - 1));
            }
            out.push_str(&format!("\x1b[{columns}D"));
        }
    }
    out
}

/// Bildnummer und Zeile aus einem Platzhalter-Link.
pub fn parse_link(id: &str) -> Option<(u32, usize)> {
    let rest = id.strip_prefix(IMAGE_LINK)?;
    let (image, row) = rest.split_once('-')?;
    Some((image.parse().ok()?, row.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_keys() {
        let cmd = KittyCommand::parse("a=T,f=24,s=2,v=1,i=7,q=1,C=1");
        assert_eq!(cmd.action(), 'T');
        assert_eq!(cmd.id(), 7);
        assert!(cmd.keep_cursor());
        let image = cmd.decode(&[255, 0, 0, 0, 255, 0]).unwrap();
        assert_eq!(image.size(), (2, 1));
        assert_eq!(cmd.reply(&Ok(())), None, "q=1 unterdrückt OK");
        assert!(cmd.reply(&Err("ENOENT:x".into())).is_some());
        let plain = KittyCommand::parse("a=q,i=31");
        assert_eq!(plain.reply(&Ok(())).unwrap(), b"\x1b_Gi=31;OK\x1b\\");
    }

    #[test]
    fn sixel_red_square() {
        // 6x6 rotes Quadrat: Farbe 1 = rot, sechsmal "~" (alle 6 Bits)
        let image = decode_sixel("0;1;0", b"#1;2;100;0;0#1~~~~~~").unwrap();
        let (frame, _) = &image.frames[0];
        assert_eq!(frame.dimensions(), (6, 6));
        assert_eq!(frame.get_pixel(3, 3).0, [255, 0, 0, 255]);
        // Wiederholung und zweites Band
        let image = decode_sixel("", b"#2!4~-!4~").unwrap();
        assert_eq!(image.size(), (4, 12));
    }

    #[test]
    fn iterm_header() {
        let header = parse_iterm_header("name=YS5wbmc=;size=123;inline=1;width=20;height=50%");
        assert!(header.inline);
        assert_eq!(header.sizing.columns, Some(20.0));
        assert_eq!(header.sizing.height_percent, Some(50.0));
    }

    #[test]
    fn sizes_in_cells() {
        let mut store = ImageStore::new(16);
        store.cell = (10.0, 20.0);
        store.columns = 80;
        store.lines = 24;
        let image = image::RgbaImage::new(105, 41);
        let p = store.store(Decoded::single(image), Sizing::default(), Some(5));
        assert_eq!((p.columns, p.rows), (11, 3));
        // Zu breit: auf Terminalbreite verkleinert
        let wide = image::RgbaImage::new(2000, 100);
        let p = store.store(Decoded::single(wide), Sizing::default(), None);
        assert_eq!(p.columns, 80);
        assert!(store.has_kitty(5));
        assert_eq!(parse_link("dmst-i-12-3"), Some((12, 3)));
    }

    #[test]
    fn placeholder_moves_back() {
        let text = placeholder(Placement { id: 3, columns: 4, rows: 2 }, CursorAfter::Right, None);
        assert!(text.contains("dmst-i-3-0") && text.contains("dmst-i-3-1"));
        assert!(text.contains("\n\x1b[4D"));
    }
}
