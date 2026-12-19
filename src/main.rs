//! Damast – ein Terminal, das das Beste aus vielen Terminals vereint.

mod ai;
mod aiview;
mod blocks;
mod config;
mod dropdown;
mod graphics;
mod highlight;
mod history;
mod hooks;
mod input;
mod install;
mod palette;
mod picker;
mod search;
mod session;
mod shell;
mod shortcuts;
mod show;
mod ssh;
mod sshpanel;
mod tabbar;
mod terminal;
mod theme;
mod widget;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::vte::ansi::CursorShape;
use futures::channel::mpsc::{self, UnboundedSender};
use futures::{SinkExt, StreamExt};
use iced::widget::operation::AbsoluteOffset;
use iced::widget::pane_grid::{self, Axis, PaneGrid};
use iced::widget::{column, container, stack, text};
use iced::{Background, Color, Element, Font, Length, Size, Subscription, Task, event, keyboard, mouse, window};

use config::Config;
use history::History;
use picker::Picker;
use shortcuts::Action;
use terminal::{Notice, PtyEvent, Terminal};
use theme::{Theme, to_iced};
use widget::{Highlight, TerminalView};

/// Diagnose-Ausgaben auf stderr, wenn DAMAST_DEBUG gesetzt ist.
pub fn debug_enabled() -> bool {
    static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("DAMAST_DEBUG").is_some())
}

#[macro_export]
macro_rules! debug_log {
    ($($arg:tt)*) => {
        if $crate::debug_enabled() {
            eprintln!("damast: {}", format!($($arg)*));
        }
    };
}

const MIN_FONT_SIZE: f32 = 6.0;
const MAX_FONT_SIZE: f32 = 48.0;
/// Breite der Trennlinie zwischen Bereichen
const SPLIT_WIDTH: f32 = widget::SPLIT_GAP;

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // Bilder anzeigen: läuft ohne Fenster
    if args.first().is_some_and(|a| a == "show") {
        std::process::exit(show::run(&args[1..]));
    }
    // Für den Benutzer einrichten bzw. entfernen (Programm, Icon, Startmenü)
    if args.first().is_some_and(|a| a == "install") {
        std::process::exit(install::install());
    }
    if args.first().is_some_and(|a| a == "uninstall") {
        std::process::exit(install::uninstall());
    }
    if has("--version") || has("-V") {
        println!("Damast {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--help") || has("-h") {
        println!(
            "Damast {}\n\n  damast               normales Fenster\n  damast --dropdown    Drop-down-Instanz starten\n  \
             damast --toggle      Drop-down ein-/ausblenden (startet es bei Bedarf)\n  damast --dropdown --hidden\n                       \
             Drop-down unsichtbar starten (Autostart)\n  damast show BILD     Bild im Terminal anzeigen\n  \
             damast install       Programm, Icon und Startmenü-Eintrag einrichten\n  \
             damast uninstall     wieder entfernen",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    // Drop-down steuern: läuft es schon, bekommt es den Befehl, sonst wird es gestartet
    if has("--toggle") {
        if !dropdown::send("toggle")
            && let Err(err) = dropdown::spawn_instance(false)
        {
            eprintln!("damast: Drop-down konnte nicht gestartet werden: {err}");
        }
        return Ok(());
    }
    let mode = if has("--dropdown") { dropdown::Mode::Dropdown } else { dropdown::Mode::Normal };
    let hidden = mode == dropdown::Mode::Dropdown && has("--hidden");
    if mode == dropdown::Mode::Dropdown && dropdown::send(if hidden { "noop" } else { "show" }) {
        // Läuft bereits
        return Ok(());
    }

    // TERM und COLORTERM für die Shell setzen (vor dem Start weiterer Threads)
    alacritty_terminal::tty::setup_env();

    config::ensure_exists();
    hooks::ensure_exists();
    shell::install_scripts();
    let (config, error) = match config::load() {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err)),
    };
    // Unter Wayland erfährt das Fenster nicht, wie groß der Bildschirm ist: KDE fragen
    let screen = if mode == dropdown::Mode::Dropdown { dropdown::primary_screen() } else { None };
    debug_log!("Hauptbildschirm laut KDE: {screen:?}");

    iced::daemon(
        move || {
            let mut app = App::new(config.clone(), error.clone(), mode);
            app.screen = screen;
            let task = if hidden { Task::none() } else { app.open_window() };
            (app, task)
        },
        App::update,
        App::view,
    )
    .title(App::title)
    .subscription(App::subscription)
    .theme(|_: &App, _| Some(iced::Theme::Dark))
    .style(|_: &App, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: Color::WHITE })
    .font(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice())
    .font(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf").as_slice())
    .font(include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf").as_slice())
    .font(include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf").as_slice())
    .default_font(widget::FONT)
    .run()
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Der Ereigniskanal steht bereit, jetzt kann die erste Shell starten.
    PtyReady(UnboundedSender<PtyEvent>),
    /// Meldung aus einer Shell (ID der Sitzung, Meldung)
    Pty(u64, Arc<Notice>),
    WindowFocus(bool),
    /// Tastatureingabe für eine Sitzung (geht bei Sync an alle Bereiche im Tab)
    Input(u64, Vec<u8>),
    Paste(u64, String),
    Action(Action),
    FocusTerminal(u64),
    PaneResized(pane_grid::ResizeEvent),
    NewTab,
    CloseTab(usize),
    TabPressed(usize),
    TabHovered(Option<usize>),
    MouseReleased,
    StartRename(usize),
    RenameChanged(String),
    RenameSubmit,
    Escape,
    CheckConfig,
    BlinkTick,
    PickerMove(i32),
    PickerFilter(String),
    PickerSelect(usize),
    PickerHover(usize, bool),
    PickerConfirm,
    PickerCancel,
    ToggleFavorite(String),
    Noop,
    // Befehlspalette
    PaletteFilter(String),
    PaletteMove(i32),
    PaletteHover(usize, bool),
    /// Ausführen: angeklickter Eintrag oder (None) der ausgewählte
    PaletteRun(Option<usize>),
    PaletteClose,
    // Suche
    SearchInput(String),
    SearchToggle(search::Toggle),
    SearchStep {
        up: bool,
    },
    SearchClose,
    // Fenster und Drop-down
    WindowOpened(window::Id),
    WindowClosed(window::Id),
    MonitorSize(Option<Size>),
    /// Befehl über den Steuerkanal (damast --toggle)
    Remote(String),
    DismissBanner,
    /// Takt für animierte Bilder (neu zeichnen)
    AnimationTick,
    /// Enter in einer Sitzung, wenn "before"-Hooks aktiv sind (Sitzung, Zeile)
    EnterPressed(u64, String),
    /// Antwort auf die Rückfrage eines Hooks
    ConfirmAnswer(bool),
    // SSH-Fenster
    SshFilter(String),
    SshMove(i32),
    SshSelect(usize),
    SshHover(usize, bool),
    SshConnect {
        split: bool,
    },
    SshToggleFavorite(String),
    SshNew,
    SshEdit,
    SshClose,
    SshForm(sshpanel::Field, String),
    SshKey(String),
    SshColor(Option<String>),
    SshSave,
    SshDelete,
    SshCancelForm,
    /// Tab / Shift+Tab im Formular
    SshFocus {
        back: bool,
    },
    // KI
    /// Klick auf "erklären" an einem fehlgeschlagenen Befehl (Sitzung, Prompt)
    AiExplain(u64, u64),
    AiSend,
    AiResult(u64, Result<String, ai::Failure>),
    AiKeyInput(String),
    AiKeySave,
    AiKeySaved(u64, Result<(), String>),
    AiAccept,
    AiCopy,
    AiClose,
    AiSetKey,
    AiDeleteKey,
    AiKeyDeleted(Result<(), String>),
}

struct Tab {
    panes: pane_grid::State<u64>,
    focus: pane_grid::Pane,
    /// Vom Benutzer vergebener Name
    name: Option<String>,
    sync: bool,
    /// Hinweis, was im Hintergrund passiert ist
    badge: Option<tabbar::Badge>,
}

impl Tab {
    fn terminal_ids(&self) -> Vec<u64> {
        self.panes.iter().map(|(_, id)| *id).collect()
    }

    fn focused_terminal(&self) -> Option<u64> {
        self.panes.get(self.focus).copied()
    }

    fn pane_of(&self, id: u64) -> Option<pane_grid::Pane> {
        self.panes.iter().find(|(_, t)| **t == id).map(|(p, _)| *p)
    }
}

struct App {
    sender: Option<UnboundedSender<PtyEvent>>,
    terminals: HashMap<u64, Terminal>,
    /// Titel, die Programme per Escape-Sequenz setzen
    titles: HashMap<u64, String>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,

    config: Config,
    config_modified: Option<SystemTime>,
    config_error: Option<String>,
    /// Eingebaute und eigene Themes
    themes: Vec<Theme>,
    /// Aktuell angezeigtes Theme (im Theme-Wähler auch die Vorschau)
    theme: Theme,
    font: Font,
    font_size: f32,
    blink_on: bool,
    history: History,
    window_focused: bool,

    hovered_tab: Option<usize>,
    dragging_tab: Option<usize>,
    renaming: Option<(usize, String)>,
    picker: Option<Picker>,
    palette: Option<palette::Palette>,
    search: Option<search::Search>,
    /// Zuletzt geschlossene Suche (Text und Schalter bleiben fürs nächste Mal)
    last_search: Option<search::Search>,
    ssh_panel: Option<sshpanel::Panel>,
    ssh_meta: ssh::Meta,
    /// Sitzungen, in denen gerade ssh läuft: Sitzung -> Host
    ssh_active: HashMap<u64, String>,
    /// Bereiche, die das SSH-Fenster geöffnet hat (nur die Verbindung, keine Shell)
    managed_ssh: HashSet<u64>,
    /// Befehl, der getippt wird, sobald die Shell bereit ist (wiederhergestelltes ssh)
    pending_input: HashMap<u64, String>,
    /// Zuletzt gespeicherte Sitzung (nur bei Änderungen neu schreiben)
    session_text: String,
    /// Letzte Desktop-Meldung je Sitzung (gegen Meldungsfluten)
    last_notified: HashMap<u64, std::time::Instant>,
    error: Option<String>,

    mode: dropdown::Mode,
    /// Offenes Fenster (im Drop-down-Modus auch keins)
    window: Option<window::Id>,
    opened_at: std::time::Instant,
    /// Größe des Bildschirms, auf dem das Fenster liegt
    monitor: Option<Size>,
    /// Hinweis unter der Tab-Leiste (z. B. nach der KDE-Einrichtung)
    banner: Option<String>,
    /// Hauptbildschirm laut KDE (für das Drop-down)
    screen: Option<dropdown::Screen>,
    /// Sekundentakt (zählt mit)
    ticks: u64,

    hooks: hooks::Hooks,
    hooks_error: Option<String>,
    /// SSH-Hooks schon ausgelöst für: Sitzung -> Host
    ssh_hooked: HashMap<u64, String>,
    /// Letzter bekannter Ordner je Sitzung (für "cd"-Hooks)
    last_dirs: HashMap<u64, PathBuf>,
    /// Tabfarbe aus einem Hook: Sitzung -> (Farbname, Auslöser)
    hook_colors: HashMap<u64, (String, hooks::Trigger)>,
    /// Zuletzt Ausgabe gesehen (für das Tippen nach dem SSH-Login)
    last_output: HashMap<u64, std::time::Instant>,
    /// Text, den ein SSH-Hook tippen soll, sobald der Login durch ist
    hook_typing: HashMap<u64, (String, std::time::Instant)>,
    /// Offene Rückfrage eines "before"-Hooks
    confirm: Option<PendingConfirm>,
    /// KI-Leiste
    ai: Option<aiview::Bar>,
    /// Zähler für KI-Anfragen
    ai_requests: u64,
    /// Anbieter, deren Vorschau schon bestätigt wurde
    ai_previewed: Vec<String>,
}

struct PendingConfirm {
    terminal: u64,
    text: String,
    hooks: Vec<usize>,
    context: hooks::Context,
}

/// Schriftnamen müssen für die ganze Laufzeit gültig sein.
fn font_for(family: &str) -> Font {
    if family == "JetBrains Mono" {
        return widget::FONT;
    }
    Font::with_name(Box::leak(family.to_string().into_boxed_str()))
}

impl App {
    fn new(config: Config, error: Option<String>, mode: dropdown::Mode) -> Self {
        let mut app = Self {
            sender: None,
            terminals: HashMap::new(),
            titles: HashMap::new(),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            font: font_for(&config.font_family),
            font_size: config.font_size,
            config,
            config_modified: config::last_modified(),
            config_error: error,
            themes: Vec::new(),
            theme: Theme::default(),
            blink_on: true,
            history: History::load(&shell::state_dir()),
            window_focused: true,
            hovered_tab: None,
            dragging_tab: None,
            renaming: None,
            picker: None,
            palette: None,
            search: None,
            last_search: None,
            ssh_panel: None,
            ssh_meta: ssh::load_meta(&shell::state_dir()),
            ssh_active: HashMap::new(),
            last_notified: HashMap::new(),
            managed_ssh: HashSet::new(),
            session_text: String::new(),
            pending_input: HashMap::new(),
            error: None,
            mode,
            window: None,
            opened_at: std::time::Instant::now(),
            monitor: None,
            banner: None,
            screen: None,
            ticks: 0,
            hooks: hooks::Hooks::empty(),
            hooks_error: None,
            ssh_hooked: HashMap::new(),
            last_dirs: HashMap::new(),
            hook_colors: HashMap::new(),
            last_output: HashMap::new(),
            hook_typing: HashMap::new(),
            confirm: None,
            ai: None,
            ai_requests: 0,
            ai_previewed: aiview::load_previewed(&shell::state_dir()),
        };
        if let Some(Err(err)) = app.hooks.reload_if_changed() {
            app.hooks_error = Some(err);
        }
        app.reload_themes();
        let id = app.config.theme.clone();
        app.show_theme(&id);
        shell::write_prompt_style(&app.config.prompt);
        app
    }

    // --- Config und Themes -------------------------------------------------

    fn terminal_options(&self) -> terminal::Options {
        terminal::Options {
            scrollback: self.config.scrollback,
            cursor_shape: match self.config.cursor_style {
                config::CursorStyle::Block => CursorShape::Block,
                config::CursorStyle::Beam => CursorShape::Beam,
                config::CursorStyle::Underline => CursorShape::Underline,
            },
            cursor_blink: self.config.cursor_blink,
            shell: self.config.shell.clone(),
            integration: self.config.shell_integration,
            image_memory_mb: self.config.image_memory_mb,
        }
    }

    /// Eingebaute Themes plus Dateien aus ~/.config/damast/themes
    /// (gleicher Name ersetzt ein eingebautes Theme).
    fn reload_themes(&mut self) -> Vec<String> {
        let mut themes = theme::builtin();
        let mut errors = Vec::new();
        if let Ok(entries) = std::fs::read_dir(config::themes_dir()) {
            let mut paths: Vec<PathBuf> =
                entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
            paths.sort();
            for path in paths {
                match theme::load_file(&path) {
                    Ok(theme) => match themes.iter_mut().find(|t| t.id == theme.id) {
                        Some(existing) => *existing = theme,
                        None => themes.push(theme),
                    },
                    Err(err) => errors.push(format!("Theme {}: {err}", path.display())),
                }
            }
        }
        self.themes = themes;
        errors
    }

    /// Zeigt ein Theme an (ohne zu speichern).
    fn show_theme(&mut self, id: &str) {
        let mut theme = self.themes.iter().find(|t| t.id == id).cloned().unwrap_or_default();
        theme.opacity = self.config.opacity;
        self.theme = theme;
    }

    fn check_config(&mut self) {
        let modified = config::last_modified();
        if modified == self.config_modified || self.picker.is_some() {
            return;
        }
        self.config_modified = modified;
        let theme_errors = self.reload_themes();
        match config::load() {
            Ok(new) => {
                if new.font_family != self.config.font_family {
                    self.font = font_for(&new.font_family);
                }
                if new.font_size != self.config.font_size {
                    self.font_size = new.font_size;
                }
                self.config = new;
                shell::write_prompt_style(&self.config.prompt);
                let options = self.terminal_options();
                for terminal in self.terminals.values() {
                    terminal.apply_options(&options);
                }
                self.config_error = (!theme_errors.is_empty()).then(|| theme_errors.join(" · "));
            }
            Err(err) => self.config_error = Some(err),
        }
        let id = self.config.theme.clone();
        self.show_theme(&id);
    }

    fn picker_entries(&self) -> Vec<&Theme> {
        let filter = self.picker.as_ref().map(|p| p.filter.as_str()).unwrap_or("");
        picker::entries(&self.themes, &self.config.favorites, filter)
    }

    fn picker_preview(&mut self) -> Task<Message> {
        let Some(selected) = self.picker.as_ref().map(|p| p.selected) else { return Task::none() };
        let id = self.picker_entries().get(selected).map(|t| t.id.clone());
        if let Some(id) = id {
            self.show_theme(&id);
        }
        iced::widget::operation::scroll_to(
            picker::LIST,
            AbsoluteOffset { x: None, y: Some(picker::scroll_offset(selected)) },
        )
    }

    fn open_picker(&mut self) -> Task<Message> {
        let original = self.theme.id.clone();
        self.renaming = None;
        self.picker = Some(Picker { filter: String::new(), selected: 0, original: original.clone(), hovered: None });
        let selected = self.picker_entries().iter().position(|t| t.id == original).unwrap_or(0);
        if let Some(picker) = &mut self.picker {
            picker.selected = selected;
        }
        iced::widget::operation::focus(picker::FILTER_INPUT).chain(self.picker_preview())
    }

    // --- Fenster -------------------------------------------------------------

    fn is_dropdown(&self) -> bool {
        self.mode == dropdown::Mode::Dropdown
    }

    /// Größe des Drop-downs aus der Config (Anteil am Bildschirm).
    fn dropdown_size(&self) -> Size {
        let monitor =
            self.screen.map(|s| Size::new(s.width, s.height)).or(self.monitor).unwrap_or(Size::new(1920.0, 1080.0));
        Size::new(
            (monitor.width * self.config.dropdown_width).round(),
            (monitor.height * self.config.dropdown_height).round(),
        )
    }

    fn open_window(&mut self) -> Task<Message> {
        let dropdown = self.is_dropdown();
        let settings = window::Settings {
            size: if dropdown { self.dropdown_size() } else { Size::new(1000.0, 650.0) },
            min_size: Some(Size::new(360.0, 200.0)),
            transparent: true,
            blur: self.config.blur,
            decorations: !dropdown,
            icon: window::icon::from_file_data(install::WINDOW_ICON, None).ok(),
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: if dropdown { dropdown::APP_ID } else { "damast" }.to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        debug_log!("Fenster öffnen: {:?}, Drop-down: {dropdown}", settings.size);
        let (id, open) = window::open(settings);
        self.window = Some(id);
        self.opened_at = std::time::Instant::now();
        open.map(Message::WindowOpened)
    }

    /// Drop-down ein- oder ausblenden. Offen, aber im Hintergrund: nach vorn holen.
    fn toggle_window(&mut self, show_only: bool) -> Task<Message> {
        match self.window {
            None => self.open_window(),
            // Immer ausblenden: unter Wayland darf sich ein Fenster nicht selbst nach vorn holen,
            // ein Drop-down ohne Fokus würde sonst "kleben"
            Some(id) if !show_only => window::close(id),
            Some(id) => window::gain_focus(id),
        }
    }

    fn session_file(&self) -> &'static str {
        if self.is_dropdown() { "session-dropdown.json" } else { "session.json" }
    }

    // --- Befehlspalette -----------------------------------------------------

    fn palette_entries(&self) -> Vec<palette::Entry> {
        use palette::{Command, Entry};
        let action = |label: &str, keywords: &'static str, action: Action| {
            Entry::new(label, shortcuts::label(action), keywords, Command::Action(action))
        };
        let mut entries = vec![
            action("Neuer Tab", "new tab open", Action::NewTab),
            action("Teilen nebeneinander", "split vertical right side", Action::SplitSideBySide),
            action("Teilen untereinander", "split horizontal down stacked", Action::SplitStacked),
            action("Bereich schließen", "close pane tab exit", Action::ClosePane),
            action("Sync ein/aus (alle Bereiche gleichzeitig tippen)", "sync broadcast input", Action::ToggleSync),
            action("Suchen …", "search find grep", Action::Search),
            action("Theme wählen …", "theme colors farben color scheme", Action::ThemePicker),
            action("SSH-Verbindungen …", "ssh server host remote connect", Action::SshManager),
            Entry::new("Tab umbenennen", "Doppelklick", "rename tab name", Command::RenameTab),
            action("Kopieren (Markierung oder Ausgabe des Befehls)", "copy clipboard", Action::Copy),
            action("Befehl kopieren", "copy command", Action::CopyCommand),
            action("Einfügen", "paste clipboard", Action::Paste),
            action("Vorheriger Befehl", "previous command block jump", Action::PrevBlock),
            action("Nächster Befehl", "next command block jump", Action::NextBlock),
            action("Nächster Tab", "next tab", Action::NextTab),
            action("Vorheriger Tab", "previous tab", Action::PrevTab),
            action("Schrift größer", "zoom in font bigger", Action::ZoomIn),
            action("Schrift kleiner", "zoom out font smaller", Action::ZoomOut),
            action("Schrift Standardgröße", "zoom reset font default", Action::ZoomReset),
            Entry::new("Einstellungen öffnen (config.toml)", "", "config settings preferences", Command::OpenConfig),
            Entry::new("Hooks bearbeiten (hooks.toml)", "", "hooks automation trigger push", Command::EditHooks),
            action("KI: erklären / zusammenfassen", "ai ki explain summarize llm copilot", Action::Ai),
            Entry::new("KI: Befehl aus „# Beschreibung“", "Strg+Enter", "ai ki command generate", Command::Action(Action::AiCommand)),
            Entry::new("KI: API-Schlüssel hinterlegen", "", "ai ki key token api schlüssel kwallet", Command::AiSetKey),
            Entry::new("KI: API-Schlüssel löschen", "", "ai ki key token delete remove", Command::AiDeleteKey),
        ];
        for (style, description) in [
            ("damast", "Powerline"),
            ("minimal", "nur Ordner"),
            ("arrow", "Pfeil"),
            ("classic", "user@host:pfad$"),
            ("twoline", "zweizeilig"),
            ("none", "eigener Prompt der Shell"),
        ] {
            let current = if self.config.prompt == style { "aktiv" } else { description };
            entries.push(Entry::new(format!("Prompt-Stil: {style}"), current, "prompt style", Command::Prompt(style)));
        }
        for (index, tab) in self.tabs.iter().enumerate() {
            let hint = if index < 9 { format!("Alt+{}", index + 1) } else { String::new() };
            entries.push(Entry::new(
                format!("Tab: {}", self.tab_label(tab)),
                hint,
                "tab switch go",
                Command::Tab(index),
            ));
        }
        if self.is_dropdown() {
            entries.push(Entry::new("Drop-down beenden", "", "dropdown quit exit quake", Command::DropdownQuit));
        } else {
            entries.push(Entry::new("Drop-down öffnen", "", "dropdown quake yakuake guake", Command::DropdownOpen));
        }
        entries.push(Entry::new(
            "Drop-down in KDE einrichten (Taste, Position)",
            "",
            "dropdown kde setup shortcut kwin quake",
            Command::DropdownSetup,
        ));
        let autostart = if dropdown::autostart_enabled() { "an" } else { "aus" };
        entries.push(Entry::new(
            "Drop-down beim Anmelden starten",
            autostart,
            "dropdown autostart login boot",
            Command::DropdownAutostart,
        ));
        for host in ssh::load_hosts() {
            let address = host.address();
            entries.push(Entry::new(format!("SSH: {}", host.alias), address, "ssh connect", Command::Ssh(host.alias)));
        }
        entries
    }

    fn open_palette(&mut self) -> Task<Message> {
        self.renaming = None;
        self.picker = None;
        self.ssh_panel = None;
        self.palette = Some(palette::Palette::new(self.palette_entries()));
        iced::widget::operation::focus(palette::FILTER_INPUT)
    }

    fn palette_scroll(&self) -> Task<Message> {
        let Some(palette) = &self.palette else { return Task::none() };
        iced::widget::operation::scroll_to(palette::LIST, AbsoluteOffset { x: None, y: Some(palette.scroll_offset()) })
    }

    fn run_command(&mut self, command: palette::Command) -> Task<Message> {
        use palette::Command;
        match command {
            Command::Action(action) => self.handle_action(action),
            Command::RenameTab => self.update(Message::StartRename(self.active)),
            Command::OpenConfig => {
                let _ = std::process::Command::new("xdg-open")
                    .arg(config::path())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
                Task::none()
            }
            Command::Prompt(style) => {
                self.config.prompt = style.to_string();
                shell::write_prompt_style(style);
                if let Err(err) = config::save_prompt(style) {
                    self.config_error = Some(err);
                }
                self.config_modified = config::last_modified();
                Task::none()
            }
            Command::Tab(index) => {
                self.select_tab(index);
                Task::none()
            }
            Command::DropdownOpen => {
                if !dropdown::send("show")
                    && let Err(err) = dropdown::spawn_instance(false)
                {
                    self.banner = Some(format!("Drop-down konnte nicht gestartet werden: {err}"));
                }
                Task::none()
            }
            Command::DropdownQuit => iced::exit(),
            Command::AiSetKey => self.update(Message::AiSetKey),
            Command::AiDeleteKey => self.update(Message::AiDeleteKey),
            Command::EditHooks => {
                hooks::ensure_exists();
                let _ = std::process::Command::new("xdg-open")
                    .arg(hooks::path())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
                Task::none()
            }
            Command::DropdownSetup => {
                if let Some(screen) = dropdown::primary_screen() {
                    self.screen = Some(screen);
                }
                // Oben mittig auf dem Hauptbildschirm (Position im Gesamtbild aller Bildschirme)
                let size = self.dropdown_size();
                let (sx, sy, sw) = match self.screen {
                    Some(s) => (s.x, s.y, s.width),
                    None => (0, 0, self.monitor.map(|m| m.width).unwrap_or(1920.0)),
                };
                let x = sx + ((sw - size.width) / 2.0).max(0.0) as i32;
                self.banner = Some(match dropdown::setup_kde((x, sy), (size.width as u32, size.height as u32)) {
                    Ok(message) => message,
                    Err(err) => format!("Einrichtung fehlgeschlagen: {err}"),
                });
                Task::none()
            }
            Command::DropdownAutostart => {
                self.banner = Some(match dropdown::toggle_autostart() {
                    Ok(true) => "Drop-down startet ab jetzt beim Anmelden unsichtbar im Hintergrund.".into(),
                    Ok(false) => "Drop-down startet nicht mehr beim Anmelden.".into(),
                    Err(err) => err,
                });
                Task::none()
            }
            Command::Ssh(alias) => {
                let id = self.new_tab_with(Some(ssh::connect_command(&alias)));
                self.ssh_meta.hosts.entry(alias.clone()).or_default().last_used = Some(ssh::now());
                ssh::save_meta(&shell::state_dir(), &self.ssh_meta);
                if let Some(id) = id {
                    self.ssh_active.insert(id, alias);
                    self.managed_ssh.insert(id);
                }
                Task::none()
            }
        }
    }

    // --- Suche ---------------------------------------------------------------

    fn open_search(&mut self) -> Task<Message> {
        let Some(terminal) = self.focused() else { return Task::none() };
        let id = terminal.id;
        // Markierter Text (eine Zeile) wird zum Suchtext
        let selected = terminal.selection_text().filter(|t| !t.contains('\n') && t.len() < 200);
        match &mut self.search {
            Some(search) if search.terminal == id && selected.is_none() => {}
            _ => {
                let previous = self.search.take().or_else(|| self.last_search.take());
                let query = selected.or_else(|| previous.as_ref().map(|s| s.query.clone())).unwrap_or_default();
                let mut search = search::Search::new(id, query);
                if let Some(previous) = previous {
                    search.case_sensitive = previous.case_sensitive;
                    search.regex = previous.regex;
                    search.only_block = previous.only_block;
                }
                self.search = Some(search);
                self.search_update(false);
            }
        }
        iced::widget::operation::focus(search::INPUT).chain(iced::widget::operation::select_all(search::INPUT))
    }

    fn close_search(&mut self) {
        if let Some(mut search) = self.search.take() {
            search.matches.clear();
            self.last_search = Some(search);
        }
    }

    /// Sucht neu und zeigt den aktuellen Treffer, wenn `reveal`.
    fn search_update(&mut self, keep: bool) {
        let Some(search) = &mut self.search else { return };
        let Some(terminal) = self.terminals.get(&search.terminal) else {
            self.search = None;
            return;
        };
        search.refresh(terminal, keep);
        if !keep && let Some(m) = search.current_match() {
            terminal.reveal(m.start().line.0);
        }
    }

    // --- Sitzung ------------------------------------------------------------

    fn capture_session(&self) -> session::Session {
        fn node(app: &App, panes: &pane_grid::State<u64>, n: &pane_grid::Node) -> session::Node {
            match n {
                pane_grid::Node::Split { axis, ratio, a, b, .. } => session::Node::Split {
                    vertical: *axis == Axis::Vertical,
                    ratio: *ratio,
                    a: Box::new(node(app, panes, a)),
                    b: Box::new(node(app, panes, b)),
                },
                pane_grid::Node::Pane(pane) => {
                    let id = panes.get(*pane).copied().unwrap_or_default();
                    session::Node::Pane(session::PaneState {
                        cwd: app.terminals.get(&id).and_then(Terminal::current_dir),
                        ssh: app.ssh_active.get(&id).cloned(),
                        ssh_managed: app.managed_ssh.contains(&id),
                    })
                }
            }
        }
        // Reihenfolge der Bereiche wie in session::Node::panes
        fn order(panes: &pane_grid::State<u64>, n: &pane_grid::Node, out: &mut Vec<u64>) {
            match n {
                pane_grid::Node::Split { a, b, .. } => {
                    order(panes, a, out);
                    order(panes, b, out);
                }
                pane_grid::Node::Pane(pane) => out.extend(panes.get(*pane).copied()),
            }
        }
        let tabs = self
            .tabs
            .iter()
            .map(|tab| {
                let mut ids = Vec::new();
                order(&tab.panes, tab.panes.layout(), &mut ids);
                let focused = tab.focused_terminal();
                session::TabState {
                    name: tab.name.clone(),
                    sync: tab.sync,
                    focus: ids.iter().position(|id| Some(*id) == focused).unwrap_or(0),
                    layout: node(self, &tab.panes, tab.panes.layout()),
                }
            })
            .collect();
        session::Session { active: self.active, tabs }
    }

    fn save_session(&mut self) {
        if !self.config.restore_session || self.tabs.is_empty() {
            return;
        }
        let session = self.capture_session();
        if let Some(text) = session::save(&shell::state_dir(), self.session_file(), &session, &self.session_text) {
            self.session_text = text;
        }
    }

    /// Baut Tabs und Bereiche aus der gespeicherten Sitzung. SSH-Verbindungen werden neu aufgebaut.
    fn restore_session(&mut self, saved: session::Session) {
        for tab in saved.tabs {
            let mut ids = Vec::new();
            let Some(configuration) = self.restore_node(&tab.layout, &mut ids) else { continue };
            let panes = pane_grid::State::with_configuration(configuration);
            let focused_id = ids.get(tab.focus).or(ids.first()).copied();
            let Some(focus) = panes.iter().find(|(_, id)| Some(**id) == focused_id).map(|(p, _)| *p) else { continue };
            let sync = tab.sync && panes.len() > 1;
            self.tabs.push(Tab { panes, focus, name: tab.name, sync, badge: None });
        }
        self.active = saved.active.min(self.tabs.len().saturating_sub(1));
    }

    fn restore_node(&mut self, node: &session::Node, ids: &mut Vec<u64>) -> Option<pane_grid::Configuration<u64>> {
        match node {
            session::Node::Split { vertical, ratio, a, b } => {
                let a = self.restore_node(a, ids);
                let b = self.restore_node(b, ids);
                match (a, b) {
                    (Some(a), Some(b)) => Some(pane_grid::Configuration::Split {
                        axis: if *vertical { Axis::Vertical } else { Axis::Horizontal },
                        ratio: ratio.clamp(0.05, 0.95),
                        a: Box::new(a),
                        b: Box::new(b),
                    }),
                    // Ein Bereich ließ sich nicht starten: der andere bekommt den Platz
                    (a, b) => a.or(b),
                }
            }
            session::Node::Pane(pane) => {
                let cwd = pane.cwd.clone().filter(|dir| dir.is_dir());
                let id = match (&pane.ssh, pane.ssh_managed) {
                    (Some(host), true) => {
                        let id = self.spawn_command(cwd, Some(ssh::connect_command(host)))?;
                        self.managed_ssh.insert(id);
                        self.ssh_active.insert(id, host.clone());
                        id
                    }
                    (Some(host), false) => {
                        // ssh war in einer Shell getippt: Shell starten und ssh dort wieder aufrufen
                        let id = self.spawn_command(cwd, None)?;
                        let host = shell_quote(host);
                        let separator = if host.starts_with('-') { "-- " } else { "" };
                        self.pending_input.insert(id, format!("ssh {separator}{host}\r"));
                        id
                    }
                    (None, _) => self.spawn_command(cwd, None)?,
                };
                ids.push(id);
                Some(pane_grid::Configuration::Pane(id))
            }
        }
    }

    // --- Hooks ---------------------------------------------------------------

    /// SSH-Host und Gruppe einer Sitzung.
    fn host_context(&self, id: u64) -> (Option<String>, Option<String>) {
        let host = self.ssh_active.get(&id).cloned();
        let group = host.as_ref().and_then(|h| self.ssh_meta.hosts.get(h)).and_then(|m| m.group.clone());
        (host, group)
    }

    /// Führt passende Hooks aus. Tippen und Tabfarbe betreffen die Sitzung `id`.
    fn fire_hooks(&mut self, id: u64, trigger: hooks::Trigger, ctx: &hooks::Context) {
        let matching = self.hooks.matching(trigger, ctx);
        for index in matching {
            if !self.hooks.ready(index) {
                continue;
            }
            self.apply_hook(id, index, ctx);
        }
    }

    fn apply_hook(&mut self, id: u64, index: usize, ctx: &hooks::Context) {
        self.hooks.run_side_effects(index, ctx);
        let Some(hook) = self.hooks.hooks.get(index) else { return };
        let trigger = hook.trigger();
        if let Some(color) = hook.tab_color()
            && matches!(trigger, hooks::Trigger::Ssh | hooks::Trigger::Cd)
        {
            self.hook_colors.insert(id, (color.to_string(), trigger));
        }
        if let Some(text) = hook.type_text(ctx) {
            if trigger == hooks::Trigger::Ssh {
                // Erst tippen, wenn der Login durch ist (siehe send_hook_typing)
                self.hook_typing.insert(id, (text, std::time::Instant::now()));
            } else if let Some(terminal) = self.terminals.get(&id) {
                terminal.input(text.into_bytes());
            }
        }
    }

    /// SSH-Hooks: neue Verbindungen auslösen, beendete aufräumen.
    fn check_ssh_hooks(&mut self) {
        let started: Vec<(u64, String)> = self
            .ssh_active
            .iter()
            .filter(|(id, host)| self.ssh_hooked.get(*id) != Some(*host))
            .map(|(id, host)| (*id, host.clone()))
            .collect();
        let ended: Vec<u64> = self.ssh_hooked.keys().copied().filter(|id| !self.ssh_active.contains_key(id)).collect();
        for id in ended {
            self.ssh_hooked.remove(&id);
            self.hook_typing.remove(&id);
            if self.hook_colors.get(&id).is_some_and(|(_, t)| *t == hooks::Trigger::Ssh) {
                self.hook_colors.remove(&id);
            }
        }
        for (id, host) in started {
            self.ssh_hooked.insert(id, host);
            let (host, group) = self.host_context(id);
            let ctx = hooks::Context { host, group, ..Default::default() };
            self.fire_hooks(id, hooks::Trigger::Ssh, &ctx);
        }
    }

    /// Tippt den Text eines SSH-Hooks, sobald der Login fertig scheint: mindestens 1,5 s
    /// nach dem Start, seit 0,4 s keine Ausgabe, und keine Passwortabfrage in der Zeile.
    fn send_hook_typing(&mut self) {
        let now = std::time::Instant::now();
        let ready: Vec<u64> = self
            .hook_typing
            .iter()
            .filter(|(id, (_, since))| {
                let quiet =
                    self.last_output.get(*id).is_none_or(|t| now.duration_since(*t) > Duration::from_millis(400));
                now.duration_since(*since) > Duration::from_millis(1500) && quiet
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ready {
            let Some(terminal) = self.terminals.get(&id) else {
                self.hook_typing.remove(&id);
                continue;
            };
            let line = terminal.current_line_text().to_lowercase();
            let asks = ["password", "passwort", "passphrase", "(yes/no", "verification code"];
            if asks.iter().any(|a| line.contains(a)) {
                // Nach einer Minute aufgeben
                if self.hook_typing.get(&id).is_some_and(|(_, t)| now.duration_since(*t) > Duration::from_secs(60)) {
                    self.hook_typing.remove(&id);
                }
                continue;
            }
            if let Some((text, _)) = self.hook_typing.remove(&id) {
                terminal.input(text.into_bytes());
            }
        }
    }

    /// "cd"-Hooks: Ordnerwechsel erkennen.
    fn check_dir_hooks(&mut self) {
        let has_cd = self.hooks.hooks.iter().any(|h| h.trigger() == hooks::Trigger::Cd);
        let changes: Vec<(u64, PathBuf)> = self
            .terminals
            .iter()
            .filter_map(|(id, t)| t.current_dir().map(|d| (*id, d)))
            .filter(|(id, dir)| self.last_dirs.get(id) != Some(dir))
            .collect();
        for (id, dir) in changes {
            let first = self.last_dirs.insert(id, dir.clone()).is_none();
            if !has_cd || first {
                continue;
            }
            if self.hook_colors.get(&id).is_some_and(|(_, t)| *t == hooks::Trigger::Cd) {
                self.hook_colors.remove(&id);
            }
            let (host, group) = self.host_context(id);
            let ctx = hooks::Context { dir: Some(dir.display().to_string()), host, group, ..Default::default() };
            self.fire_hooks(id, hooks::Trigger::Cd, &ctx);
        }
    }

    fn hook_color(&self, id: u64) -> Option<Color> {
        let (name, _) = self.hook_colors.get(&id)?;
        sshpanel::color_of(Some(name), &self.theme)
    }

    /// Name einer Sitzung für Meldungen: Tab-Name, SSH-Host oder Titel.
    fn session_name(&self, id: u64) -> String {
        if let Some(host) = self.ssh_active.get(&id) {
            return format!("SSH {host}");
        }
        match self.tabs.iter().find(|t| t.pane_of(id).is_some()) {
            Some(tab) => tab.name.clone().or_else(|| self.titles.get(&id).cloned()).unwrap_or_else(|| "Shell".into()),
            None => "Shell".into(),
        }
    }

    /// Fokussierte Sitzung im aktiven Tab
    fn focused(&self) -> Option<&Terminal> {
        let id = self.tabs.get(self.active)?.focused_terminal()?;
        self.terminals.get(&id)
    }

    // --- Tabs und Bereiche -------------------------------------------------

    fn tab_label(&self, tab: &Tab) -> String {
        if let Some(name) = &tab.name {
            return name.clone();
        }
        let focused = tab.focused_terminal();
        // Bei SSH heißt der Tab wie der Host
        if let Some(host) = focused.and_then(|id| self.ssh_active.get(&id)) {
            return host.clone();
        }
        focused.and_then(|id| self.titles.get(&id)).cloned().unwrap_or_else(|| "Shell".to_string())
    }

    /// SSH-Host einer Sitzung mit seiner Farbe (Akzentfarbe, wenn keine gewählt).
    fn ssh_info(&self, id: u64) -> Option<(String, Color)> {
        let host = self.ssh_active.get(&id)?;
        let name = self.ssh_meta.hosts.get(host).and_then(|m| m.color.as_deref());
        // Farbe aus einem Hook geht vor der Farbe aus dem SSH-Fenster (Tab, Rahmen und Schild gleich)
        let color = self
            .hook_color(id)
            .or_else(|| sshpanel::color_of(name, &self.theme))
            .unwrap_or_else(|| to_iced(self.theme.accent));
        Some((host.clone(), color))
    }

    /// Prüft jede Sekunde, in welchen Bereichen ssh läuft (auch selbst getippt).
    fn detect_ssh(&mut self) {
        for (id, terminal) in &self.terminals {
            match ssh::foreground_target(terminal.child_pid()) {
                Some(host) => {
                    if self.ssh_active.get(id) != Some(&host) {
                        self.ssh_active.insert(*id, host);
                    }
                }
                None => {
                    self.ssh_active.remove(id);
                }
            }
        }
    }

    fn title(&self, _window: window::Id) -> String {
        match self.tabs.get(self.active) {
            Some(tab) => format!("{} – Damast", self.tab_label(tab)),
            None => "Damast".to_string(),
        }
    }

    /// Ordner der aktiven Shell, damit neue Tabs/Bereiche dort starten.
    fn active_dir(&self) -> Option<PathBuf> {
        let id = self.tabs.get(self.active)?.focused_terminal()?;
        self.terminals.get(&id)?.current_dir()
    }

    fn spawn_command(&mut self, cwd: Option<PathBuf>, command: Option<(String, Vec<String>)>) -> Option<u64> {
        let sender = self.sender.clone()?;
        let id = self.next_id;
        self.next_id += 1;
        match Terminal::new(id, sender, cwd, &self.terminal_options(), command) {
            Ok(terminal) => {
                self.terminals.insert(id, terminal);
                Some(id)
            }
            Err(err) => {
                self.error = Some(format!("Shell konnte nicht gestartet werden: {err}"));
                None
            }
        }
    }

    fn new_tab(&mut self) {
        self.new_tab_with(None);
    }

    fn new_tab_with(&mut self, command: Option<(String, Vec<String>)>) -> Option<u64> {
        let cwd = self.active_dir();
        let id = self.spawn_command(cwd, command)?;
        {
            let (panes, focus) = pane_grid::State::new(id);
            self.tabs.push(Tab { panes, focus, name: None, sync: false, badge: None });
            self.active = self.tabs.len() - 1;
        }
        Some(id)
    }

    fn split(&mut self, axis: Axis) {
        self.split_with(axis, None);
    }

    fn split_with(&mut self, axis: Axis, command: Option<(String, Vec<String>)>) -> Option<u64> {
        let cwd = self.active_dir();
        let id = self.spawn_command(cwd, command)?;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            self.terminals.remove(&id);
            return None;
        };
        if let Some((pane, _)) = tab.panes.split(axis, tab.focus, id) {
            tab.focus = pane;
        }
        Some(id)
    }

    // --- SSH-Fenster ---------------------------------------------------------

    fn open_ssh(&mut self) -> Task<Message> {
        self.renaming = None;
        self.picker = None;
        self.ssh_panel = Some(sshpanel::Panel::open());
        iced::widget::operation::focus(sshpanel::SEARCH_INPUT)
    }

    fn ssh_scroll(&self) -> Task<Message> {
        let Some(panel) = &self.ssh_panel else { return Task::none() };
        iced::widget::operation::scroll_to(
            sshpanel::LIST,
            AbsoluteOffset { x: None, y: Some(panel.scroll_offset(&self.ssh_meta)) },
        )
    }

    fn ssh_connect(&mut self, split: bool) -> Task<Message> {
        let Some(alias) =
            self.ssh_panel.as_ref().and_then(|p| p.selected_host(&self.ssh_meta)).map(|h| h.alias.clone())
        else {
            return Task::none();
        };
        self.ssh_panel = None;
        self.ssh_meta.hosts.entry(alias.clone()).or_default().last_used = Some(ssh::now());
        ssh::save_meta(&shell::state_dir(), &self.ssh_meta);
        let command = Some(ssh::connect_command(&alias));
        let id = if split && !self.tabs.is_empty() {
            self.split_with(Axis::Vertical, command)
        } else {
            self.new_tab_with(command)
        };
        if let Some(id) = id {
            self.ssh_active.insert(id, alias);
            self.managed_ssh.insert(id);
            self.check_ssh_hooks();
        }
        Task::none()
    }

    fn ssh_save(&mut self) {
        let Some(panel) = &mut self.ssh_panel else { return };
        let Some(form) = &mut panel.form else { return };
        let host = match form.validate(&panel.hosts) {
            Ok(host) => host,
            Err(err) => {
                form.error = Some(err);
                return;
            }
        };
        let original = form.original.clone();
        let group = (!form.group.trim().is_empty()).then(|| form.group.trim().to_string());
        let color = form.color.clone();

        // Verbindungsdaten nur für Hosts schreiben, die Damast verwaltet
        if host.editable {
            match &original {
                Some(name) => {
                    if let Some(existing) = panel.hosts.iter_mut().find(|h| &h.alias == name) {
                        *existing = host.clone();
                    }
                }
                None => panel.hosts.push(host.clone()),
            }
            if let Err(err) = ssh::save_damast_hosts(&panel.hosts) {
                form.error = Some(err);
                return;
            }
        }
        // Zusatzangaben, beim Umbenennen mitnehmen
        let mut meta = original.as_ref().and_then(|o| self.ssh_meta.hosts.remove(o)).unwrap_or_default();
        meta.group = group;
        meta.color = color;
        self.ssh_meta.hosts.insert(host.alias.clone(), meta);
        ssh::save_meta(&shell::state_dir(), &self.ssh_meta);

        panel.form = None;
        panel.hosts = ssh::load_hosts();
        panel.selected = panel.ordered(&self.ssh_meta).iter().position(|(_, h)| h.alias == host.alias).unwrap_or(0);
    }

    /// Schließt den Bereich einer Sitzung; leere Tabs verschwinden,
    /// ohne Tabs schließt sich das Fenster.
    fn close_terminal(&mut self, id: u64) -> Task<Message> {
        self.terminals.remove(&id);
        self.titles.remove(&id);
        let Some(tab_index) = self.tabs.iter().position(|t| t.pane_of(id).is_some()) else {
            return Task::none();
        };
        let tab = &mut self.tabs[tab_index];
        let pane = tab.pane_of(id).unwrap();
        if tab.panes.len() > 1 {
            if let Some((_, sibling)) = tab.panes.close(pane)
                && tab.focus == pane
            {
                tab.focus = sibling;
            }
            if tab.panes.len() == 1 {
                tab.sync = false;
            }
            Task::none()
        } else {
            self.remove_tab(tab_index)
        }
    }

    fn close_tab(&mut self, index: usize) -> Task<Message> {
        if let Some(tab) = self.tabs.get(index) {
            for id in tab.terminal_ids() {
                self.terminals.remove(&id);
                self.titles.remove(&id);
            }
        }
        self.remove_tab(index)
    }

    fn remove_tab(&mut self, index: usize) -> Task<Message> {
        if index >= self.tabs.len() {
            return Task::none();
        }
        self.tabs.remove(index);
        self.renaming = None;
        if self.tabs.is_empty() {
            // Drop-down bleibt im Hintergrund bereit, beim nächsten Einblenden gibt es einen neuen Tab
            if self.is_dropdown() {
                return self.window.map(window::close).unwrap_or_else(Task::none);
            }
            return iced::exit();
        }
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Task::none()
    }

    fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
        }
    }

    /// Alle Sitzungen, die eine Eingabe bekommen: bei Sync alle im Tab.
    fn input_targets(&self, id: u64) -> Vec<u64> {
        match self.tabs.iter().find(|t| t.pane_of(id).is_some()) {
            Some(tab) if tab.sync => tab.terminal_ids(),
            _ => vec![id],
        }
    }

    // --- Nachrichten -------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle_message(message);
        // Was man sieht, braucht keinen Hinweis mehr
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.badge = None;
        }
        task
    }

    /// Tippt wartende Befehle, sobald die Shell ihren Prompt zeigt
    /// (ohne Shell-Integration nach 2 Sekunden).
    fn send_pending_input(&mut self) {
        if self.pending_input.is_empty() {
            return;
        }
        let ready: Vec<u64> = self
            .pending_input
            .keys()
            .copied()
            .filter(|id| self.terminals.get(id).is_none_or(|t| t.at_prompt() || t.age() > Duration::from_secs(2)))
            .collect();
        for id in ready {
            if let (Some(text), Some(terminal)) = (self.pending_input.remove(&id), self.terminals.get(&id)) {
                terminal.input(text.into_bytes());
            }
        }
    }

    /// Setzt einen Hinweis am Tab einer Sitzung, wenn der Tab gerade nicht sichtbar ist.
    fn mark_tab(&mut self, id: u64, badge: tabbar::Badge) -> bool {
        // Gerade gestartete Bereiche zeichnen ihren Prompt, das ist keine Neuigkeit
        if badge == tabbar::Badge::Activity && self.terminals.get(&id).is_some_and(|t| t.age() < Duration::from_secs(3))
        {
            return false;
        }
        let Some(index) = self.tabs.iter().position(|t| t.pane_of(id).is_some()) else { return false };
        if index == self.active {
            return false;
        }
        let tab = &mut self.tabs[index];
        tab.badge = tab.badge.max(Some(badge));
        true
    }

    /// Desktop-Meldung, höchstens alle 3 Sekunden je Sitzung. Lässt die Taskleiste blinken.
    fn desktop_notify(&mut self, id: u64, title: &str, body: &str, icon: &str) -> Task<Message> {
        let now = std::time::Instant::now();
        if self.last_notified.get(&id).is_some_and(|last| now.duration_since(*last) < Duration::from_secs(3)) {
            return Task::none();
        }
        self.last_notified.insert(id, now);
        send_notification(title, body, icon);
        window::latest()
            .and_then(|window| window::request_user_attention(window, Some(window::UserAttention::Informational)))
    }

    fn handle_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PtyReady(sender) => {
                self.sender = Some(sender);
                if self.tabs.is_empty()
                    && self.config.restore_session
                    && let Some(saved) = session::load(&shell::state_dir(), self.session_file())
                {
                    self.restore_session(saved);
                }
                if self.tabs.is_empty() {
                    self.new_tab();
                }
            }
            Message::Pty(id, notice) => return self.handle_notice(id, &notice),
            Message::WindowFocus(focused) => {
                self.window_focused = focused;
                let settled = self.opened_at.elapsed() > Duration::from_millis(700);
                if !focused
                    && self.is_dropdown()
                    && self.config.dropdown_hide_on_blur
                    && settled
                    && let Some(id) = self.window
                {
                    return window::close(id);
                }
            }
            Message::WindowOpened(id) => {
                if self.tabs.is_empty() && self.sender.is_some() {
                    self.new_tab();
                }
                return Task::batch([window::monitor_size(id).map(Message::MonitorSize), window::gain_focus(id)]);
            }
            Message::WindowClosed(id) => {
                if self.window == Some(id) {
                    self.window = None;
                    self.window_focused = false;
                    if !self.is_dropdown() {
                        return iced::exit();
                    }
                }
            }
            Message::MonitorSize(size) => {
                debug_log!("Bildschirmgröße laut Fenster: {size:?}");
                if let Some(size) = size {
                    self.monitor = Some(size);
                }
                if self.is_dropdown()
                    && let Some(id) = self.window
                {
                    let target = self.dropdown_size();
                    let monitor = self.monitor.unwrap_or(target);
                    let x = ((monitor.width - target.width) / 2.0).max(0.0);
                    // Position wirkt nur unter X11; unter Wayland setzt sie die KWin-Regel
                    return Task::batch([window::resize(id, target), window::move_to(id, iced::Point::new(x, 0.0))]);
                }
            }
            Message::Remote(command) => {
                debug_log!("Steuerbefehl: {command}");
                match command.as_str() {
                    "toggle" => return self.toggle_window(false),
                    "show" => return self.toggle_window(true),
                    _ => {}
                }
            }
            Message::DismissBanner => self.banner = None,
            Message::AnimationTick => {}
            Message::EnterPressed(id, line) => {
                let (host, group) = self.host_context(id);
                let ctx = hooks::Context { line: line.clone(), command: line, host, group, ..Default::default() };
                let matching = self.hooks.matching(hooks::Trigger::Before, &ctx);
                match matching.first().and_then(|i| self.hooks.hooks.get(*i)) {
                    Some(hook) => {
                        let text = hook.confirm_text(&ctx);
                        self.confirm = Some(PendingConfirm { terminal: id, text, hooks: matching, context: ctx });
                    }
                    None => return self.update(Message::Input(id, b"\r".to_vec())),
                }
            }
            Message::ConfirmAnswer(yes) => {
                if let Some(pending) = self.confirm.take()
                    && yes
                {
                    for index in &pending.hooks {
                        self.hooks.run_side_effects(*index, &pending.context);
                    }
                    return self.update(Message::Input(pending.terminal, b"\r".to_vec()));
                }
            }
            Message::Input(id, bytes) => {
                self.blink_on = true;
                self.last_notified.remove(&id);
                for target in self.input_targets(id) {
                    if let Some(terminal) = self.terminals.get(&target) {
                        terminal.input(bytes.clone());
                    }
                }
            }
            Message::Paste(id, text) => {
                for target in self.input_targets(id) {
                    if let Some(terminal) = self.terminals.get(&target) {
                        terminal.paste(&text);
                    }
                }
            }
            Message::Action(action) => return self.handle_action(action),
            Message::FocusTerminal(id) => {
                if let Some(tab) = self.tabs.get_mut(self.active)
                    && let Some(pane) = tab.pane_of(id)
                {
                    tab.focus = pane;
                }
            }
            Message::PaneResized(pane_grid::ResizeEvent { split, ratio }) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.panes.resize(split, ratio);
                }
            }
            Message::NewTab => self.new_tab(),
            Message::CloseTab(index) => return self.close_tab(index),
            Message::TabPressed(index) => {
                self.select_tab(index);
                self.dragging_tab = Some(index);
            }
            Message::TabHovered(hovered) => {
                self.hovered_tab = hovered;
                // Tab mit gedrückter Maus verschieben
                if let (Some(from), Some(to)) = (self.dragging_tab, hovered)
                    && from != to
                    && from < self.tabs.len()
                    && to < self.tabs.len()
                {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = to;
                    self.dragging_tab = Some(to);
                }
            }
            Message::MouseReleased => self.dragging_tab = None,
            Message::StartRename(index) => {
                if let Some(tab) = self.tabs.get(index) {
                    let current = self.tab_label(tab);
                    self.renaming = Some((index, current));
                    self.active = index;
                    return iced::widget::operation::focus(tabbar::RENAME_INPUT)
                        .chain(iced::widget::operation::select_all(tabbar::RENAME_INPUT));
                }
            }
            Message::RenameChanged(value) => {
                if let Some((_, current)) = &mut self.renaming {
                    *current = value;
                }
            }
            Message::RenameSubmit => {
                if let Some((index, value)) = self.renaming.take()
                    && let Some(tab) = self.tabs.get_mut(index)
                {
                    let value = value.trim();
                    // Leerer Name = wieder automatischer Titel
                    tab.name = (!value.is_empty()).then(|| value.to_string());
                }
            }
            Message::AiExplain(..)
            | Message::AiSend
            | Message::AiResult(..)
            | Message::AiKeyInput(_)
            | Message::AiKeySave
            | Message::AiKeySaved(..)
            | Message::AiAccept
            | Message::AiCopy
            | Message::AiClose
            | Message::AiSetKey
            | Message::AiDeleteKey
            | Message::AiKeyDeleted(_) => return self.update_ai(message),
            Message::Escape => {
                self.renaming = None;
                if self.picker.is_some() {
                    return self.update(Message::PickerCancel);
                }
                if self.palette.take().is_some() {
                    return Task::none();
                }
                if self.confirm.take().is_some() {
                    return Task::none();
                }
                if self.ssh_panel.is_none() && self.ai.take().is_some() {
                    return Task::none();
                }
                if self.ssh_panel.is_none() && self.search.is_some() {
                    self.close_search();
                    return Task::none();
                }
                if let Some(panel) = &mut self.ssh_panel {
                    if panel.form.is_some() {
                        panel.form = None;
                        return iced::widget::operation::focus(sshpanel::SEARCH_INPUT);
                    }
                    self.ssh_panel = None;
                }
            }
            Message::CheckConfig => {
                self.check_config();
                self.detect_ssh();
                match self.hooks.reload_if_changed() {
                    Some(Ok(())) => self.hooks_error = None,
                    Some(Err(err)) => self.hooks_error = Some(err),
                    None => {}
                }
                self.check_ssh_hooks();
                self.check_dir_hooks();
                self.send_hook_typing();
                // Neue Ausgabe verschiebt die Treffer, also neu suchen
                self.search_update(true);
                self.send_pending_input();
                self.save_session();
                // Bilder, die aus dem Verlauf gefallen sind, aus dem Speicher werfen
                self.ticks = self.ticks.wrapping_add(1);
                if self.ticks.is_multiple_of(5) {
                    for terminal in self.terminals.values() {
                        terminal.prune_images();
                    }
                }
            }
            Message::SshFilter(value) => {
                if let Some(panel) = &mut self.ssh_panel {
                    panel.filter = value;
                    panel.selected = 0;
                }
                return self.ssh_scroll();
            }
            Message::SshMove(delta) => {
                if let Some(panel) = &self.ssh_panel {
                    let count = panel.ordered(&self.ssh_meta).len() as i32;
                    if count > 0 {
                        let selected = (panel.selected as i32 + delta).clamp(0, count - 1) as usize;
                        if let Some(panel) = &mut self.ssh_panel {
                            panel.selected = selected;
                        }
                    }
                }
                return self.ssh_scroll();
            }
            Message::SshHover(index, inside) => {
                if let Some(panel) = &mut self.ssh_panel {
                    if inside {
                        panel.hovered = Some(index);
                    } else if panel.hovered == Some(index) {
                        panel.hovered = None;
                    }
                }
            }
            Message::PickerHover(index, inside) => {
                if let Some(picker) = &mut self.picker {
                    if inside {
                        picker.hovered = Some(index);
                    } else if picker.hovered == Some(index) {
                        picker.hovered = None;
                    }
                }
            }
            Message::SshSelect(index) => {
                if let Some(panel) = &mut self.ssh_panel {
                    panel.selected = index;
                }
            }
            Message::SshConnect { split } => return self.ssh_connect(split),
            Message::SshToggleFavorite(alias) => {
                let entry = self.ssh_meta.hosts.entry(alias).or_default();
                entry.favorite = !entry.favorite;
                ssh::save_meta(&shell::state_dir(), &self.ssh_meta);
            }
            Message::SshNew | Message::SshEdit => {
                if let Some(panel) = &self.ssh_panel {
                    let host = if matches!(message, Message::SshEdit) {
                        match panel.selected_host(&self.ssh_meta) {
                            Some(h) => Some(h.clone()),
                            None => return Task::none(),
                        }
                    } else {
                        None
                    };
                    let form = panel.form_for(host.as_ref(), &self.ssh_meta);
                    if let Some(panel) = &mut self.ssh_panel {
                        panel.form = Some(form);
                    }
                    return iced::widget::operation::focus(sshpanel::FORM_FIRST);
                }
            }
            Message::SshClose => self.ssh_panel = None,
            Message::SshForm(field, value) => {
                if let Some(form) = self.ssh_panel.as_mut().and_then(|p| p.form.as_mut()) {
                    let target = match field {
                        sshpanel::Field::Alias => &mut form.alias,
                        sshpanel::Field::HostName => &mut form.hostname,
                        sshpanel::Field::User => &mut form.user,
                        sshpanel::Field::Port => &mut form.port,
                        sshpanel::Field::Group => &mut form.group,
                    };
                    *target = value;
                    form.error = None;
                }
            }
            Message::SshKey(label) => {
                if let Some(form) = self.ssh_panel.as_mut().and_then(|p| p.form.as_mut()) {
                    form.identity = if label.starts_with("Keiner") {
                        None
                    } else {
                        Some(label.trim_end_matches(" (PuTTY)").to_string())
                    };
                }
            }
            Message::SshColor(color) => {
                if let Some(form) = self.ssh_panel.as_mut().and_then(|p| p.form.as_mut()) {
                    form.color = color;
                }
            }
            Message::SshSave => self.ssh_save(),
            Message::SshDelete => {
                if let Some(panel) = &mut self.ssh_panel
                    && let Some(original) = panel.form.as_ref().and_then(|f| f.original.clone())
                {
                    panel.hosts.retain(|h| h.alias != original);
                    if let Err(err) = ssh::save_damast_hosts(&panel.hosts) {
                        if let Some(form) = &mut panel.form {
                            form.error = Some(err);
                        }
                        return Task::none();
                    }
                    self.ssh_meta.hosts.remove(&original);
                    ssh::save_meta(&shell::state_dir(), &self.ssh_meta);
                    panel.form = None;
                    panel.hosts = ssh::load_hosts();
                    panel.selected = 0;
                }
            }
            Message::SshFocus { back } => {
                return if back {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                };
            }
            Message::SshCancelForm => {
                if let Some(panel) = &mut self.ssh_panel {
                    panel.form = None;
                }
            }
            Message::BlinkTick => self.blink_on = !self.blink_on,
            Message::PickerMove(delta) => {
                let count = self.picker_entries().len();
                if let Some(picker) = &mut self.picker
                    && count > 0
                {
                    picker.selected = (picker.selected as i32 + delta).clamp(0, count as i32 - 1) as usize;
                    return self.picker_preview();
                }
            }
            Message::PickerFilter(value) => {
                if let Some(picker) = &mut self.picker {
                    picker.filter = value;
                    picker.selected = 0;
                    return self.picker_preview();
                }
            }
            Message::PickerSelect(index) => {
                if let Some(picker) = &mut self.picker {
                    picker.selected = index;
                    return self.picker_preview();
                }
            }
            Message::PickerConfirm => {
                let chosen =
                    self.picker.as_ref().and_then(|p| self.picker_entries().get(p.selected).map(|t| t.id.clone()));
                self.picker = None;
                if let Some(id) = chosen {
                    self.show_theme(&id);
                    self.config.theme = id.clone();
                    if let Err(err) = config::save_theme(&id) {
                        self.config_error = Some(err);
                    }
                    self.config_modified = config::last_modified();
                }
            }
            Message::PickerCancel => {
                if let Some(picker) = self.picker.take() {
                    self.show_theme(&picker.original);
                }
            }
            Message::ToggleFavorite(id) => {
                let current =
                    self.picker.as_ref().and_then(|p| self.picker_entries().get(p.selected).map(|t| t.id.clone()));
                if let Some(pos) = self.config.favorites.iter().position(|f| *f == id) {
                    self.config.favorites.remove(pos);
                } else {
                    self.config.favorites.push(id);
                }
                if let Err(err) = config::save_favorites(&self.config.favorites) {
                    self.config_error = Some(err);
                }
                self.config_modified = config::last_modified();
                // Auswahl bleibt auf demselben Theme, auch wenn es in der Liste wandert
                if let Some(current) = current {
                    let index = self.picker_entries().iter().position(|t| t.id == current).unwrap_or(0);
                    if let Some(picker) = &mut self.picker {
                        picker.selected = index;
                    }
                }
            }
            Message::PaletteFilter(value) => {
                if let Some(palette) = &mut self.palette {
                    palette.filter = value;
                    palette.selected = 0;
                    palette.hovered = None;
                }
                return self.palette_scroll();
            }
            Message::PaletteMove(delta) => {
                if let Some(palette) = &mut self.palette {
                    let count = palette.visible().len() as i32;
                    if count > 0 {
                        palette.selected = (palette.selected as i32 + delta).clamp(0, count - 1) as usize;
                    }
                }
                return self.palette_scroll();
            }
            Message::PaletteHover(index, inside) => {
                if let Some(palette) = &mut self.palette {
                    if inside {
                        palette.hovered = Some(index);
                    } else if palette.hovered == Some(index) {
                        palette.hovered = None;
                    }
                }
            }
            Message::PaletteRun(index) => {
                let command = self.palette.as_mut().and_then(|p| {
                    if let Some(index) = index {
                        p.selected = index;
                    }
                    p.selected_command()
                });
                self.palette = None;
                if let Some(command) = command {
                    return self.run_command(command);
                }
            }
            Message::PaletteClose => self.palette = None,
            Message::SearchInput(value) => {
                if let Some(search) = &mut self.search {
                    search.query = value;
                }
                self.search_update(false);
            }
            Message::SearchToggle(toggle) => {
                if let Some(search) = &mut self.search {
                    search.toggle(toggle);
                }
                self.search_update(false);
                return iced::widget::operation::focus(search::INPUT);
            }
            Message::SearchStep { up } => {
                if let Some(search) = &mut self.search {
                    search.step(up);
                    if let (Some(m), Some(terminal)) = (search.current_match(), self.terminals.get(&search.terminal)) {
                        terminal.reveal(m.start().line.0);
                    }
                }
            }
            Message::SearchClose => self.close_search(),
            Message::Noop => {}
        }
        Task::none()
    }

    fn handle_action(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::NewTab => self.new_tab(),
            Action::ClosePane => {
                if let Some(id) = self.tabs.get(self.active).and_then(Tab::focused_terminal) {
                    return self.close_terminal(id);
                }
            }
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    self.active = (self.active + 1) % self.tabs.len();
                }
            }
            Action::PrevTab => {
                if !self.tabs.is_empty() {
                    self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
                }
            }
            Action::GotoTab(index) => self.select_tab(index),
            Action::SplitSideBySide => self.split(Axis::Vertical),
            Action::SplitStacked => self.split(Axis::Horizontal),
            Action::FocusPane(direction) => {
                if let Some(tab) = self.tabs.get_mut(self.active)
                    && let Some(pane) = tab.panes.adjacent(tab.focus, direction)
                {
                    tab.focus = pane;
                }
            }
            Action::ToggleSync => {
                if let Some(tab) = self.tabs.get_mut(self.active)
                    && tab.panes.len() > 1
                {
                    tab.sync = !tab.sync;
                }
            }
            Action::ThemePicker => return self.open_picker(),
            Action::Palette => return self.open_palette(),
            Action::Search => return self.open_search(),
            Action::SshManager => return self.open_ssh(),
            Action::ZoomIn => self.font_size = (self.font_size + 1.0).min(MAX_FONT_SIZE),
            Action::ZoomOut => self.font_size = (self.font_size - 1.0).max(MIN_FONT_SIZE),
            Action::ZoomReset => self.font_size = self.config.font_size,
            // Per Taste erledigt das Terminal-Widget diese selbst, hier kommen sie aus der Palette
            Action::Copy => {
                let text = self
                    .focused()
                    .and_then(|t| t.selection_text().or_else(|| t.selected_block().and_then(|b| t.block_output(b))));
                if let Some(text) = text {
                    return iced::clipboard::write(text);
                }
            }
            Action::Ai => {
                if let Some(id) = self.focused().map(|t| t.id) {
                    // Nochmal drücken schließt die Leiste
                    if self.ai.as_ref().is_some_and(|b| b.terminal == id && !b.is_modal()) {
                        self.ai = None;
                        return Task::none();
                    }
                    return self.ai_start(id, AiSource::Auto);
                }
            }
            Action::AiCommand => {
                if let Some(id) = self.focused().map(|t| t.id) {
                    return self.ai_start(id, AiSource::Command);
                }
            }
            Action::CopyCommand => {
                if let Some(text) = self.focused().and_then(|t| t.selected_block().and_then(|b| t.block_command(b))) {
                    return iced::clipboard::write(text);
                }
            }
            Action::Paste => {
                if let Some(id) = self.focused().map(|t| t.id) {
                    return iced::clipboard::read().map(move |text| match text {
                        Some(text) => Message::Paste(id, text),
                        None => Message::Noop,
                    });
                }
            }
            Action::PrevBlock | Action::NextBlock => {
                let direction =
                    if action == Action::PrevBlock { terminal::Jump::Previous } else { terminal::Jump::Next };
                if let Some(t) = self.focused() {
                    t.set_selected_block(t.jump(direction));
                }
            }
        }
        Task::none()
    }

    fn handle_notice(&mut self, id: u64, notice: &Notice) -> Task<Message> {
        match notice {
            Notice::Term(event) => self.handle_pty_event(id, event),
            Notice::CommandStarted { command } => {
                let dir = self.terminals.get(&id).and_then(Terminal::current_dir);
                self.history.add(command, dir.as_deref());
                Task::none()
            }
            Notice::CommandFinished { command, exit, duration } => {
                // Neu installierte Programme sollen sofort grün erscheinen
                highlight::refresh_executables();
                let badge = if *exit == 0 { tabbar::Badge::Done } else { tabbar::Badge::Failed };
                let hidden = self.mark_tab(id, badge);
                let (host, group) = self.host_context(id);
                let ctx = hooks::Context {
                    command: command.clone().unwrap_or_default(),
                    exit: Some(*exit),
                    duration: Some(*duration),
                    dir: self.terminals.get(&id).and_then(Terminal::current_dir).map(|d| d.display().to_string()),
                    host,
                    group,
                    ..Default::default()
                };
                self.fire_hooks(id, hooks::Trigger::Finished, &ctx);
                let limit = self.config.notify_after;
                if limit > 0 && duration.as_secs() >= limit && (!self.window_focused || hidden) {
                    let (title, body, icon) = command_message(command.as_deref().unwrap_or("Befehl"), *exit, *duration);
                    return self.desktop_notify(id, &title, &body, icon);
                }
                Task::none()
            }
            Notice::OutputMatch { generation, hook, line } => {
                if *generation == self.hooks.current_generation() && self.hooks.ready(*hook) {
                    let (host, group) = self.host_context(id);
                    let ctx = hooks::Context { line: line.clone(), host, group, ..Default::default() };
                    self.apply_hook(id, *hook, &ctx);
                }
                Task::none()
            }
            Notice::Reply(bytes) => {
                if let Some(terminal) = self.terminals.get(&id) {
                    terminal.write(bytes.clone());
                }
                Task::none()
            }
            Notice::Notification { title, body } => {
                let hidden = self.mark_tab(id, tabbar::Badge::Bell);
                if !self.window_focused || hidden {
                    let title = title.clone().unwrap_or_else(|| self.session_name(id));
                    return self.desktop_notify(id, &title, body, "dialog-information");
                }
                Task::none()
            }
        }
    }

    fn handle_pty_event(&mut self, id: u64, event: &TermEvent) -> Task<Message> {
        if !self.terminals.contains_key(&id) {
            return Task::none();
        }
        match event {
            TermEvent::Wakeup => {
                self.mark_tab(id, tabbar::Badge::Activity);
                self.send_pending_input();
                self.last_output.insert(id, std::time::Instant::now());
            }
            TermEvent::Bell => {
                let hidden = self.mark_tab(id, tabbar::Badge::Bell);
                if !self.window_focused || hidden {
                    let name = self.session_name(id);
                    return self.desktop_notify(id, "🔔 Glocke", &name, "dialog-information");
                }
            }
            _ => {}
        }
        let Some(terminal) = self.terminals.get(&id) else { return Task::none() };
        match event {
            TermEvent::Wakeup => terminal.wakeup_handled(),
            TermEvent::Title(title) => {
                self.titles.insert(id, clean_title(title));
            }
            TermEvent::ResetTitle => {
                self.titles.remove(&id);
            }
            TermEvent::PtyWrite(text) => terminal.write(text.clone().into_bytes()),
            TermEvent::ClipboardStore(_, text) => return iced::clipboard::write(text.clone()),
            TermEvent::ColorRequest(index, format) => {
                let index = *index;
                let color = if index < 16 {
                    self.theme.ansi[index]
                } else {
                    match index {
                        256 => self.theme.foreground,
                        257 => self.theme.background,
                        258 => self.theme.cursor,
                        _ => self.theme.indexed(index.min(255) as u8),
                    }
                };
                terminal.write(format(color).into_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                terminal.write(format(terminal.size().into()).into_bytes());
            }
            TermEvent::Exit | TermEvent::ChildExit(_) => return self.close_terminal(id),
            _ => {}
        }
        Task::none()
    }

    // --- Ansicht -----------------------------------------------------------

    fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let Some(tab) = self.tabs.get(self.active) else {
            let message = self.error.clone().unwrap_or_default();
            let bg = self.theme.background_color();
            return container(text(message))
                .center(Length::Fill)
                .style(move |_| container::Style { background: Some(Background::Color(bg)), ..Default::default() })
                .into();
        };

        let bar = tabbar::view(
            tabbar::BarState {
                tabs: self
                    .tabs
                    .iter()
                    .map(|t| tabbar::TabInfo {
                        label: self.tab_label(t),
                        sync: t.sync,
                        badge: t.badge,
                        color: t.focused_terminal().and_then(|id| self.hook_color(id)),
                        ssh: t.focused_terminal().and_then(|id| self.ssh_info(id)).map(|(_, color)| color),
                    })
                    .collect(),
                active: self.active,
                hovered: self.hovered_tab,
                renaming: self.renaming.as_ref().map(|(i, v)| (*i, v.as_str())),
            },
            &self.theme,
        );

        let highlight = if tab.sync {
            Highlight::Sync
        } else if tab.panes.len() > 1 {
            Highlight::Focus
        } else {
            Highlight::None
        };
        let keyboard_free = self.renaming.is_none()
            && self.picker.is_none()
            && self.ssh_panel.is_none()
            && self.palette.is_none()
            && self.search.is_none()
            && self.confirm.is_none()
            && !self.ai.as_ref().is_some_and(|b| b.is_modal());
        let style = widget::Style {
            font: self.font,
            font_size: self.font_size,
            line_height: self.config.line_height,
            padding: self.config.padding,
            blink_on: self.blink_on || !self.config.cursor_blink,
            highlight_input: self.config.highlight && self.config.shell_integration,
            autosuggest: self.config.autosuggest && self.config.shell_integration,
        };

        let grid = PaneGrid::new(&tab.panes, |pane, id, _maximized| {
            let content: Element<'_, Message> = match self.terminals.get(id) {
                Some(terminal) => {
                    let active = pane == tab.focus && keyboard_free;
                    TerminalView::new(terminal, &self.theme, style, active, highlight, &self.history)
                        .ssh(self.ssh_info(*id))
                        .ai(self.ai_settings().is_ok(), self.ai.is_some())
                        .search(
                            self.search
                                .as_ref()
                                .filter(|s| s.terminal == *id)
                                .map(|s| (s.matches.as_slice(), s.current)),
                        )
                        .into()
                }
                None => container(text("")).into(),
            };
            // Ohne eigenen Hintergrund (sonst liegt eine zweite Farbschicht unter dem Terminal)
            pane_grid::Content::new(content).style(|_| container::Style::default())
        })
        .spacing(SPLIT_WIDTH)
        .on_resize(8, Message::PaneResized)
        .style({
            let accent = to_iced(self.theme.accent);
            move |_| pane_grid::Style {
                hovered_region: pane_grid::Highlight {
                    background: Background::Color(Color::TRANSPARENT),
                    border: iced::Border::default(),
                },
                picked_split: pane_grid::Line { color: accent, width: SPLIT_WIDTH },
                hovered_split: pane_grid::Line { color: Color { a: 0.7, ..accent }, width: SPLIT_WIDTH },
            }
        });

        // Kein eigener Hintergrund: die Bereiche zeichnen Hintergrund und Trennlinien selbst,
        // sonst lägen zwei Farbschichten übereinander und die Transparenz wäre ungleichmäßig
        let body = container(grid).width(Length::Fill).height(Length::Fill);

        let mut main = column![bar];
        let errors: Vec<&String> = self.config_error.iter().chain(self.hooks_error.iter()).collect();
        if !errors.is_empty() {
            let err = errors.iter().map(|e| e.as_str()).collect::<Vec<_>>().join(" · ");
            main = main.push(
                container(text(err.clone()).font(widget::FONT).size(12).color(Color::WHITE))
                    .padding([4, 10])
                    .width(Length::Fill)
                    .style(|_| container::Style {
                        background: Some(Background::Color(Color::from_rgb8(0x7a, 0x22, 0x22))),
                        ..Default::default()
                    }),
            );
        }
        if let Some(banner) = &self.banner {
            let accent = to_iced(self.theme.accent);
            let fg = to_iced(self.theme.foreground);
            let bg = self.theme.chrome_color();
            main = main.push(
                iced::widget::mouse_area(
                    container(
                        iced::widget::row![
                            text(banner.clone()).font(widget::FONT).size(12).color(fg).width(Length::Fill),
                            text("×").font(widget::FONT).size(15).color(fg),
                        ]
                        .spacing(10)
                        .align_y(iced::Alignment::Center),
                    )
                    .padding([5, 10])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg)),
                        border: iced::Border { color: accent, width: 1.0, radius: 0.0.into() },
                        ..Default::default()
                    }),
                )
                .on_press(Message::DismissBanner)
                .interaction(mouse::Interaction::Pointer),
            );
        }
        let mut main = main.push(body);
        if let Some(search) = &self.search {
            main = main.push(search::view(search, &self.theme));
        }
        if let Some(bar) = &self.ai {
            main = main.push(aiview::view(bar, &self.theme, 380.0));
        }

        if let Some(panel) = &self.ssh_panel {
            return stack![main, sshpanel::view(panel, &self.ssh_meta, &self.theme)].into();
        }
        if let Some(palette) = &self.palette {
            return stack![main, palette::view(palette, &self.theme)].into();
        }
        if let Some(confirm) = &self.confirm {
            return stack![main, confirm_view(&confirm.text, &self.theme)].into();
        }
        match &self.picker {
            Some(picker) => {
                let list = self.picker_entries();
                let overlay = picker::view(picker, &list, &self.config.favorites, &self.theme);
                stack![main, overlay].into()
            }
            None => main.into(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            Subscription::run(pty_events),
            event::listen_with(global_event),
            iced::time::every(Duration::from_secs(1)).map(|_| Message::CheckConfig),
            window::close_events().map(Message::WindowClosed),
        ];
        if self.is_dropdown() {
            subscriptions.push(Subscription::run(dropdown::listen));
        }
        // Animierte Bilder im sichtbaren Tab: regelmäßig neu zeichnen
        let animated = self.window.is_some()
            && self.tabs.get(self.active).is_some_and(|tab| {
                tab.terminal_ids().iter().any(|id| self.terminals.get(id).is_some_and(|t| t.images().has_animation()))
            });
        if animated {
            subscriptions.push(iced::time::every(Duration::from_millis(40)).map(|_| Message::AnimationTick));
        }
        if self.picker.is_some() {
            subscriptions.push(event::listen_with(picker_keys));
        }
        if self.palette.is_some() {
            subscriptions.push(event::listen_with(palette_keys));
        }
        if self.confirm.is_some() {
            subscriptions.push(event::listen_with(confirm_keys));
        }
        if self.palette.is_none() && self.ssh_panel.is_none() && self.confirm.is_none() {
            match self.ai.as_ref().map(|b| &b.state) {
                Some(aiview::State::Preview) => subscriptions.push(event::listen_with(ai_keys)),
                Some(aiview::State::Command(_)) => subscriptions.push(event::listen_with(ai_command_keys)),
                _ => {}
            }
        }
        if self.search.is_some() && self.palette.is_none() && self.ssh_panel.is_none() && self.picker.is_none() {
            subscriptions.push(event::listen_with(search_keys));
        }
        match self.ssh_panel.as_ref().map(|p| p.form.is_some()) {
            Some(false) => subscriptions.push(event::listen_with(ssh_keys)),
            Some(true) => subscriptions.push(event::listen_with(ssh_form_keys)),
            None => {}
        }
        if self.config.cursor_blink {
            subscriptions.push(iced::time::every(Duration::from_millis(530)).map(|_| Message::BlinkTick));
        }
        Subscription::batch(subscriptions)
    }
}

fn global_event(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    if let iced::Event::Window(window_event) = &event
        && !matches!(window_event, window::Event::RedrawRequested(_))
    {
        debug_log!("Fensterereignis: {window_event:?}");
    }
    match event {
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::MouseReleased),
        iced::Event::Window(window::Event::Focused) => Some(Message::WindowFocus(true)),
        iced::Event::Window(window::Event::Unfocused) => Some(Message::WindowFocus(false)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) => Some(Message::Escape),
        _ => None,
    }
}

/// Pfeiltasten im Theme-Wähler (das Suchfeld hat dabei den Fokus).
/// Tasten im SSH-Fenster (das Suchfeld hat dabei den Fokus).
fn ssh_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else { return None };
    match key {
        keyboard::Key::Named(Named::ArrowUp) => Some(Message::SshMove(-1)),
        keyboard::Key::Named(Named::ArrowDown) => Some(Message::SshMove(1)),
        keyboard::Key::Named(Named::PageUp) => Some(Message::SshMove(-8)),
        keyboard::Key::Named(Named::PageDown) => Some(Message::SshMove(8)),
        keyboard::Key::Named(Named::Enter) => Some(Message::SshConnect { split: modifiers.control() }),
        keyboard::Key::Character(c) if modifiers.control() && c.as_str() == "n" => Some(Message::SshNew),
        keyboard::Key::Character(c) if modifiers.control() && c.as_str() == "e" => Some(Message::SshEdit),
        _ => None,
    }
}

/// Tab springt im SSH-Formular ins nächste Feld.
fn ssh_form_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else { return None };
    match key {
        keyboard::Key::Named(keyboard::key::Named::Tab) => Some(Message::SshFocus { back: modifiers.shift() }),
        _ => None,
    }
}

/// Rückfrage: J/Y führt aus, N/Enter/Esc bricht ab (Enter absichtlich "nein").
fn confirm_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) = event else { return None };
    match key {
        keyboard::Key::Character(c) if matches!(c.as_str(), "j" | "J" | "y" | "Y") => {
            Some(Message::ConfirmAnswer(true))
        }
        keyboard::Key::Character(c) if matches!(c.as_str(), "n" | "N") => Some(Message::ConfirmAnswer(false)),
        keyboard::Key::Named(keyboard::key::Named::Enter) => Some(Message::ConfirmAnswer(false)),
        _ => None,
    }
}

/// Fenster für die Rückfrage eines "before"-Hooks.
fn confirm_view<'a>(message: &'a str, theme: &'a Theme) -> Element<'a, Message> {
    use iced::widget::{button, row};
    let fg = to_iced(theme.foreground);
    let warn = to_iced(theme.ansi[1]);
    let muted = to_iced(theme.muted);
    let mut lines = message.lines();
    let title = lines.next().unwrap_or("Wirklich ausführen?");
    let detail: Vec<&str> = lines.collect();
    let mut content = column![text(title).font(widget::FONT).size(15).color(fg)].spacing(10);
    if !detail.is_empty() {
        content = content.push(
            container(text(detail.join("\n")).font(widget::FONT).size(13).color(warn))
                .padding([6, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    border: iced::Border { color: warn, width: 1.0, radius: 4.0.into() },
                    ..Default::default()
                }),
        );
    }
    let styled = |label: &'a str, answer: bool, color: Color| {
        button(text(label).font(widget::FONT).size(13)).padding([5, 14]).on_press(Message::ConfirmAnswer(answer)).style(
            move |_, status| button::Style {
                background: Some(Background::Color(Color {
                    a: if matches!(status, button::Status::Hovered) { 0.35 } else { 0.18 },
                    ..color
                })),
                text_color: fg,
                border: iced::Border { color, width: 1.0, radius: 4.0.into() },
                ..Default::default()
            },
        )
    };
    content =
        content.push(text("J = ausführen · N, Enter oder Esc = abbrechen").font(widget::FONT).size(11).color(muted));
    content = content.push(
        row![
            iced::widget::Space::new().width(Length::Fill),
            styled("Abbrechen", false, muted),
            styled("Ausführen", true, warn)
        ]
        .spacing(10),
    );
    let panel = container(content).padding(16).width(480).style(sshpanel::panel_style(theme));
    sshpanel::overlay(panel.into(), Message::ConfirmAnswer(false))
}

/// Enter in der Suche: nach oben, mit Shift nach unten. F3 ebenso.
fn search_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(named), modifiers, .. }) = event
    else {
        return None;
    };
    match named {
        Named::Enter | Named::F3 => Some(Message::SearchStep { up: !modifiers.shift() }),
        _ => None,
    }
}

/// Pfeiltasten in der Befehlspalette (Enter erledigt das Suchfeld).
fn palette_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(named), .. }) = event else {
        return None;
    };
    match named {
        Named::ArrowUp => Some(Message::PaletteMove(-1)),
        Named::ArrowDown => Some(Message::PaletteMove(1)),
        Named::PageUp => Some(Message::PaletteMove(-8)),
        Named::PageDown => Some(Message::PaletteMove(8)),
        _ => None,
    }
}

fn picker_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(named), .. }) => match named {
            Named::ArrowUp => Some(Message::PickerMove(-1)),
            Named::ArrowDown => Some(Message::PickerMove(1)),
            Named::PageUp => Some(Message::PickerMove(-8)),
            Named::PageDown => Some(Message::PickerMove(8)),
            _ => None,
        },
        _ => None,
    }
}

/// Kanal für Ereignisse aller Terminal-Sitzungen.
fn pty_events() -> impl futures::Stream<Item = Message> {
    iced::stream::channel(256, async |mut output| {
        let (sender, mut receiver) = mpsc::unbounded();
        let _ = output.send(Message::PtyReady(sender)).await;
        while let Some((id, event)) = receiver.next().await {
            if output.send(Message::Pty(id, Arc::new(event))).await.is_err() {
                break;
            }
        }
    })
}

/// Bereinigt Titel von Programmen: keine Steuer- und Bildzeichen,
/// begrenzte Länge (sonst blähen z. B. Emoji-Symbole die Tab-Leiste auf).
fn clean_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| !c.is_control())
        .filter(|c| !matches!(*c as u32, 0x2300..=0x23ff | 0x2600..=0x27bf | 0xfe00..=0xfe0f | 0x1f000..=0x1faff))
        .collect();
    let shortened: String = cleaned.trim().chars().take(80).collect();
    if shortened.is_empty() { "Shell".to_string() } else { shortened }
}

/// Für die Shell sicher in einfache Anführungszeichen gesetzt.
fn shell_quote(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c)) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Text der Meldung für einen fertigen Befehl: (Titel, Text, Symbol).
fn command_message(command: &str, exit: i32, duration: Duration) -> (String, String, &'static str) {
    let short: String = command.chars().take(60).collect();
    let secs = duration.as_secs();
    let time = if secs < 60 { format!("{secs} s") } else { format!("{} min {} s", secs / 60, secs % 60) };
    if exit == 0 {
        (format!("✓ Fertig nach {time}"), short, "dialog-information")
    } else {
        (format!("✗ Fehler {exit} nach {time}"), short, "dialog-error")
    }
}

/// Desktop-Benachrichtigung über notify-send (KDE, GNOME ...), falls vorhanden.
fn send_notification(title: &str, body: &str, icon: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["--app-name=Damast", "--icon", icon, title, body])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

// --- KI ------------------------------------------------------------------------------------

/// Was an die KI gehen soll
enum AiSource {
    /// Strg+Shift+A: Markierung, "#"-Zeile, markierter oder letzter Befehl
    Auto,
    /// Ein bestimmter Befehlsblock
    Block(u64),
    /// "# Beschreibung" in der Eingabezeile
    Command,
}

impl App {
    fn ai_settings(&self) -> Result<ai::Settings, String> {
        match ai::Provider::from_config(&self.config.ai_provider)? {
            Some(provider) => Ok(ai::Settings::new(provider, &self.config.ai_model, &self.config.ai_url)),
            None => Err("Die KI ist ausgeschaltet (ai_provider = \"off\" in der config.toml).".to_string()),
        }
    }

    fn ai_context(&self, id: u64) -> ai::Context {
        let shell = self
            .terminals
            .get(&id)
            .and_then(|t| t.shell().kind)
            .map(|kind| format!("{kind:?}").to_lowercase())
            .unwrap_or_default();
        ai::Context { shell, os: ai::system_name(), remote: self.ssh_active.contains_key(&id) }
    }

    /// Leiste mit einer Meldung (ohne Anfrage) zeigen.
    fn ai_message(&mut self, terminal: u64, title: &str, state: aiview::State) {
        let settings = self
            .ai_settings()
            .unwrap_or_else(|_| ai::Settings::new(ai::Provider::Ollama, &self.config.ai_model, &self.config.ai_url));
        self.ai = Some(aiview::Bar { terminal, request: 0, title: title.to_string(), settings, prompt: None, state });
    }

    /// Anfrage zusammenstellen und (nach Vorschau) senden.
    fn ai_start(&mut self, id: u64, source: AiSource) -> Task<Message> {
        let Some(terminal) = self.terminals.get(&id) else { return Task::none() };
        let settings = match self.ai_settings() {
            Ok(settings) => settings,
            Err(err) => {
                self.ai_message(id, "KI", aiview::State::Error(err));
                return Task::none();
            }
        };
        // Gesperrte SSH-Gruppen: aus dieser Sitzung geht nichts raus
        let (_, group) = self.host_context(id);
        if let Some(group) = group
            && self.config.ai_blocked_groups.iter().any(|g| g.eq_ignore_ascii_case(&group))
        {
            self.ai_message(
                id,
                "KI gesperrt",
                aiview::State::Error(format!(
                    "In der SSH-Gruppe „{group}“ ist die KI gesperrt (ai_blocked_groups), es wird nichts gesendet."
                )),
            );
            return Task::none();
        }

        let ctx = self.ai_context(id);
        let max_lines = self.config.ai_max_lines;
        let typed = terminal.typed_command();
        let description = typed.trim().strip_prefix('#').map(|d| d.trim().to_string()).filter(|d| !d.is_empty());

        let block_prompt = |terminal: &Terminal, prompt: u64| -> Option<ai::Prompt> {
            let command = terminal.block_command(prompt)?;
            let exit = terminal.shell().blocks.get(&prompt).and_then(|b| b.exit);
            let output = terminal.block_output(prompt).unwrap_or_default();
            Some(ai::block_prompt(&command, exit, &output, max_lines, &ctx))
        };
        let (prompt, selection) = match source {
            AiSource::Command => match description {
                Some(d) => (Some(ai::command_prompt(&d, &ctx)), false),
                None => (None, false),
            },
            AiSource::Block(prompt) => (block_prompt(terminal, prompt), false),
            AiSource::Auto => {
                if let Some(selection) = terminal.selection_text() {
                    (Some(ai::selection_prompt(&selection, max_lines, &ctx)), true)
                } else if let Some(d) = description {
                    (Some(ai::command_prompt(&d, &ctx)), false)
                } else {
                    // Markierter Befehl, sonst der zuletzt beendete
                    let block = terminal.selected_block().or_else(|| {
                        let shell = terminal.shell();
                        shell.blocks.iter().filter(|(_, b)| b.exit.is_some() && b.command.is_some()).map(|(id, _)| *id).max()
                    });
                    (block.and_then(|b| block_prompt(terminal, b)), false)
                }
            }
        };
        let Some(prompt) = prompt else {
            self.ai_message(
                id,
                "KI",
                aiview::State::Error(
                    "Nichts zum Senden: Text markieren, einen Befehl auswählen (Klick in den linken Rand) \
                     oder „# Beschreibung“ tippen und Strg+Enter."
                        .to_string(),
                ),
            );
            return Task::none();
        };

        let preview = match self.config.ai_preview.as_str() {
            "always" => true,
            "never" => false,
            _ => !self.ai_previewed.iter().any(|p| p == settings.provider.id()),
        };
        let title = aiview::title(prompt.kind, selection).to_string();
        self.ai = Some(aiview::Bar {
            terminal: id,
            request: 0,
            title,
            settings,
            prompt: Some(prompt),
            state: if preview { aiview::State::Preview } else { aiview::State::Waiting },
        });
        if preview { Task::none() } else { self.ai_send() }
    }

    /// Anfrage der Leiste abschicken (im Hintergrund).
    fn ai_send(&mut self) -> Task<Message> {
        self.ai_requests += 1;
        let request = self.ai_requests;
        let Some(bar) = self.ai.as_mut() else { return Task::none() };
        let Some(prompt) = bar.prompt.clone() else { return Task::none() };
        bar.request = request;
        bar.state = aiview::State::Waiting;
        let settings = bar.settings.clone();
        debug_log!("KI-Anfrage {request} an {} ({})", settings.provider.label(), settings.model);
        Task::perform(
            async move {
                let (tx, rx) = futures::channel::oneshot::channel();
                // Eigener Thread: Schlüsselbund (D-Bus) und HTTP blockieren
                std::thread::spawn(move || {
                    let _ = tx.send(ai::ask(&settings, &prompt));
                });
                rx.await.unwrap_or_else(|_| Err(ai::Failure::Other("Anfrage abgebrochen".to_string())))
            },
            move |result| Message::AiResult(request, result),
        )
    }

    fn ai_need_key(&mut self, reason: Option<String>) -> Task<Message> {
        if let Some(bar) = self.ai.as_mut() {
            bar.state = aiview::State::NeedKey { reason, input: String::new(), saving: false };
        }
        iced::widget::operation::focus(aiview::KEY_INPUT)
    }

    fn update_ai(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AiExplain(id, prompt) => return self.ai_start(id, AiSource::Block(prompt)),
            Message::AiSend => {
                if let Some(bar) = &self.ai
                    && matches!(bar.state, aiview::State::Preview)
                {
                    let id = bar.settings.provider.id().to_string();
                    if !self.ai_previewed.contains(&id) {
                        self.ai_previewed.push(id);
                        aiview::save_previewed(&shell::state_dir(), &self.ai_previewed);
                    }
                    return self.ai_send();
                }
            }
            Message::AiResult(request, result) => {
                let Some(bar) = self.ai.as_mut().filter(|b| b.request == request) else { return Task::none() };
                match result {
                    Ok(answer) => {
                        let command = bar.prompt.as_ref().is_some_and(|p| p.kind == ai::Kind::Command);
                        bar.state = if command {
                            aiview::State::Command(ai::clean_command(&answer))
                        } else {
                            aiview::State::Answer(answer)
                        };
                    }
                    Err(ai::Failure::NoKey) => return self.ai_need_key(None),
                    Err(ai::Failure::BadKey(reason)) => return self.ai_need_key(Some(reason)),
                    Err(ai::Failure::Other(err)) => bar.state = aiview::State::Error(err),
                }
            }
            Message::AiKeyInput(value) => {
                if let Some(aiview::Bar { state: aiview::State::NeedKey { input, .. }, .. }) = self.ai.as_mut() {
                    *input = value;
                }
            }
            Message::AiKeySave => {
                self.ai_requests += 1;
                let request = self.ai_requests;
                let Some(bar) = self.ai.as_mut() else { return Task::none() };
                let aiview::State::NeedKey { input, saving, .. } = &mut bar.state else { return Task::none() };
                let key = input.trim().to_string();
                if key.is_empty() || *saving {
                    return Task::none();
                }
                *saving = true;
                bar.request = request;
                let provider = bar.settings.provider;
                return Task::perform(
                    async move {
                        let (tx, rx) = futures::channel::oneshot::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(ai::store_key(provider, &key));
                        });
                        rx.await.unwrap_or_else(|_| Err("abgebrochen".to_string()))
                    },
                    move |result| Message::AiKeySaved(request, result),
                );
            }
            Message::AiKeySaved(request, result) => {
                let Some(bar) = self.ai.as_mut().filter(|b| b.request == request) else { return Task::none() };
                match result {
                    // Wartende Anfrage gleich abschicken
                    Ok(()) if bar.prompt.is_some() => return self.ai_send(),
                    Ok(()) => {
                        bar.state = aiview::State::Info(format!(
                            "Schlüssel für {} in KWallet gespeichert.",
                            bar.settings.provider.label()
                        ))
                    }
                    Err(err) => bar.state = aiview::State::Error(err),
                }
            }
            Message::AiAccept => {
                if let Some(bar) = self.ai.take() {
                    if let aiview::State::Command(command) = &bar.state
                        && !command.starts_with('#')
                        && let Some(terminal) = self.terminals.get(&bar.terminal)
                    {
                        // Ans Zeilenende, Zeile leeren, Befehl einfügen. Enter drückt der Benutzer.
                        // Getippt statt eingefügt (sonst markiert bash den Text als Einfügung)
                        let mut bytes = b"\x05\x15".to_vec();
                        bytes.extend_from_slice(command.as_bytes());
                        terminal.input(bytes);
                    } else {
                        self.ai = Some(bar);
                    }
                }
            }
            Message::AiCopy => {
                if let Some(aiview::Bar { state: aiview::State::Answer(answer), .. }) = &self.ai {
                    return iced::clipboard::write(answer.clone());
                }
            }
            Message::AiClose => self.ai = None,
            Message::AiSetKey => {
                let id = self.tabs.get(self.active).and_then(|t| t.focused_terminal()).unwrap_or(0);
                let keep = self.ai.as_ref().and_then(|b| b.prompt.clone());
                match self.ai_settings() {
                    Ok(settings) if !settings.provider.needs_key() => {
                        self.ai_message(id, "KI", aiview::State::Info("Ollama braucht keinen Schlüssel.".to_string()));
                    }
                    Ok(settings) => {
                        self.ai = Some(aiview::Bar {
                            terminal: id,
                            request: 0,
                            title: "Schlüssel hinterlegen".to_string(),
                            settings,
                            prompt: keep,
                            state: aiview::State::Preview,
                        });
                        return self.ai_need_key(None);
                    }
                    Err(err) => self.ai_message(id, "KI", aiview::State::Error(err)),
                }
            }
            Message::AiDeleteKey => {
                let id = self.tabs.get(self.active).and_then(|t| t.focused_terminal()).unwrap_or(0);
                match self.ai_settings() {
                    Ok(settings) => {
                        let provider = settings.provider;
                        self.ai_message(id, "Schlüssel löschen", aiview::State::Waiting);
                        return Task::perform(
                            async move {
                                let (tx, rx) = futures::channel::oneshot::channel();
                                std::thread::spawn(move || {
                                    let _ = tx.send(ai::delete_key(provider));
                                });
                                rx.await.unwrap_or_else(|_| Err("abgebrochen".to_string()))
                            },
                            Message::AiKeyDeleted,
                        );
                    }
                    Err(err) => self.ai_message(id, "KI", aiview::State::Error(err)),
                }
            }
            Message::AiKeyDeleted(result) => {
                if let Some(bar) = self.ai.as_mut() {
                    bar.state = match result {
                        Ok(()) => aiview::State::Info(format!(
                            "Schlüssel für {} aus KWallet gelöscht.",
                            bar.settings.provider.label()
                        )),
                        Err(err) => aiview::State::Error(err),
                    };
                }
            }
            _ => {}
        }
        Task::none()
    }
}

/// Enter in der KI-Leiste: Vorschau senden bzw. Befehl übernehmen.
fn ai_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            ..
        }) => Some(Message::AiSend),
        _ => None,
    }
}

fn ai_command_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            ..
        }) => Some(Message::AiAccept),
        _ => None,
    }
}
