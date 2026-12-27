//! Damast – a terminal that combines the best of many terminals.

#[macro_use]
mod i18n;
mod about;
mod ai;
mod aiview;
mod blocks;
mod config;
mod dropdown;
mod emoji;
mod graphics;
mod highlight;
mod history;
mod hooks;
mod input;
mod install;
mod palette;
mod picker;
mod process;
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

/// Diagnostic output on stderr when DAMAST_DEBUG is set.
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
/// Width of the divider between panes
const SPLIT_WIDTH: f32 = widget::SPLIT_GAP;

fn main() -> iced::Result {
    // Language first, so that every text (including --help) uses it
    i18n::set(&config::load().map(|c| c.language).unwrap_or_default());
    i18n::ensure_lang();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // Show images: runs without a window
    if args.first().is_some_and(|a| a == "show") {
        std::process::exit(show::run(&args[1..]));
    }
    // Set up or remove for the user (program, icon, menu entry)
    if args.first().is_some_and(|a| a == "install") {
        std::process::exit(install::install());
    }
    if args.first().is_some_and(|a| a == "uninstall") {
        std::process::exit(install::uninstall());
    }
    // Release build on macOS: Damast.app into a folder (not in --help)
    if args.first().is_some_and(|a| a == "make-app") {
        std::process::exit(install::make_app(args.get(1).map(String::as_str).unwrap_or(".")));
    }
    if has("--version") || has("-V") {
        println!("Damast {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--help") || has("-h") {
        let version = env!("CARGO_PKG_VERSION");
        if i18n::de() {
            println!(
                "Damast {version}\n\n  damast               normales Fenster\n  damast --dropdown    Drop-down-Instanz starten\n  \
                 damast --toggle      Drop-down ein-/ausblenden (startet es bei Bedarf)\n  damast --dropdown --hidden\n                       \
                 Drop-down unsichtbar starten (Autostart)\n  damast --workdir ORDNER\n                       in einem Ordner starten\n  damast show BILD     Bild im Terminal anzeigen\n  \
                 damast install       Programm, Icon und Startmenü-Eintrag einrichten\n  \
                 damast uninstall     wieder entfernen\n\n  Lizenz: {}   {}",
                about::LICENSE,
                about::REPOSITORY
            );
        } else {
            println!(
                "Damast {version}\n\n  damast               normal window\n  damast --dropdown    start the drop-down instance\n  \
                 damast --toggle      show/hide the drop-down (starts it if needed)\n  damast --dropdown --hidden\n                       \
                 start the drop-down hidden (autostart)\n  damast --workdir DIR start in a folder\n  damast show IMAGE    show an image in the terminal\n  \
                 damast install       set up program, icon and menu entry\n  \
                 damast uninstall     remove them again\n\n  License: {}   {}",
                about::LICENSE,
                about::REPOSITORY
            );
        }
        return Ok(());
    }
    // Control the drop-down: if it is running it gets the command, otherwise it is started
    if has("--toggle") {
        if !dropdown::send("toggle")
            && let Err(err) = dropdown::spawn_instance(false)
        {
            eprintln!(
                "damast: {}",
                trf!("Could not start the drop-down: {err}", "Drop-down konnte nicht gestartet werden: {err}")
            );
        }
        return Ok(());
    }
    let mode = if has("--dropdown") { dropdown::Mode::Dropdown } else { dropdown::Mode::Normal };
    let hidden = mode == dropdown::Mode::Dropdown && has("--hidden");
    if mode == dropdown::Mode::Dropdown && dropdown::send(if hidden { "noop" } else { "show" }) {
        // Already running
        return Ok(());
    }

    // Set TERM and COLORTERM for the shell (before other threads start)
    alacritty_terminal::tty::setup_env();

    config::ensure_exists();
    hooks::ensure_exists();
    shell::install_scripts();
    let (config, error) = match config::load() {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err)),
    };
    // On Wayland the window does not learn how large the screen is: ask KDE
    let screen = if mode == dropdown::Mode::Dropdown { dropdown::primary_screen() } else { None };
    debug_log!("primary screen according to KDE: {screen:?}");
    let start_dir = if mode == dropdown::Mode::Normal { start_dir(&args) } else { None };
    debug_log!("start folder: {start_dir:?}");

    iced::daemon(
        move || {
            let mut app = App::new(config.clone(), error.clone(), mode);
            app.screen = screen;
            app.start_dir = start_dir.clone();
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
    /// The event channel is ready, now the first shell can start.
    PtyReady(UnboundedSender<PtyEvent>),
    /// Message from a shell (session ID, message)
    Pty(u64, Arc<Notice>),
    WindowFocus(bool),
    /// Keyboard input for a session (goes to all panes of the tab with sync)
    Input(u64, Vec<u8>),
    Paste(u64, String),
    Action(Action),
    FocusTerminal(u64),
    PaneResized(pane_grid::ResizeEvent),
    NewTab,
    CloseTab(usize),
    TabPressed(usize),
    TabHovered(Option<usize>),
    /// Mouse position inside a tab (x from its left edge)
    TabPointer(usize, f32),
    /// Mouse position in the window while dragging a tab or renaming
    PointerMoved(iced::Point),
    PointerPressed,
    TabBarScroll(mouse::ScrollDelta),
    WindowResized(Size),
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
    // Command palette
    PaletteFilter(String),
    PaletteMove(i32),
    PaletteHover(usize, bool),
    /// Run: the clicked entry or (None) the selected one
    PaletteRun(Option<usize>),
    PaletteClose,
    // Search
    SearchInput(String),
    SearchToggle(search::Toggle),
    SearchStep {
        up: bool,
    },
    SearchClose,
    // Window and drop-down
    WindowOpened(window::Id),
    WindowClosed(window::Id),
    /// Close button of the window (asks first when something still runs)
    CloseRequested(window::Id),
    MonitorSize(Option<Size>),
    /// Command via the control socket (damast --toggle)
    Remote(String),
    DismissBanner,
    /// Tick for animated images (redraw)
    AnimationTick,
    /// Enter in a session while "before" hooks are active (session, line)
    EnterPressed(u64, String),
    /// Answer to a hook's confirmation
    ConfirmAnswer(bool),
    // SSH window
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
    SshTogglePutty,
    SshColor(Option<String>),
    SshSave,
    SshDelete,
    SshCancelForm,
    /// Tab / Shift+Tab in the form
    SshFocus {
        back: bool,
    },
    // AI
    /// Click on "explain" next to a failed command (session, prompt)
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
    // About
    ShowAbout,
    CloseAbout,
    OpenUrl(String),
}

struct Tab {
    panes: pane_grid::State<u64>,
    focus: pane_grid::Pane,
    /// Name given by the user
    name: Option<String>,
    sync: bool,
    /// Notice about what happened in the background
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

/// Smallest pane a split may create
const MIN_PANE_COLUMNS: usize = 24;
const MIN_PANE_LINES: usize = 5;

struct App {
    sender: Option<UnboundedSender<PtyEvent>>,
    terminals: HashMap<u64, Terminal>,
    /// Titles that programs set via escape sequence
    titles: HashMap<u64, String>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,

    config: Config,
    config_modified: Option<SystemTime>,
    config_error: Option<String>,
    /// Built-in and custom themes
    themes: Vec<Theme>,
    /// Theme shown right now (in the theme picker also the preview)
    theme: Theme,
    font: Font,
    font_size: f32,
    blink_on: bool,
    history: History,
    window_focused: bool,

    hovered_tab: Option<usize>,
    window_width: f32,
    /// Accumulated wheel movement for switching tabs (touchpads send small steps)
    tab_scroll: f32,
    /// Folder Damast was asked to open in ("Open terminal here", --workdir): one tab there,
    /// no session restore, and this window doesn't overwrite the saved session
    start_dir: Option<PathBuf>,
    drag: Option<TabDrag>,
    /// SSH tabs whose connection failed (session -> host): named after the host, red ✗
    ssh_failed: HashMap<u64, String>,
    tab_pointer: Option<(usize, f32)>,
    pointer: Option<iced::Point>,
    renaming: Option<(usize, String)>,
    picker: Option<Picker>,
    palette: Option<palette::Palette>,
    search: Option<search::Search>,
    /// Last closed search (text and switches stay for next time)
    last_search: Option<search::Search>,
    ssh_panel: Option<sshpanel::Panel>,
    ssh_meta: ssh::Meta,
    /// Sessions currently running ssh: session -> host
    ssh_active: HashMap<u64, String>,
    /// Panes opened from the SSH window (only the connection, no shell)
    managed_ssh: HashSet<u64>,
    /// Command typed as soon as the shell is ready (restored ssh)
    pending_input: HashMap<u64, String>,
    /// Last saved session (only rewrite on changes)
    session_text: String,
    /// Last desktop notification per session (against notification floods)
    last_notified: HashMap<u64, std::time::Instant>,
    error: Option<String>,

    mode: dropdown::Mode,
    /// Open window (in drop-down mode possibly none)
    window: Option<window::Id>,
    opened_at: std::time::Instant,
    /// Size of the screen the window is on
    monitor: Option<Size>,
    /// Notice below the tab bar (e.g. after the KDE setup)
    banner: Option<String>,
    /// Primary screen according to KDE (for the drop-down)
    screen: Option<dropdown::Screen>,
    /// Second tick (counting)
    ticks: u64,

    hooks: hooks::Hooks,
    hooks_error: Option<String>,
    /// SSH hooks already fired for: session -> host
    ssh_hooked: HashMap<u64, String>,
    /// Last known folder per session (for "cd" hooks)
    last_dirs: HashMap<u64, PathBuf>,
    /// Tab color from a hook: session -> (color name, trigger)
    hook_colors: HashMap<u64, (String, hooks::Trigger)>,
    /// Output last seen (for typing after the SSH login)
    last_output: HashMap<u64, std::time::Instant>,
    /// Text an SSH hook should type as soon as the login is done
    hook_typing: HashMap<u64, (String, std::time::Instant)>,
    /// Open confirmation of a "before" hook
    confirm: Option<PendingConfirm>,
    /// AI bar
    ai: Option<aiview::Bar>,
    /// Counter for AI requests
    ai_requests: u64,
    /// Providers whose preview was already confirmed
    ai_previewed: Vec<String>,
    /// "About Damast" is open
    about: bool,
}

/// A tab being dragged with the mouse
struct TabDrag {
    index: usize,
    /// Where the tab was grabbed, from its left edge
    grab: f32,
    /// Left edge of the tab in strip coordinates
    left: f32,
    /// Scroll offset of the strip when the drag started (it doesn't scroll while dragging)
    offset: f32,
    /// Moved far enough to count as dragging (a click doesn't)
    moved: bool,
}

struct PendingConfirm {
    text: String,
    action: ConfirmAction,
}

enum ConfirmAction {
    /// "before" hook: Enter goes through on yes
    Hook { terminal: u64, hooks: Vec<usize>, context: hooks::Context },
    /// Window close button while something still runs
    CloseWindow(window::Id),
}

/// Font names must be valid for the whole runtime.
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
            window_width: initial_window_size().width,
            tab_scroll: 0.0,
            start_dir: None,
            drag: None,
            ssh_failed: HashMap::new(),
            tab_pointer: None,
            pointer: None,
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
            about: false,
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

    // --- Config and themes -------------------------------------------------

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

    /// Built-in themes plus files from ~/.config/damast/themes
    /// (the same name replaces a built-in theme).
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

    /// Shows a theme (without saving).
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
                i18n::set(&new.language);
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

    // --- Window --------------------------------------------------------------

    fn is_dropdown(&self) -> bool {
        self.mode == dropdown::Mode::Dropdown
    }

    /// Size of the drop-down from the config (share of the screen).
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
        let size = if dropdown { self.dropdown_size() } else { initial_window_size() };
        let settings_width = size.width;
        let settings = window::Settings {
            size,
            min_size: Some(Size::new(360.0, 200.0)),
            exit_on_close_request: false,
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
        debug_log!("open window: {:?}, drop-down: {dropdown}", settings.size);
        let (id, open) = window::open(settings);
        self.window_width = settings_width;
        self.window = Some(id);
        self.opened_at = std::time::Instant::now();
        open.map(Message::WindowOpened)
    }

    /// Show or hide the drop-down. Open but in the background: bring it to the front.
    fn toggle_window(&mut self, show_only: bool) -> Task<Message> {
        match self.window {
            None => self.open_window(),
            // Always hide: on Wayland a window must not bring itself to the front,
            // a drop-down without focus would otherwise "stick"
            Some(id) if !show_only => window::close(id),
            Some(id) => window::gain_focus(id),
        }
    }

    fn session_file(&self) -> &'static str {
        if self.is_dropdown() { "session-dropdown.json" } else { "session.json" }
    }

    // --- Command palette -----------------------------------------------------

    fn palette_entries(&self) -> Vec<palette::Entry> {
        use palette::{Command, Entry};
        let action = |label: &str, keywords: &'static str, action: Action| {
            Entry::new(label, shortcuts::label(action), keywords, Command::Action(action))
        };
        let mut entries = vec![
            action(tr!("New tab", "Neuer Tab"), "new tab open neuer", Action::NewTab),
            action(
                tr!("Split side by side", "Teilen nebeneinander"),
                "split vertical right side teilen",
                Action::SplitSideBySide,
            ),
            action(
                tr!("Split stacked", "Teilen untereinander"),
                "split horizontal down stacked teilen",
                Action::SplitStacked,
            ),
            action(tr!("Close pane", "Bereich schließen"), "close pane tab exit schließen", Action::ClosePane),
            action(
                tr!("Sync on/off (type into all panes at once)", "Sync ein/aus (alle Bereiche gleichzeitig tippen)"),
                "sync broadcast input",
                Action::ToggleSync,
            ),
            action(tr!("Search …", "Suchen …"), "search find grep suchen", Action::Search),
            action(tr!("Choose theme …", "Theme wählen …"), "theme colors farben color scheme", Action::ThemePicker),
            action(
                tr!("SSH connections …", "SSH-Verbindungen …"),
                "ssh server host remote connect",
                Action::SshManager,
            ),
            Entry::new(
                tr!("Rename tab", "Tab umbenennen"),
                tr!("Double-click", "Doppelklick"),
                "rename tab name umbenennen",
                Command::RenameTab,
            ),
            action(
                tr!("Copy (selection or the command's output)", "Kopieren (Markierung oder Ausgabe des Befehls)"),
                "copy clipboard kopieren",
                Action::Copy,
            ),
            action(tr!("Copy command", "Befehl kopieren"), "copy command kopieren", Action::CopyCommand),
            action(tr!("Paste", "Einfügen"), "paste clipboard einfügen", Action::Paste),
            action(tr!("Previous command", "Vorheriger Befehl"), "previous command block jump", Action::PrevBlock),
            action(tr!("Next command", "Nächster Befehl"), "next command block jump", Action::NextBlock),
            action(tr!("Next tab", "Nächster Tab"), "next tab", Action::NextTab),
            action(tr!("Previous tab", "Vorheriger Tab"), "previous tab", Action::PrevTab),
            action(tr!("Bigger font", "Schrift größer"), "zoom in font bigger schrift", Action::ZoomIn),
            action(tr!("Smaller font", "Schrift kleiner"), "zoom out font smaller schrift", Action::ZoomOut),
            action(
                tr!("Default font size", "Schrift Standardgröße"),
                "zoom reset font default schrift",
                Action::ZoomReset,
            ),
            Entry::new(
                tr!("Open settings (config.toml)", "Einstellungen öffnen (config.toml)"),
                "",
                "config settings preferences einstellungen",
                Command::OpenConfig,
            ),
            Entry::new(
                tr!("Edit hooks (hooks.toml)", "Hooks bearbeiten (hooks.toml)"),
                "",
                "hooks automation trigger push",
                Command::EditHooks,
            ),
            action(
                tr!("AI: explain / summarize", "KI: erklären / zusammenfassen"),
                "ai ki explain summarize llm erklären",
                Action::Ai,
            ),
            Entry::new(
                tr!("AI: command from “# description”", "KI: Befehl aus „# Beschreibung“"),
                shortcuts::label(Action::AiCommand),
                "ai ki command generate befehl",
                Command::Action(Action::AiCommand),
            ),
            Entry::new(
                tr!("AI: set API key", "KI: API-Schlüssel hinterlegen"),
                "",
                "ai ki key token api schlüssel kwallet",
                Command::AiSetKey,
            ),
            Entry::new(
                tr!("AI: delete API key", "KI: API-Schlüssel löschen"),
                "",
                "ai ki key token delete remove schlüssel",
                Command::AiDeleteKey,
            ),
        ];
        entries.push(Entry::new(
            tr!("About Damast", "Über Damast"),
            "",
            "about info version license lizenz über",
            Command::About,
        ));
        entries.push(Entry::new(
            tr!("Report a bug", "Fehler melden"),
            "",
            "bug report issue github feedback fehler problem melden",
            Command::ReportBug,
        ));
        // Language: the current setting is marked
        let current_language = self.config.language.as_str();
        for (value, label) in [
            ("auto", tr!("Language: automatic (system language)", "Sprache: automatisch (Systemsprache)")),
            ("en", "Language: English"),
            ("de", "Sprache: Deutsch"),
        ] {
            let hint = if current_language == value || (value == "auto" && !matches!(current_language, "en" | "de")) {
                tr!("active", "aktiv")
            } else {
                ""
            };
            entries.push(Entry::new(label, hint, "language sprache english deutsch german", Command::Language(value)));
        }
        for (style, description) in [
            ("damast", "Powerline"),
            ("minimal", tr!("folder only", "nur Ordner")),
            ("arrow", tr!("arrow", "Pfeil")),
            ("classic", tr!("user@host:path$", "user@host:pfad$")),
            ("twoline", tr!("two lines", "zweizeilig")),
            ("none", tr!("the shell's own prompt", "eigener Prompt der Shell")),
        ] {
            let current = if self.config.prompt == style { tr!("active", "aktiv") } else { description };
            entries.push(Entry::new(
                trf!("Prompt style: {style}", "Prompt-Stil: {style}"),
                current,
                "prompt style stil",
                Command::Prompt(style),
            ));
        }
        for (index, tab) in self.tabs.iter().enumerate() {
            let hint = match index {
                0..9 if cfg!(target_os = "macos") => format!("⌘{}", index + 1),
                0..9 => format!("Alt+{}", index + 1),
                _ => String::new(),
            };
            entries.push(Entry::new(
                format!("Tab: {}", self.tab_label(tab)),
                hint,
                "tab switch go",
                Command::Tab(index),
            ));
        }
        // The drop-down needs KDE: on macOS it isn't offered (yet)
        if cfg!(target_os = "linux") {
            if self.is_dropdown() {
                entries.push(Entry::new(
                    tr!("Quit drop-down", "Drop-down beenden"),
                    "",
                    "dropdown quit exit quake beenden",
                    Command::DropdownQuit,
                ));
            } else {
                entries.push(Entry::new(
                    tr!("Open drop-down", "Drop-down öffnen"),
                    "",
                    "dropdown quake yakuake guake öffnen",
                    Command::DropdownOpen,
                ));
            }
            entries.push(Entry::new(
                tr!("Set up drop-down in KDE (key, position)", "Drop-down in KDE einrichten (Taste, Position)"),
                "",
                "dropdown kde setup shortcut kwin quake einrichten",
                Command::DropdownSetup,
            ));
            let autostart = if dropdown::autostart_enabled() { tr!("on", "an") } else { tr!("off", "aus") };
            entries.push(Entry::new(
                tr!("Start drop-down at login", "Drop-down beim Anmelden starten"),
                autostart,
                "dropdown autostart login boot anmelden",
                Command::DropdownAutostart,
            ));
        }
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
                open_with_system(config::path(), true);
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
                    self.banner = Some(trf!(
                        "Could not start the drop-down: {err}",
                        "Drop-down konnte nicht gestartet werden: {err}"
                    ));
                }
                Task::none()
            }
            Command::DropdownQuit => iced::exit(),
            Command::Language(language) => {
                self.config.language = language.to_string();
                i18n::set(language);
                if let Err(err) = config::save_language(language) {
                    self.config_error = Some(err);
                }
                self.config_modified = config::last_modified();
                Task::none()
            }
            Command::About => self.update(Message::ShowAbout),
            Command::ReportBug => {
                let shell = std::path::Path::new(&self.config.shell)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.update(Message::OpenUrl(about::bug_report_url(&shell)))
            }
            Command::AiSetKey => self.update(Message::AiSetKey),
            Command::AiDeleteKey => self.update(Message::AiDeleteKey),
            Command::EditHooks => {
                hooks::ensure_exists();
                open_with_system(hooks::path(), true);
                Task::none()
            }
            Command::DropdownSetup => {
                if let Some(screen) = dropdown::primary_screen() {
                    self.screen = Some(screen);
                }
                // Centered at the top of the primary screen (position in the combined area of all screens)
                let size = self.dropdown_size();
                let (sx, sy, sw) = match self.screen {
                    Some(s) => (s.x, s.y, s.width),
                    None => (0, 0, self.monitor.map(|m| m.width).unwrap_or(1920.0)),
                };
                let x = sx + ((sw - size.width) / 2.0).max(0.0) as i32;
                self.banner = Some(match dropdown::setup_kde((x, sy), (size.width as u32, size.height as u32)) {
                    Ok(message) => message,
                    Err(err) => trf!("Setup failed: {err}", "Einrichtung fehlgeschlagen: {err}"),
                });
                Task::none()
            }
            Command::DropdownAutostart => {
                self.banner = Some(match dropdown::toggle_autostart() {
                    Ok(true) => tr!(
                        "From now on the drop-down starts hidden in the background when you log in.",
                        "Drop-down startet ab jetzt beim Anmelden unsichtbar im Hintergrund."
                    )
                    .into(),
                    Ok(false) => {
                        tr!("The drop-down no longer starts at login.", "Drop-down startet nicht mehr beim Anmelden.")
                            .into()
                    }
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

    // --- Search --------------------------------------------------------------

    fn open_search(&mut self) -> Task<Message> {
        let Some(terminal) = self.focused() else { return Task::none() };
        let id = terminal.id;
        // Selected text (one line) becomes the search text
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

    /// Searches again and shows the current match if `reveal`.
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

    // --- Session -------------------------------------------------------------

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
        // Order of the panes as in session::Node::panes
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
        if !self.config.restore_session || self.tabs.is_empty() || self.start_dir.is_some() {
            return;
        }
        let session = self.capture_session();
        if let Some(text) = session::save(&shell::state_dir(), self.session_file(), &session, &self.session_text) {
            self.session_text = text;
        }
    }

    /// Builds tabs and panes from the saved session. SSH connections are opened again.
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
                    // A pane could not be started: the other one gets the space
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
                        // ssh was typed in a shell: start a shell and run ssh there again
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

    /// SSH host and group of a session.
    fn host_context(&self, id: u64) -> (Option<String>, Option<String>) {
        let host = self.ssh_active.get(&id).cloned();
        let group = host.as_ref().and_then(|h| self.ssh_meta.hosts.get(h)).and_then(|m| m.group.clone());
        (host, group)
    }

    /// Runs matching hooks. Typing and tab color concern the session `id`.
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
                // Type only once the login is done (see send_hook_typing)
                self.hook_typing.insert(id, (text, std::time::Instant::now()));
            } else if let Some(terminal) = self.terminals.get(&id) {
                terminal.input(text.into_bytes());
            }
        }
    }

    /// SSH hooks: fire for new connections, clean up finished ones.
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

    /// Types an SSH hook's text as soon as the login seems done: at least 1.5 s
    /// after the start, no output for 0.4 s, and no password prompt in the line.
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
                // Give up after a minute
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

    /// "cd" hooks: detect folder changes.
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

    /// Name of a session for notifications: tab name, SSH host or title.
    fn session_name(&self, id: u64) -> String {
        if let Some(host) = self.ssh_active.get(&id) {
            return format!("SSH {host}");
        }
        match self.tabs.iter().find(|t| t.pane_of(id).is_some()) {
            Some(tab) => tab.name.clone().or_else(|| self.titles.get(&id).cloned()).unwrap_or_else(|| "Shell".into()),
            None => "Shell".into(),
        }
    }

    /// Focused session in the active tab
    fn focused(&self) -> Option<&Terminal> {
        let id = self.tabs.get(self.active)?.focused_terminal()?;
        self.terminals.get(&id)
    }

    // --- Tabs and panes -----------------------------------------------------

    fn tab_label(&self, tab: &Tab) -> String {
        if let Some(name) = &tab.name {
            return name.clone();
        }
        let focused = tab.focused_terminal();
        // With SSH the tab is named like the host
        if let Some(host) = focused.and_then(|id| self.ssh_active.get(&id).or_else(|| self.ssh_failed.get(&id))) {
            return host.clone();
        }
        focused.and_then(|id| self.titles.get(&id)).cloned().unwrap_or_else(|| "Shell".to_string())
    }

    /// SSH host of a session with its color (accent color if none is chosen).
    fn ssh_info(&self, id: u64) -> Option<(String, Color)> {
        let host = self.ssh_active.get(&id)?;
        let name = self.ssh_meta.hosts.get(host).and_then(|m| m.color.as_deref());
        // A color from a hook beats the color from the SSH window (tab, frame and sign alike)
        let color = self
            .hook_color(id)
            .or_else(|| sshpanel::color_of(name, &self.theme))
            .unwrap_or_else(|| to_iced(self.theme.accent));
        Some((host.clone(), color))
    }

    /// Checks every second in which panes ssh is running (also typed by hand).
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

    /// Folder of the active shell, so that new tabs/panes start there.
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
                self.error =
                    Some(trf!("Could not start the shell: {err}", "Shell konnte nicht gestartet werden: {err}"));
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
        // Tiny panes garble the prompt and look like typing goes nowhere: keep a minimum size
        if let Some(size) = self
            .tabs
            .get(self.active)
            .and_then(Tab::focused_terminal)
            .and_then(|id| self.terminals.get(&id))
            .map(Terminal::size)
        {
            let too_small = match axis {
                Axis::Vertical => size.columns / 2 < MIN_PANE_COLUMNS,
                Axis::Horizontal => size.lines / 2 < MIN_PANE_LINES,
            };
            if too_small {
                self.banner = Some(
                    tr!(
                        "Not enough room for another split here. Close a pane or make the window larger.",
                        "Hier ist kein Platz für eine weitere Teilung. Schließ einen Bereich oder mach das Fenster größer."
                    )
                    .to_string(),
                );
                return None;
            }
        }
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

    // --- SSH window ----------------------------------------------------------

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

        // Write connection details only for hosts Damast manages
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
        // Extra data, carry it over when renaming
        let mut meta = original.as_ref().and_then(|o| self.ssh_meta.hosts.remove(o)).unwrap_or_default();
        meta.group = group;
        meta.color = color;
        self.ssh_meta.hosts.insert(host.alias.clone(), meta);
        ssh::save_meta(&shell::state_dir(), &self.ssh_meta);

        panel.form = None;
        panel.hosts = ssh::load_hosts();
        panel.selected = panel.ordered(&self.ssh_meta).iter().position(|(_, h)| h.alias == host.alias).unwrap_or(0);
    }

    /// Closes the pane of a session; empty tabs disappear,
    /// without tabs the window closes.
    fn close_terminal(&mut self, id: u64) -> Task<Message> {
        self.terminals.remove(&id);
        self.titles.remove(&id);
        self.ssh_failed.remove(&id);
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
                self.ssh_failed.remove(&id);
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
            // The drop-down stays ready in the background, the next time it is shown there is a new tab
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

    /// What still runs in the panes of all tabs ("ssh pve-01", "htop", …).
    fn running_programs(&self) -> Vec<String> {
        self.tabs
            .iter()
            .flat_map(|tab| tab.terminal_ids())
            .filter_map(|id| self.terminals.get(&id).and_then(Terminal::running_program))
            .collect()
    }

    /// All sessions that receive input: with sync all in the tab.
    fn input_targets(&self, id: u64) -> Vec<u64> {
        match self.tabs.iter().find(|t| t.pane_of(id).is_some()) {
            Some(tab) if tab.sync => tab.terminal_ids(),
            _ => vec![id],
        }
    }

    // --- Messages ------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        let before = (self.active, self.tabs.len(), self.window_width as i32);
        let mut task = self.handle_message(message);
        // Keep the active tab visible in the tab bar
        // (not while dragging a tab: the strip would move under the mouse)
        if before != (self.active, self.tabs.len(), self.window_width as i32)
            && self.drag.as_ref().is_none_or(|d| !d.moved)
        {
            let x = tabbar::scroll_offset(self.active, self.tabs.len(), self.window_width);
            task = task.chain(iced::widget::operation::scroll_to(
                tabbar::SCROLL_ID,
                iced::widget::scrollable::AbsoluteOffset { x: Some(x), y: None },
            ));
        }
        // What you can see needs no notice any more
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.badge = None;
        }
        task
    }

    /// Types waiting commands as soon as the shell shows its prompt
    /// (without shell integration after 2 seconds).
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

    /// Sets a notice on the tab of a session if that tab is not visible right now.
    fn mark_tab(&mut self, id: u64, badge: tabbar::Badge) -> bool {
        // Newly started panes draw their prompt, that is no news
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

    /// Desktop notification, at most every 3 seconds per session. Makes the taskbar flash.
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
                    && let Some(dir) = self.start_dir.clone()
                    && let Some(id) = self.spawn_command(Some(dir), None)
                {
                    let (panes, focus) = pane_grid::State::new(id);
                    self.tabs.push(Tab { panes, focus, name: None, sync: false, badge: None });
                    self.active = 0;
                }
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
                debug_log!("screen size according to window: {size:?}");
                if let Some(size) = size {
                    self.monitor = Some(size);
                }
                if self.is_dropdown()
                    && let Some(id) = self.window
                {
                    let target = self.dropdown_size();
                    let monitor = self.monitor.unwrap_or(target);
                    let x = ((monitor.width - target.width) / 2.0).max(0.0);
                    // Position only works on X11; on Wayland the KWin rule sets it
                    return Task::batch([window::resize(id, target), window::move_to(id, iced::Point::new(x, 0.0))]);
                }
            }
            Message::Remote(command) => {
                debug_log!("control command: {command}");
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
                        self.confirm = Some(PendingConfirm {
                            text,
                            action: ConfirmAction::Hook { terminal: id, hooks: matching, context: ctx },
                        });
                    }
                    None => return self.update(Message::Input(id, b"\r".to_vec())),
                }
            }
            Message::ConfirmAnswer(yes) => {
                if let Some(pending) = self.confirm.take()
                    && yes
                {
                    match pending.action {
                        ConfirmAction::Hook { terminal, hooks, context } => {
                            for index in &hooks {
                                self.hooks.run_side_effects(*index, &context);
                            }
                            return self.update(Message::Input(terminal, b"\r".to_vec()));
                        }
                        ConfirmAction::CloseWindow(id) => return window::close(id),
                    }
                }
            }
            Message::CloseRequested(id) => {
                let running = self.running_programs();
                let ask = match self.config.confirm_close.as_str() {
                    "never" => false,
                    "always" => true,
                    _ => !running.is_empty(),
                };
                if !ask || self.is_dropdown() {
                    return window::close(id);
                }
                let text = if running.is_empty() {
                    tr!("Close Damast?", "Damast schließen?").to_string()
                } else {
                    let count = running.len();
                    let mut names: Vec<String> = running.into_iter().take(4).collect();
                    if count > 4 {
                        names.push("…".to_string());
                    }
                    let title = if count == 1 {
                        tr!(
                            "Something is still running in 1 pane. Close anyway?",
                            "In 1 Bereich läuft noch etwas. Trotzdem schließen?"
                        )
                        .to_string()
                    } else {
                        trf!(
                            "Something is still running in {count} panes. Close anyway?",
                            "In {count} Bereichen läuft noch etwas. Trotzdem schließen?"
                        )
                    };
                    format!("{title}\n{}", names.join(", "))
                };
                self.confirm = Some(PendingConfirm { text, action: ConfirmAction::CloseWindow(id) });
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
                let count = self.tabs.len();
                let grab = match self.tab_pointer {
                    Some((i, x)) if i == index => x,
                    _ => tabbar::tab_width(count, self.window_width) / 2.0,
                };
                self.drag = Some(TabDrag {
                    index,
                    grab,
                    left: tabbar::tab_left(index, count, self.window_width),
                    offset: tabbar::scroll_offset(index, count, self.window_width),
                    moved: false,
                });
            }
            Message::TabPointer(index, x) => self.tab_pointer = Some((index, x)),
            Message::TabHovered(hovered) => self.hovered_tab = hovered,
            Message::PointerMoved(position) => {
                self.pointer = Some(position);
                let count = self.tabs.len();
                if let Some(drag) = &mut self.drag {
                    // The tab hangs on the mouse; the others make room once it covers half of them
                    let left = position.x + drag.offset - drag.grab;
                    if !drag.moved && (left - drag.left).abs() < 4.0 {
                        return Task::none();
                    }
                    drag.moved = true;
                    drag.left = left;
                    let target = tabbar::drop_index(left, count, self.window_width);
                    if target != drag.index && drag.index < count {
                        let tab = self.tabs.remove(drag.index);
                        self.tabs.insert(target, tab);
                        drag.index = target;
                        self.active = target;
                    }
                }
            }
            Message::PointerPressed => {
                // A click next to the rename field takes the new name, like in Konsole
                if let Some((index, _)) = &self.renaming {
                    let count = self.tabs.len();
                    let inside = self.pointer.is_none_or(|p| {
                        let left = tabbar::tab_left(*index, count, self.window_width)
                            - tabbar::scroll_offset(self.active, count, self.window_width);
                        p.y < tabbar::BAR_HEIGHT
                            && p.x >= left
                            && p.x <= left + tabbar::tab_width(count, self.window_width)
                    });
                    if !inside {
                        return self.update(Message::RenameSubmit);
                    }
                }
            }
            Message::MouseReleased => {
                // After dragging, bring the strip in line with the active tab again
                if self.drag.take().is_some_and(|d| d.moved) {
                    let x = tabbar::scroll_offset(self.active, self.tabs.len(), self.window_width);
                    return iced::widget::operation::scroll_to(
                        tabbar::SCROLL_ID,
                        iced::widget::scrollable::AbsoluteOffset { x: Some(x), y: None },
                    );
                }
            }
            Message::WindowResized(size) => self.window_width = size.width,
            Message::TabBarScroll(delta) => {
                let step = match delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        if y != 0.0 {
                            y
                        } else {
                            x
                        }
                    }
                    mouse::ScrollDelta::Pixels { x, y } => (if y != 0.0 { y } else { x }) / 40.0,
                };
                self.tab_scroll += step;
                if self.tab_scroll.abs() >= 1.0 && self.tabs.len() > 1 {
                    let n = self.tabs.len() as i64;
                    let dir = if self.tab_scroll > 0.0 { -1 } else { 1 };
                    self.tab_scroll = 0.0;
                    let next = (self.active as i64 + dir).rem_euclid(n) as usize;
                    self.select_tab(next);
                }
            }
            Message::StartRename(index) => {
                self.drag = None;
                self.pointer = None;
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
                    // Empty name = automatic title again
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
            Message::ShowAbout => {
                self.palette = None;
                self.about = true;
            }
            Message::CloseAbout => self.about = false,
            Message::OpenUrl(url) => {
                open_with_system(url, false);
            }
            Message::Escape => {
                self.about = false;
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
                // New output shifts the matches, so search again
                self.search_update(true);
                self.send_pending_input();
                self.save_session();
                // Drop images that fell out of the history from memory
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
            Message::SshTogglePutty => {
                if let Some(form) = self.ssh_panel.as_mut().and_then(|p| p.form.as_mut()) {
                    form.putty_open = !form.putty_open;
                }
            }
            Message::SshKey(label) => {
                if let Some(form) = self.ssh_panel.as_mut().and_then(|p| p.form.as_mut()) {
                    form.identity = if label == sshpanel::no_key_label() {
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
                // The selection stays on the same theme, even if it moves in the list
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
            // With a key the terminal widget does this itself, here they come from the palette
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
                    // Pressing again closes the bar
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
            Notice::SshFailed { host } => {
                self.ssh_failed.insert(id, host.clone());
                Task::none()
            }
            Notice::CommandStarted { command } => {
                let dir = self.terminals.get(&id).and_then(Terminal::current_dir);
                self.history.add(command, dir.as_deref());
                Task::none()
            }
            Notice::CommandFinished { command, exit, duration } => {
                // Newly installed programs should show up green right away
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
                    let (title, body, icon) =
                        command_message(command.as_deref().unwrap_or(tr!("Command", "Befehl")), *exit, *duration);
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
                    return self.desktop_notify(id, tr!("🔔 Bell", "🔔 Glocke"), &name, "dialog-information");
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
                self.ssh_failed.remove(&id);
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

    // --- View --------------------------------------------------------------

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
                        badge: if t.terminal_ids().iter().any(|id| self.ssh_failed.contains_key(id)) {
                            Some(tabbar::Badge::Failed)
                        } else {
                            t.badge
                        },
                        color: t.focused_terminal().and_then(|id| self.hook_color(id)),
                        ssh: t.focused_terminal().and_then(|id| self.ssh_info(id)).map(|(_, color)| color),
                    })
                    .collect(),
                active: self.active,
                hovered: self.hovered_tab,
                renaming: self.renaming.as_ref().map(|(i, v)| (*i, v.as_str())),
                window_width: self.window_width,
                drag: self.drag.as_ref().filter(|d| d.moved).map(|d| (d.index, d.left)),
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
            && !self.ai.as_ref().is_some_and(|b| b.is_modal())
            && !self.about;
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
            // No own background (otherwise a second color layer lies under the terminal)
            pane_grid::Content::new(content).style(|_| container::Style::default())
        })
        .spacing(SPLIT_WIDTH)
        .min_size(120)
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

        // No own background: the panes draw background and dividers themselves,
        // otherwise two color layers would lie on top of each other and the transparency would be uneven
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
            let closing = matches!(confirm.action, ConfirmAction::CloseWindow(_));
            return stack![main, confirm_view(&confirm.text, closing, &self.theme)].into();
        }
        if self.about {
            return stack![main, about::view(&self.theme)].into();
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
            window::close_requests().map(Message::CloseRequested),
        ];
        if self.is_dropdown() {
            subscriptions.push(Subscription::run(dropdown::listen));
        }
        // Animated images in the visible tab: redraw regularly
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
        if self.drag.is_some() || self.renaming.is_some() {
            subscriptions.push(event::listen_with(pointer_events));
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
        debug_log!("window event: {window_event:?}");
    }
    match event {
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::MouseReleased),
        iced::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
        iced::Event::Window(window::Event::Focused) => Some(Message::WindowFocus(true)),
        iced::Event::Window(window::Event::Unfocused) => Some(Message::WindowFocus(false)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) => Some(Message::Escape),
        _ => None,
    }
}

/// Folder to start in: `--workdir DIR` (also `--working-directory`, `-d`), or the folder Damast
/// was started in when that isn't the home folder (KDE's "Open terminal here" does it this way).
fn start_dir(args: &[String]) -> Option<PathBuf> {
    let explicit = args.iter().enumerate().find_map(|(i, arg)| {
        for flag in ["--workdir", "--working-directory"] {
            if let Some(value) = arg.strip_prefix(flag).and_then(|rest| rest.strip_prefix('=')) {
                return Some(value.to_string());
            }
        }
        matches!(arg.as_str(), "--workdir" | "--working-directory" | "-d").then(|| args.get(i + 1).cloned()).flatten()
    });
    let dir = match explicit {
        Some(dir) => PathBuf::from(dir),
        None => {
            let cwd = std::env::current_dir().ok()?;
            let home = dirs::home_dir()?;
            let same = |a: &std::path::Path, b: &std::path::Path| {
                a == b || std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b)
            };
            if same(&cwd, &home) || cwd == std::path::Path::new("/") {
                return None;
            }
            cwd
        }
    };
    dir.is_dir().then(|| terminal::below_home(dir))
}

/// Mouse position and clicks while a tab is dragged or renamed.
fn pointer_events(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
        iced::Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Message::PointerPressed),
        _ => None,
    }
}

/// Arrow keys in the theme picker (the search field has the focus).
/// Keys in the SSH window (the search field has the focus).
fn ssh_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else { return None };
    match key {
        keyboard::Key::Named(Named::ArrowUp) => Some(Message::SshMove(-1)),
        keyboard::Key::Named(Named::ArrowDown) => Some(Message::SshMove(1)),
        keyboard::Key::Named(Named::PageUp) => Some(Message::SshMove(-8)),
        keyboard::Key::Named(Named::PageDown) => Some(Message::SshMove(8)),
        // command() = Ctrl, on macOS Cmd
        keyboard::Key::Named(Named::Enter) => Some(Message::SshConnect { split: modifiers.command() }),
        keyboard::Key::Character(c) if modifiers.command() && c.as_str() == "n" => Some(Message::SshNew),
        keyboard::Key::Character(c) if modifiers.command() && c.as_str() == "e" => Some(Message::SshEdit),
        _ => None,
    }
}

/// Tab jumps to the next field in the SSH form.
fn ssh_form_keys(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else { return None };
    match key {
        keyboard::Key::Named(keyboard::key::Named::Tab) => Some(Message::SshFocus { back: modifiers.shift() }),
        _ => None,
    }
}

/// Confirmation: J/Y runs, N/Enter/Esc cancels (Enter deliberately means "no").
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

/// Window for the confirmation of a "before" hook.
fn confirm_view<'a>(message: &'a str, closing: bool, theme: &'a Theme) -> Element<'a, Message> {
    use iced::widget::{button, row};
    let fg = to_iced(theme.foreground);
    let warn = to_iced(theme.ansi[1]);
    let muted = to_iced(theme.muted);
    let mut lines = message.lines();
    let title = lines.next().unwrap_or(tr!("Really run this?", "Wirklich ausführen?"));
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
    let (hint, ok) = if closing {
        (
            tr!("Y = close · N, Enter or Esc = cancel", "J = schließen · N, Enter oder Esc = abbrechen"),
            tr!("Close", "Schließen"),
        )
    } else {
        (
            tr!("Y = run · N, Enter or Esc = cancel", "J = ausführen · N, Enter oder Esc = abbrechen"),
            tr!("Run", "Ausführen"),
        )
    };
    content = content.push(text(hint).font(widget::FONT).size(11).color(muted));
    content = content.push(
        row![
            iced::widget::Space::new().width(Length::Fill),
            styled(tr!("Cancel", "Abbrechen"), false, muted),
            styled(ok, true, warn)
        ]
        .spacing(10),
    );
    let panel = container(content).padding(16).width(480).style(sshpanel::panel_style(theme));
    sshpanel::overlay(panel.into(), Message::ConfirmAnswer(false))
}

/// Enter in the search: up, with Shift down. F3 the same.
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

/// Arrow keys in the command palette (the search field handles Enter).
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

/// Channel for events of all terminal sessions.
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

/// Cleans up titles from programs: no control or picture characters,
/// limited length (otherwise e.g. emoji symbols bloat the tab bar).
fn clean_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| !c.is_control())
        .filter(|c| !matches!(*c as u32, 0x2300..=0x23ff | 0x2600..=0x27bf | 0xfe00..=0xfe0f | 0x1f000..=0x1faff))
        .collect();
    let shortened: String = cleaned.trim().chars().take(80).collect();
    if shortened.is_empty() { "Shell".to_string() } else { shortened }
}

/// Safely put in single quotes for the shell.
fn shell_quote(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c)) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Text of the notification for a finished command: (title, text, icon).
fn command_message(command: &str, exit: i32, duration: Duration) -> (String, String, &'static str) {
    let short: String = command.chars().take(60).collect();
    let secs = duration.as_secs();
    let time = if secs < 60 { format!("{secs} s") } else { format!("{} min {} s", secs / 60, secs % 60) };
    if exit == 0 {
        (trf!("✓ Done after {time}", "✓ Fertig nach {time}"), short, "dialog-information")
    } else {
        (trf!("✗ Error {exit} after {time}", "✗ Fehler {exit} nach {time}"), short, "dialog-error")
    }
}

/// Size of a new normal window. DAMAST_WINDOW_SIZE=1400x860 sets it (e.g. for screenshots).
fn initial_window_size() -> Size {
    std::env::var("DAMAST_WINDOW_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.trim().split_once(['x', 'X'])?;
            Some(Size::new(w.trim().parse::<f32>().ok()?.max(360.0), h.trim().parse::<f32>().ok()?.max(200.0)))
        })
        .unwrap_or(Size::new(1000.0, 650.0))
}

/// Desktop notification via notify-send (KDE, GNOME ...), if available.
fn send_notification(title: &str, body: &str, icon: &str) {
    let mut command = if cfg!(target_os = "macos") {
        // Text goes in as arguments, not into the script, so quotes in it can't break anything
        let mut command = std::process::Command::new("osascript");
        command.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            title,
            body,
        ]);
        command
    } else {
        let mut command = std::process::Command::new("notify-send");
        command.args(["--app-name=Damast", "--icon", icon, title, body]);
        command
    };
    let _ = command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

/// Opens a link or file with the system's default program (xdg-open, on macOS open).
/// Text files open in the text editor on macOS.
fn open_with_system(target: impl AsRef<std::ffi::OsStr>, text_file: bool) {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("open");
        if text_file {
            command.arg("-t");
        }
        command
    } else {
        std::process::Command::new("xdg-open")
    };
    let _ = command.arg(target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

// --- AI ------------------------------------------------------------------------------------

/// What should go to the AI
enum AiSource {
    /// Ctrl+Shift+A: selection, "#" line, selected or last command
    Auto,
    /// A specific command block
    Block(u64),
    /// "# description" in the input line
    Command,
}

impl App {
    fn ai_settings(&self) -> Result<ai::Settings, String> {
        match ai::Provider::from_config(&self.config.ai_provider)? {
            Some(provider) => Ok(ai::Settings::new(provider, &self.config.ai_model, &self.config.ai_url)),
            None => Err(tr!(
                "The AI is switched off (ai_provider = \"off\" in config.toml).",
                "Die KI ist ausgeschaltet (ai_provider = \"off\" in der config.toml)."
            )
            .to_string()),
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

    /// Show the bar with a message (without a request).
    fn ai_message(&mut self, terminal: u64, title: &str, state: aiview::State) {
        let settings = self
            .ai_settings()
            .unwrap_or_else(|_| ai::Settings::new(ai::Provider::Ollama, &self.config.ai_model, &self.config.ai_url));
        self.ai = Some(aiview::Bar { terminal, request: 0, title: title.to_string(), settings, prompt: None, state });
    }

    /// Put the request together and send it (after the preview).
    fn ai_start(&mut self, id: u64, source: AiSource) -> Task<Message> {
        let Some(terminal) = self.terminals.get(&id) else { return Task::none() };
        let settings = match self.ai_settings() {
            Ok(settings) => settings,
            Err(err) => {
                self.ai_message(id, tr!("AI", "KI"), aiview::State::Error(err));
                return Task::none();
            }
        };
        // Blocked SSH groups: nothing leaves this session
        let (_, group) = self.host_context(id);
        if let Some(group) = group
            && self.config.ai_blocked_groups.iter().any(|g| g.eq_ignore_ascii_case(&group))
        {
            self.ai_message(
                id,
                tr!("AI blocked", "KI gesperrt"),
                aiview::State::Error(trf!(
                    "The AI is blocked for the SSH group “{group}” (ai_blocked_groups), nothing is sent.",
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
                    // Selected command, otherwise the last finished one
                    let block = terminal.selected_block().or_else(|| {
                        let shell = terminal.shell();
                        shell
                            .blocks
                            .iter()
                            .filter(|(_, b)| b.exit.is_some() && b.command.is_some())
                            .map(|(id, _)| *id)
                            .max()
                    });
                    (block.and_then(|b| block_prompt(terminal, b)), false)
                }
            }
        };
        let Some(prompt) = prompt else {
            self.ai_message(
                id,
                tr!("AI", "KI"),
                aiview::State::Error({
                    let keys = shortcuts::label(Action::AiCommand);
                    trf!(
                        "Nothing to send: select text, select a command (click the left margin) \
                         or type “# description” and press {keys}.",
                        "Nichts zum Senden: Text markieren, einen Befehl auswählen (Klick in den linken Rand) \
                         oder „# Beschreibung“ tippen und {keys}."
                    )
                }),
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

    /// Send the bar's request (in the background).
    fn ai_send(&mut self) -> Task<Message> {
        self.ai_requests += 1;
        let request = self.ai_requests;
        let Some(bar) = self.ai.as_mut() else { return Task::none() };
        let Some(prompt) = bar.prompt.clone() else { return Task::none() };
        bar.request = request;
        bar.state = aiview::State::Waiting;
        let settings = bar.settings.clone();
        debug_log!("AI request {request} to {} ({})", settings.provider.label(), settings.model);
        Task::perform(
            async move {
                let (tx, rx) = futures::channel::oneshot::channel();
                // Own thread: keyring (D-Bus) and HTTP block
                std::thread::spawn(move || {
                    let _ = tx.send(ai::ask(&settings, &prompt));
                });
                rx.await.unwrap_or_else(|_| {
                    Err(ai::Failure::Other(tr!("Request cancelled", "Anfrage abgebrochen").to_string()))
                })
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
                    // Send the waiting request right away
                    Ok(()) if bar.prompt.is_some() => return self.ai_send(),
                    Ok(()) => {
                        bar.state = aiview::State::Info(trf!(
                            "Key for {} saved in {}.",
                            "Schlüssel für {} in {} gespeichert.",
                            bar.settings.provider.label(),
                            ai::keyring_name()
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
                        // Go to the end of the line, clear it, insert the command. The user presses Enter.
                        // Typed instead of pasted (otherwise bash marks the text as pasted)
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
                        self.ai_message(
                            id,
                            tr!("AI", "KI"),
                            aiview::State::Info(
                                tr!("Ollama needs no key.", "Ollama braucht keinen Schlüssel.").to_string(),
                            ),
                        );
                    }
                    Ok(settings) => {
                        self.ai = Some(aiview::Bar {
                            terminal: id,
                            request: 0,
                            title: tr!("Set API key", "Schlüssel hinterlegen").to_string(),
                            settings,
                            prompt: keep,
                            state: aiview::State::Preview,
                        });
                        return self.ai_need_key(None);
                    }
                    Err(err) => self.ai_message(id, tr!("AI", "KI"), aiview::State::Error(err)),
                }
            }
            Message::AiDeleteKey => {
                let id = self.tabs.get(self.active).and_then(|t| t.focused_terminal()).unwrap_or(0);
                match self.ai_settings() {
                    Ok(settings) => {
                        let provider = settings.provider;
                        self.ai_message(id, tr!("Delete API key", "Schlüssel löschen"), aiview::State::Waiting);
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
                    Err(err) => self.ai_message(id, tr!("AI", "KI"), aiview::State::Error(err)),
                }
            }
            Message::AiKeyDeleted(result) => {
                if let Some(bar) = self.ai.as_mut() {
                    bar.state = match result {
                        Ok(()) => aiview::State::Info(trf!(
                            "Key for {} deleted from {}.",
                            "Schlüssel für {} aus {} gelöscht.",
                            bar.settings.provider.label(),
                            ai::keyring_name()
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

/// Enter in the AI bar: send the preview or accept the command.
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
