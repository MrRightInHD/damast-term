//! Damast – ein Terminal, das das Beste aus vielen Terminals vereint.

mod blocks;
mod config;
mod highlight;
mod history;
mod input;
mod picker;
mod shell;
mod shortcuts;
mod ssh;
mod sshpanel;
mod tabbar;
mod terminal;
mod theme;
mod widget;

use std::collections::HashMap;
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

const MIN_FONT_SIZE: f32 = 6.0;
const MAX_FONT_SIZE: f32 = 48.0;
/// Breite der Trennlinie zwischen Bereichen
const SPLIT_WIDTH: f32 = widget::SPLIT_GAP;

fn main() -> iced::Result {
    // TERM und COLORTERM für die Shell setzen (vor dem Start weiterer Threads)
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("Damast {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    alacritty_terminal::tty::setup_env();

    config::ensure_exists();
    shell::install_scripts();
    let (config, error) = match config::load() {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err)),
    };
    let blur = config.blur;

    iced::application(move || App::new(config.clone(), error.clone()), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(|_: &App| iced::Theme::Dark)
        .style(|_: &App, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: Color::WHITE })
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf").as_slice())
        .default_font(widget::FONT)
        .window(window::Settings {
            size: Size::new(1000.0, 650.0),
            min_size: Some(Size::new(360.0, 200.0)),
            transparent: true,
            blur,
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "damast".to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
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
}

struct Tab {
    panes: pane_grid::State<u64>,
    focus: pane_grid::Pane,
    /// Vom Benutzer vergebener Name
    name: Option<String>,
    sync: bool,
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
    ssh_panel: Option<sshpanel::Panel>,
    ssh_meta: ssh::Meta,
    /// Sitzungen, in denen gerade ssh läuft: Sitzung -> Host
    ssh_active: HashMap<u64, String>,
    error: Option<String>,
}

/// Schriftnamen müssen für die ganze Laufzeit gültig sein.
fn font_for(family: &str) -> Font {
    if family == "JetBrains Mono" {
        return widget::FONT;
    }
    Font::with_name(Box::leak(family.to_string().into_boxed_str()))
}

impl App {
    fn new(config: Config, error: Option<String>) -> Self {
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
            ssh_panel: None,
            ssh_meta: ssh::load_meta(&shell::state_dir()),
            ssh_active: HashMap::new(),
            error: None,
        };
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
        let color = sshpanel::color_of(name, &self.theme).unwrap_or_else(|| to_iced(self.theme.accent));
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

    fn title(&self) -> String {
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
            self.tabs.push(Tab { panes, focus, name: None, sync: false });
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
        match message {
            Message::PtyReady(sender) => {
                self.sender = Some(sender);
                if self.tabs.is_empty() {
                    self.new_tab();
                }
            }
            Message::Pty(id, notice) => return self.handle_notice(id, &notice),
            Message::WindowFocus(focused) => self.window_focused = focused,
            Message::Input(id, bytes) => {
                self.blink_on = true;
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
            Message::Escape => {
                self.renaming = None;
                if self.picker.is_some() {
                    return self.update(Message::PickerCancel);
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
            Action::SshManager => return self.open_ssh(),
            Action::ZoomIn => self.font_size = (self.font_size + 1.0).min(MAX_FONT_SIZE),
            Action::ZoomOut => self.font_size = (self.font_size - 1.0).max(MIN_FONT_SIZE),
            Action::ZoomReset => self.font_size = self.config.font_size,
            // Werden direkt im Terminal-Widget erledigt
            Action::Copy | Action::Paste | Action::CopyCommand | Action::PrevBlock | Action::NextBlock => {}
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
                let limit = self.config.notify_after;
                if limit > 0 && duration.as_secs() >= limit && !self.window_focused {
                    notify(command.as_deref().unwrap_or("Befehl"), *exit, *duration);
                }
                Task::none()
            }
        }
    }

    fn handle_pty_event(&mut self, id: u64, event: &TermEvent) -> Task<Message> {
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

    fn view(&self) -> Element<'_, Message> {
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
        let keyboard_free = self.renaming.is_none() && self.picker.is_none() && self.ssh_panel.is_none();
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
        if let Some(err) = &self.config_error {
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
        let main = main.push(body);

        if let Some(panel) = &self.ssh_panel {
            return stack![main, sshpanel::view(panel, &self.ssh_meta, &self.theme)].into();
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
        ];
        if self.picker.is_some() {
            subscriptions.push(event::listen_with(picker_keys));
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

/// Desktop-Benachrichtigung über notify-send (KDE, GNOME ...), falls vorhanden.
fn notify(command: &str, exit: i32, duration: Duration) {
    let short: String = command.chars().take(60).collect();
    let secs = duration.as_secs();
    let time = if secs < 60 { format!("{secs} s") } else { format!("{} min {} s", secs / 60, secs % 60) };
    let (title, icon) = if exit == 0 {
        (format!("✓ Fertig nach {time}"), "dialog-information")
    } else {
        (format!("✗ Fehler {exit} nach {time}"), "dialog-error")
    };
    let _ = std::process::Command::new("notify-send")
        .args(["--app-name=Damast", "--icon", icon, &title, &short])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
