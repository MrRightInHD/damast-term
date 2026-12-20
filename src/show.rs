//! `damast show picture.png …`: shows images in the terminal (via the iTerm2 format that
//! Damast understands). Runs without a window and exits right away.

use std::io::Write;

/// Returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    if files.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!(
            "{}",
            tr!(
                "Usage: damast show IMAGE [IMAGE …] [--width=N|Npx|N%] [--height=…]\n\n  \
                 Shows PNG, JPEG, GIF (animated), WebP and BMP in the terminal.\n  \
                 Without a size: original size, at most as wide as the terminal.",
                "Verwendung: damast show BILD [BILD …] [--width=N|Npx|N%] [--height=…]\n\n  \
                 Zeigt PNG, JPEG, GIF (animiert), WebP und BMP im Terminal an.\n  \
                 Ohne Größe: Originalgröße, höchstens so breit wie das Terminal."
            )
        );
        return if files.is_empty() { 2 } else { 0 };
    }
    let option = |name: &str| args.iter().find_map(|a| a.strip_prefix(&format!("--{name}="))).map(str::to_string);
    let mut size = String::new();
    if let Some(width) = option("width") {
        size.push_str(&format!(";width={width}"));
    }
    if let Some(height) = option("height") {
        size.push_str(&format!(";height={height}"));
    }

    let mut code = 0;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for file in files {
        let data = match std::fs::read(file) {
            Ok(data) => data,
            Err(err) => {
                eprintln!("damast show: {file}: {err}");
                code = 1;
                continue;
            }
        };
        if image::guess_format(&data).is_err() {
            eprintln!("damast show: {file}: {}", tr!("unsupported image format", "kein unterstütztes Bildformat"));
            code = 1;
            continue;
        }
        let name = encode_base64(file.as_bytes());
        let _ = write!(out, "\x1b]1337;File=name={name};size={};inline=1{size}:", data.len());
        let _ = out.write_all(encode_base64(&data).as_bytes());
        let _ = out.write_all(b"\x07\n");
    }
    let _ = out.flush();
    code
}

#[cfg(test)]
pub fn tests_encode(data: &[u8]) -> String {
    encode_base64(data)
}

fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        for text in ["", "a", "ab", "abc", "Bild äöü.png"] {
            let encoded = encode_base64(text.as_bytes());
            assert_eq!(crate::shell::decode_base64_bytes(encoded.as_bytes()).unwrap(), text.as_bytes());
        }
        assert_eq!(encode_base64(b"ls -la"), "bHMgLWxh");
    }
}
