//! Configuration: ~/.config/damast/config.toml
//!
//! If the file is missing, it is created with commented default values.
//! Changes are applied automatically when the file is saved. When Damast itself
//! saves something (theme, favorites), comments and order are kept.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    Block,
    Beam,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub theme: String,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub padding: f32,
    pub scrollback: usize,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub shell: String,
    pub opacity: f32,
    pub blur: bool,
    pub favorites: Vec<String>,
    pub shell_integration: bool,
    pub prompt: String,
    pub highlight: bool,
    pub autosuggest: bool,
    pub notify_after: u64,
    pub restore_session: bool,
    /// "running", "always" or "never"
    pub confirm_close: String,
    pub dropdown_height: f32,
    pub dropdown_width: f32,
    pub dropdown_hide_on_blur: bool,
    pub image_memory_mb: usize,
    pub ai_provider: String,
    pub ai_model: String,
    pub ai_url: String,
    pub ai_blocked_groups: Vec<String>,
    pub ai_preview: String,
    pub ai_max_lines: usize,
    pub language: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "damast".to_string(),
            font_family: "JetBrains Mono".to_string(),
            font_size: 14.0,
            line_height: 1.36,
            padding: 8.0,
            scrollback: 10_000,
            cursor_style: CursorStyle::Block,
            cursor_blink: false,
            shell: String::new(),
            opacity: 1.0,
            blur: false,
            favorites: vec!["damast".to_string()],
            shell_integration: true,
            prompt: "none".to_string(),
            highlight: true,
            autosuggest: true,
            notify_after: 10,
            restore_session: true,
            confirm_close: "running".to_string(),
            dropdown_height: 0.45,
            dropdown_width: 1.0,
            dropdown_hide_on_blur: false,
            image_memory_mb: 256,
            ai_provider: "ollama".to_string(),
            ai_model: String::new(),
            ai_url: String::new(),
            ai_blocked_groups: Vec::new(),
            ai_preview: "first".to_string(),
            ai_max_lines: 200,
            language: "auto".to_string(),
        }
    }
}

impl Config {
    /// Bring values into sensible limits.
    fn sanitize(mut self) -> Self {
        self.font_size = self.font_size.clamp(6.0, 48.0);
        self.line_height = self.line_height.clamp(1.0, 2.5);
        self.padding = self.padding.clamp(0.0, 48.0);
        self.scrollback = self.scrollback.min(200_000);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.dropdown_height = self.dropdown_height.clamp(0.1, 1.0);
        self.dropdown_width = self.dropdown_width.clamp(0.2, 1.0);
        self.image_memory_mb = self.image_memory_mb.clamp(16, 8192);
        self.ai_max_lines = self.ai_max_lines.clamp(10, 5000);
        self.ai_provider = self.ai_provider.trim().to_lowercase();
        self.ai_preview = self.ai_preview.trim().to_lowercase();
        self.language = self.language.trim().to_lowercase();
        if self.font_family.trim().is_empty() {
            self.font_family = Config::default().font_family;
        }
        self
    }
}

const TEMPLATE_EN: &str = r##"# Damast – configuration
# Changes take effect as soon as you save.

# --- Language ---
# "auto" (system language), "en" (English) or "de" (German)
language = "auto"

# --- Appearance ---
# Color scheme. Pick one with preview: Ctrl+Shift+P
# Your own themes: ~/.config/damast/themes/<name>.toml
theme = "damast"

# Font: any installed monospace font, e.g. "Fira Code", "Hack", "Noto Sans Mono"
# "JetBrains Mono" is built in and always available.
font_family = "JetBrains Mono"
font_size = 14

# Line height as a factor of the font size (1.0 = tight, 1.36 = default)
line_height = 1.36

# Space between the window edge and the text in pixels
padding = 8

# Number of lines kept in the scrollback
scrollback = 10000

# Cursor: "block", "beam" or "underline"
cursor_style = "block"
cursor_blink = false

# Shell, empty = the user's login shell. Example: "/usr/bin/fish" or "bash -l"
shell = ""

# Background opacity: 1.0 = opaque, 0.0 = fully transparent (text stays opaque)
opacity = 1.0

# Blur behind the window. Takes effect after restarting Damast.
# Note: currently has no effect on KDE Plasma (Wayland). KWin only offers the new
# ext-background-effect-v1 protocol, which iced/winit do not support yet.
# See README, "Known limitations".
blur = false

# Favorites in the theme picker (set with the star)
favorites = ["damast"]

# --- Shell integration (bash, zsh, fish) ---
# Loads a small script when the shell starts. Your own .bashrc stays untouched.
# Needed for command blocks, highlighting, suggestions and prompt styles.
# Applies to new tabs and panes.
shell_integration = true

# Prompt style: "none" (keep your own prompt), "damast" (powerline), "minimal",
# "arrow", "classic", "twoline". Applies from the next prompt. (bash and zsh)
prompt = "none"

# Color the input while typing (command green/red, options, strings, paths)
highlight = true

# Gray suggestion from history; Right arrow or End accepts it,
# Alt+Right accepts only the next word
autosuggest = true

# Desktop notification when a command ran longer than this many seconds
# and Damast is not in the foreground (0 = off)
notify_after = 10

# --- Session ---
# Restore tabs, splits, folders, tab names and sync on start,
# SSH connections are opened again. The screen content is not saved.
restore_session = true

# --- Closing ---
# Ask before closing the window:
#   "running"  only when something still runs (ssh, vim, a command)
#   "always"   every time
#   "never"    never ask
confirm_close = "running"

# --- Drop-down ---
# Drop-down terminal: "damast --toggle" shows and hides it (KDE assigns the key,
# set it up from the command palette: "Set up drop-down in KDE").
# Size as a share of the screen: 0.45 = 45 % of the height, 1.0 = full width
dropdown_height = 0.45
dropdown_width = 1.0
# Hide as soon as another window is clicked
dropdown_hide_on_blur = false

# --- Images ---
# Images in the terminal (Kitty protocol, Sixel, iTerm2; e.g. chafa, timg, yazi, "damast show").
# At most this much memory in MB per pane, then the oldest images are dropped.
image_memory_mb = 256

# --- AI ---
# Ctrl+Shift+A: explain or summarize the selected text or the last command.
# Type "# description" and press Ctrl+Enter: turns it into a command (nothing is run).
# Click "✗ … · explain" next to a failed command: explain the error.
# Provider: "ollama" (local, free), "claude", "openai" or "off"
# API keys (Claude, OpenAI) are not stored here but in the system keyring (KWallet, macOS Keychain).
ai_provider = "ollama"
# Model, empty = provider default
ai_model = ""
# Custom address, empty = default (e.g. "http://192.168.1.20:11434" for Ollama on your network)
ai_url = ""
# Never send anything to the AI from SSH sessions in these groups, e.g. ["Production"]
ai_blocked_groups = []
# Preview of what is sent: "first" (once per provider), "always" or "never"
ai_preview = "first"
# Send at most this many lines of output
ai_max_lines = 200
"##;

const TEMPLATE_DE: &str = r##"# Damast – Konfiguration
# Änderungen werden beim Speichern sofort übernommen.

# --- Sprache ---
# "auto" (Systemsprache), "en" (Englisch) oder "de" (Deutsch)
language = "auto"

# --- Aussehen ---
# Farbschema. Auswahl mit Vorschau: Strg+Shift+P
# Eigene Themes: ~/.config/damast/themes/<name>.toml
theme = "damast"

# Schrift: jede installierte Monospace-Schrift, z. B. "Fira Code", "Hack", "Noto Sans Mono"
# "JetBrains Mono" ist eingebaut und immer vorhanden.
font_family = "JetBrains Mono"
font_size = 14

# Zeilenhöhe als Faktor der Schriftgröße (1.0 = eng, 1.36 = Standard)
line_height = 1.36

# Innenabstand zwischen Rand und Text in Pixeln
padding = 8

# Anzahl Zeilen im Verlauf
scrollback = 10000

# Cursor: "block", "beam" (Balken) oder "underline" (Unterstrich)
cursor_style = "block"
cursor_blink = false

# Shell, leer = Standard-Shell des Benutzers. Beispiel: "/usr/bin/fish" oder "bash -l"
shell = ""

# Deckkraft des Hintergrunds: 1.0 = deckend, 0.0 = ganz durchsichtig (Text bleibt deckend)
opacity = 1.0

# Unschärfe hinter dem Fenster. Wirkt erst nach einem Neustart von Damast.
# Hinweis: Auf aktuellem KDE Plasma (Wayland) derzeit ohne Wirkung. KWin bietet nur noch die
# neue Schnittstelle ext-background-effect-v1 an, die von iced/winit noch nicht unterstützt
# wird. Siehe README, "Known limitations".
blur = false

# Favoriten im Theme-Wähler (werden mit dem Stern gesetzt)
favorites = ["damast"]

# --- Shell-Integration (bash, zsh, fish) ---
# Lädt beim Start der Shell automatisch ein kleines Skript. Die eigene .bashrc
# bleibt unverändert. Grundlage für Befehlsblöcke, Highlighting, Vorschläge und
# Prompt-Stile. Wirkt für neue Tabs und Bereiche.
shell_integration = true

# Prompt-Stil: "none" (eigener Prompt bleibt), "damast" (Powerline), "minimal",
# "arrow", "classic", "twoline". Gilt ab dem nächsten Prompt. (bash und zsh)
prompt = "none"

# Eingabe beim Tippen einfärben (Befehl grün/rot, Optionen, Texte, Pfade)
highlight = true

# Grauer Vorschlag aus dem Verlauf; Pfeil rechts oder Ende übernimmt,
# Alt+Pfeil rechts nur das nächste Wort
autosuggest = true

# Benachrichtigung, wenn ein Befehl länger als so viele Sekunden lief und
# Damast nicht im Vordergrund ist (0 = aus)
notify_after = 10

# --- Sitzung ---
# Beim Start Tabs, Aufteilung, Ordner, Tab-Namen und Sync wiederherstellen,
# SSH-Verbindungen werden neu aufgebaut. Der Bildschirminhalt wird nicht gespeichert.
restore_session = true

# --- Schließen ---
# Vor dem Schließen des Fensters nachfragen:
#   "running"  nur wenn noch etwas läuft (ssh, vim, ein Befehl)
#   "always"   jedes Mal
#   "never"    nie nachfragen
confirm_close = "running"

# --- Drop-down ---
# Drop-down-Terminal: "damast --toggle" blendet es ein und aus (Taste vergibt KDE,
# einrichten über die Befehlspalette: "Drop-down in KDE einrichten").
# Größe als Anteil am Bildschirm: 0.45 = 45 % der Höhe, 1.0 = ganze Breite
dropdown_height = 0.45
dropdown_width = 1.0
# Ausblenden, sobald ein anderes Fenster angeklickt wird
dropdown_hide_on_blur = false

# --- Bilder ---
# Bilder im Terminal (Kitty-Protokoll, Sixel, iTerm2; z. B. chafa, timg, yazi, "damast show").
# Höchstens so viel Speicher in MB pro Tab/Bereich, danach fallen die ältesten Bilder heraus.
image_memory_mb = 256

# --- KI ---
# Strg+Shift+A: markierten Text oder den letzten Befehl erklären bzw. zusammenfassen.
# "# Beschreibung" tippen und Strg+Enter: daraus wird ein Befehl (ausgeführt wird nichts).
# Klick auf "✗ … · erklären" an einem fehlgeschlagenen Befehl: Fehler erklären.
# Anbieter: "ollama" (lokal, kostenlos), "claude", "openai" oder "off" (aus)
# API-Schlüssel (Claude, OpenAI) liegen nicht hier, sondern im Schlüsselbund (KWallet, macOS-Schlüsselbund).
ai_provider = "ollama"
# Modell, leer = Standard des Anbieters
ai_model = ""
# Eigene Adresse, leer = Standard (z. B. "http://192.168.1.20:11434" für Ollama im Netz)
ai_url = ""
# In diesen SSH-Gruppen wird nie etwas an die KI gesendet, z. B. ["Produktion"]
ai_blocked_groups = []
# Vorschau, was gesendet wird: "first" (einmal pro Anbieter), "always" oder "never"
ai_preview = "first"
# Höchstens so viele Zeilen Ausgabe mitschicken
ai_max_lines = 200
"##;

/// ~/.config/damast, on macOS too (instead of ~/Library/Application Support), like most terminals
pub fn dir() -> PathBuf {
    let config =
        if cfg!(target_os = "macos") { dirs::home_dir().map(|home| home.join(".config")) } else { dirs::config_dir() };
    config.unwrap_or_else(|| PathBuf::from(".")).join("damast")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn themes_dir() -> PathBuf {
    dir().join("themes")
}

/// Template in the active language
fn template() -> &'static str {
    tr!(TEMPLATE_EN, TEMPLATE_DE)
}

/// Creates the config folder, example theme and config file if needed.
pub fn ensure_exists() {
    let _ = std::fs::create_dir_all(themes_dir());
    let path = path();
    let template = template();
    if !path.exists() {
        let _ = std::fs::write(&path, template);
    } else if let Ok(text) = std::fs::read_to_string(&path) {
        // Config from an older version: append missing sections with their comments,
        // the user's own settings stay unchanged.
        // (key, section marker English, section marker German)
        let sections = [
            ("language", "# --- Language", "# --- Sprache"),
            ("shell_integration", "# --- Shell integration", "# --- Shell-Integration"),
            ("restore_session", "# --- Session", "# --- Sitzung"),
            ("confirm_close", "# --- Closing", "# --- Schließen"),
            ("dropdown_height", "# --- Drop-down", "# --- Drop-down"),
            ("image_memory_mb", "# --- Images", "# --- Bilder"),
            ("ai_provider", "# --- AI", "# --- KI"),
        ];
        let mut updated = text.trim_end().to_string();
        for (key, en, de) in sections.iter() {
            if text.lines().any(|l| {
                l.trim_start().starts_with(&format!("{key} ")) || l.trim_start().starts_with(&format!("{key}="))
            }) {
                continue;
            }
            let start = tr!(*en, *de);
            let Some(from) = template.find(start) else { continue };
            // The section ends at the next section marker (or the next "# ---" line)
            let rest = &template[from + start.len()..];
            let to = rest.find("\n# ---").map(|i| from + start.len() + i).unwrap_or(template.len());
            // Leave out keys the file already has (otherwise TOML reports a duplicate key)
            let has_key = |line: &str| {
                let line = line.trim_start();
                !line.starts_with('#')
                    && line.split_once('=').is_some_and(|(k, _)| {
                        let k = k.trim();
                        text.lines().any(|l| {
                            let l = l.trim_start();
                            !l.starts_with('#') && l.split_once('=').is_some_and(|(lk, _)| lk.trim() == k)
                        })
                    })
            };
            let section: Vec<&str> = template[from..to].trim_end().lines().filter(|l| !has_key(l)).collect();
            updated.push_str("\n\n");
            updated.push_str(&section.join("\n"));
        }
        updated.push('\n');
        if updated.trim_end() != text.trim_end() {
            let _ = std::fs::write(&path, updated);
        }
    }
    let example = themes_dir().join(tr!("example.toml.txt", "beispiel.toml.txt"));
    let other = themes_dir().join(tr!("beispiel.toml.txt", "example.toml.txt"));
    if !example.exists() && !other.exists() {
        let _ = std::fs::write(example, tr!(THEME_EXAMPLE_EN, THEME_EXAMPLE_DE));
    }
}

const THEME_EXAMPLE_EN: &str = r##"# Example of your own theme.
# Copy it to e.g. my-theme.toml (extension .toml), then it shows up in the theme picker.

name = "My Theme"
background = "#1e1e2e"
foreground = "#cdd6f4"
# optional:
cursor = "#f5e0dc"
selection = "#45475a"
accent = "#89b4fa"
sync = "#fab387"
# 16 colors: black, red, green, yellow, blue, magenta, cyan, white, then the bright variants
colors = [
  "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de",
  "#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8",
]
"##;

const THEME_EXAMPLE_DE: &str = r##"# Beispiel für ein eigenes Theme.
# Kopieren nach z. B. mein-theme.toml (Endung .toml), dann erscheint es im Theme-Wähler.

name = "Mein Theme"
background = "#1e1e2e"
foreground = "#cdd6f4"
# optional:
cursor = "#f5e0dc"
selection = "#45475a"
accent = "#89b4fa"
sync = "#fab387"
# 16 Farben: schwarz, rot, grün, gelb, blau, magenta, cyan, weiß, danach die hellen Varianten
colors = [
  "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de",
  "#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8",
]
"##;

/// Loads the config. On an error an understandable message is returned.
pub fn load() -> Result<Config, String> {
    let text =
        std::fs::read_to_string(path()).map_err(|e| trf!("Cannot read config: {e}", "Config nicht lesbar: {e}"))?;
    toml::from_str::<Config>(&text).map(Config::sanitize).map_err(|e| describe_error(&text, &e))
}

/// Short, understandable error message with line number.
fn describe_error(text: &str, error: &toml::de::Error) -> String {
    let line = error.span().map(|span| text[..span.start.min(text.len())].matches('\n').count() + 1);
    let message = error.message();
    // "unknown field `x`, expected one of ..." -> only the first part
    let message = message.split(", expected").next().unwrap_or(message).trim();
    let message = if crate::i18n::de() {
        message
            .replace("unknown field", "unbekannte Einstellung")
            .replace("invalid type", "falscher Typ")
            .replace("unknown variant", "unbekannter Wert")
    } else {
        message.replace("unknown field", "unknown setting")
    };
    match line {
        Some(line) => trf!(
            "config.toml line {line}: {message} – previous settings stay active",
            "config.toml Zeile {line}: {message} – bisherige Einstellungen bleiben aktiv"
        ),
        None => trf!(
            "config.toml: {message} – previous settings stay active",
            "config.toml: {message} – bisherige Einstellungen bleiben aktiv"
        ),
    }
}

/// Time of the last change to the config or theme files.
pub fn last_modified() -> Option<SystemTime> {
    let mut latest = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
    if let Ok(entries) = std::fs::read_dir(themes_dir()) {
        for entry in entries.flatten() {
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                latest = Some(latest.map_or(modified, |l| l.max(modified)));
            }
        }
    }
    latest
}

/// Saves single values without losing the file's comments.
fn edit(change: impl FnOnce(&mut toml_edit::DocumentMut)) -> Result<(), String> {
    let path = path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| template().to_string());
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| trf!("Error in config.toml: {e}", "Fehler in config.toml: {e}"))?;
    change(&mut doc);
    std::fs::write(&path, doc.to_string()).map_err(|e| trf!("Cannot save config: {e}", "Config nicht speicherbar: {e}"))
}

pub fn save_theme(theme: &str) -> Result<(), String> {
    edit(|doc| doc["theme"] = toml_edit::value(theme))
}

pub fn save_language(language: &str) -> Result<(), String> {
    edit(|doc| doc["language"] = toml_edit::value(language))
}

pub fn save_prompt(style: &str) -> Result<(), String> {
    edit(|doc| doc["prompt"] = toml_edit::value(style))
}

pub fn save_favorites(favorites: &[String]) -> Result<(), String> {
    edit(|doc| {
        let mut array = toml_edit::Array::new();
        for favorite in favorites {
            array.push(favorite.as_str());
        }
        doc["favorites"] = toml_edit::value(array);
    })
}
