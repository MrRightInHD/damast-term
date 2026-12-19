//! Konfiguration: ~/.config/damast/config.toml
//!
//! Fehlt die Datei, wird sie mit kommentierten Standardwerten angelegt.
//! Änderungen werden beim Speichern automatisch übernommen. Wenn Damast selbst
//! etwas speichert (Theme, Favoriten), bleiben Kommentare und Reihenfolge erhalten.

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
        }
    }
}

impl Config {
    /// Werte in sinnvolle Grenzen bringen.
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
        if self.font_family.trim().is_empty() {
            self.font_family = Config::default().font_family;
        }
        self
    }
}

const TEMPLATE: &str = r##"# Damast – Konfiguration
# Änderungen werden beim Speichern sofort übernommen.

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
# API-Schlüssel (Claude, OpenAI) liegen nicht hier, sondern in KWallet (Damast fragt danach).
ai_provider = "ollama"
# Modell, leer = Standard des Anbieters
ai_model = ""
# Eigene Adresse, leer = Standard (z. B. "http://192.168.1.20:11434" für Ollama im Netz)
ai_url = ""
# In diesen SSH-Gruppen wird nie etwas an die KI gesendet, z. B. ["Kunden"]
ai_blocked_groups = []
# Vorschau, was gesendet wird: "first" (einmal pro Anbieter), "always" oder "never"
ai_preview = "first"
# Höchstens so viele Zeilen Ausgabe mitschicken
ai_max_lines = 200
"##;

pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("damast")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn themes_dir() -> PathBuf {
    dir().join("themes")
}

/// Legt Config-Ordner, Beispiel-Theme und Config-Datei an, falls nötig.
pub fn ensure_exists() {
    let _ = std::fs::create_dir_all(themes_dir());
    let path = path();
    if !path.exists() {
        let _ = std::fs::write(&path, TEMPLATE);
    } else if let Ok(text) = std::fs::read_to_string(&path) {
        // Config aus einer älteren Version: fehlende Abschnitte mit Kommentaren anhängen,
        // die eigenen Einstellungen bleiben unverändert
        let sections = [
            ("shell_integration", "# --- Shell-Integration", "# --- Sitzung"),
            ("restore_session", "# --- Sitzung", "# --- Drop-down"),
            ("dropdown_height", "# --- Drop-down", "# --- Bilder"),
            ("image_memory_mb", "# --- Bilder", "# --- KI"),
            ("ai_provider", "# --- KI", ""),
        ];
        let mut updated = text.trim_end().to_string();
        for (key, start, end) in sections {
            if text.contains(key) {
                continue;
            }
            let Some(from) = TEMPLATE.find(start) else { continue };
            let to = if end.is_empty() { TEMPLATE.len() } else { TEMPLATE.find(end).unwrap_or(TEMPLATE.len()) };
            updated.push_str("\n\n");
            updated.push_str(TEMPLATE[from..to].trim_end());
        }
        updated.push('\n');
        if updated.trim_end() != text.trim_end() {
            let _ = std::fs::write(&path, updated);
        }
    }
    let example = themes_dir().join("beispiel.toml.txt");
    if !example.exists() {
        let _ = std::fs::write(example, THEME_EXAMPLE);
    }
}

const THEME_EXAMPLE: &str = r##"# Beispiel für ein eigenes Theme.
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

/// Lädt die Config. Bei einem Fehler kommt eine verständliche Meldung zurück.
pub fn load() -> Result<Config, String> {
    let text = std::fs::read_to_string(path()).map_err(|e| format!("Config nicht lesbar: {e}"))?;
    toml::from_str::<Config>(&text).map(Config::sanitize).map_err(|e| describe_error(&text, &e))
}

/// Kurze, verständliche Fehlermeldung mit Zeilennummer.
fn describe_error(text: &str, error: &toml::de::Error) -> String {
    let line = error.span().map(|span| text[..span.start.min(text.len())].matches('\n').count() + 1);
    let message = error.message();
    // "unknown field `x`, expected one of ..." -> nur der erste Teil
    let message = message.split(", expected").next().unwrap_or(message).trim();
    let message = message
        .replace("unknown field", "unbekannte Einstellung")
        .replace("invalid type", "falscher Typ")
        .replace("unknown variant", "unbekannter Wert");
    match line {
        Some(line) => format!("config.toml Zeile {line}: {message} – bisherige Einstellungen bleiben aktiv"),
        None => format!("config.toml: {message} – bisherige Einstellungen bleiben aktiv"),
    }
}

/// Zeitpunkt der letzten Änderung an Config oder Theme-Dateien.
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

/// Speichert einzelne Werte, ohne Kommentare der Datei zu verlieren.
fn edit(change: impl FnOnce(&mut toml_edit::DocumentMut)) -> Result<(), String> {
    let path = path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| TEMPLATE.to_string());
    let mut doc = text.parse::<toml_edit::DocumentMut>().map_err(|e| format!("Fehler in config.toml: {e}"))?;
    change(&mut doc);
    std::fs::write(&path, doc.to_string()).map_err(|e| format!("Config nicht speicherbar: {e}"))
}

pub fn save_theme(theme: &str) -> Result<(), String> {
    edit(|doc| doc["theme"] = toml_edit::value(theme))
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
