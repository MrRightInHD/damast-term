//! UI language: English or German.
//!
//! `language = "auto"` (default) follows the system language (LC_ALL, LC_MESSAGES, LANG):
//! German if it starts with "de", English otherwise. `"en"` / `"de"` force a language.
//! The language can change at runtime (config reload, palette), so texts are picked on use.

use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

/// True if the UI is German.
pub fn de() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

/// Applies the `language` setting ("auto", "en", "de").
pub fn set(setting: &str) {
    let german = match setting.trim().to_lowercase().as_str() {
        "de" | "deutsch" | "german" => true,
        "en" | "english" | "englisch" => false,
        _ => system_is_german(),
    };
    GERMAN.store(german, Ordering::Relaxed);
}

fn system_is_german() -> bool {
    // macOS: the language chosen in System Settings (apps from Finder get no LANG)
    if cfg!(target_os = "macos")
        && let Some(language) = mac_default(&["read", "-g", "AppleLanguages"])
    {
        let first = language.split([',', '\n']).map(|l| l.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'));
        if let Some(first) = first.into_iter().find(|l| !l.is_empty()) {
            return first.to_lowercase().starts_with("de");
        }
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var)
            && !value.is_empty()
        {
            return value.to_lowercase().starts_with("de");
        }
    }
    false
}

/// Picks the English or German text: `tr!("Close", "Schließen")`
#[macro_export]
macro_rules! tr {
    ($en:expr, $de:expr $(,)?) => {
        if $crate::i18n::de() { $de } else { $en }
    };
}

/// Like `format!`, in the active language: `trf!("{n} tabs", "{n} Tabs")`
#[macro_export]
macro_rules! trf {
    ($en:literal, $de:literal $(,)?) => {
        if $crate::i18n::de() { format!($de) } else { format!($en) }
    };
    ($en:literal, $de:literal, $($arg:tt)*) => {
        if $crate::i18n::de() { format!($de, $($arg)*) } else { format!($en, $($arg)*) }
    };
}

/// Output of `defaults …` on macOS (None elsewhere or on errors)
fn mac_default(args: &[&str]) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let output = std::process::Command::new("defaults").args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// macOS starts apps from Finder without LANG, then shells fall back to plain ASCII and
/// umlauts break. Set it from the region setting, like Terminal.app does. Call at the very
/// start, before other threads exist.
pub fn ensure_lang() {
    if !cfg!(target_os = "macos") || std::env::var("LANG").is_ok_and(|l| !l.is_empty()) {
        return;
    }
    let locale = mac_default(&["read", "-g", "AppleLocale"])
        .map(|l| l.split('@').next().unwrap_or_default().to_string())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "en_US".to_string());
    // SAFETY: called first thing in main, no other threads yet
    unsafe { std::env::set_var("LANG", format!("{locale}.UTF-8")) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_settings() {
        set("de");
        assert!(de());
        assert_eq!(tr!("Close", "Schließen"), "Schließen");
        let n = 3;
        assert_eq!(trf!("{n} tabs", "{n} Tabs"), "3 Tabs");
        set("en");
        assert!(!de());
        assert_eq!(trf!("{} tabs", "{} Tabs", n), "3 tabs");
    }
}
