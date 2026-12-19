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
