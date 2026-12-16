//! Damast – ein Terminal, das das Beste aus vielen Terminals vereint.

mod input;
mod shortcuts;
mod tabbar;
mod terminal;
mod theme;
mod widget;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::Event as TermEvent;
use futures::channel::mpsc::{self, UnboundedSender};
use futures::{SinkExt, StreamExt};
use iced::widget::pane_grid::{self, Axis, PaneGrid};
use iced::widget::{column, container};
use iced::{Background, Element, Length, Size, Subscription, Task, event, keyboard, mouse, window};

use shortcuts::Action;
use terminal::{PtyEvent, Terminal};
use theme::{Theme, to_iced};
use widget::{Highlight, TerminalView};

const DEFAULT_FONT_SIZE: f32 = 14.0;
const MIN_FONT_SIZE: f32 = 7.0;
const MAX_FONT_SIZE: f32 = 40.0;
/// Breite der Trennlinie zwischen Bereichen
const SPLIT_WIDTH: f32 = 4.0;

fn main() -> iced::Result {
    // TERM und COLORTERM für die Shell setzen (vor dem Start weiterer Threads)
    alacritty_terminal::tty::setup_env();

    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(|_: &App| iced::Theme::Dark)
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf").as_slice())
        .default_font(widget::FONT)
        .window(window::Settings {
            size: Size::new(1000.0, 650.0),
            min_size: Some(Size::new(360.0, 200.0)),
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
    /// Ereignis aus einer Shell (ID der Sitzung, Ereignis)
    Pty(u64, Arc<TermEvent>),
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
    RenameCancel,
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
    theme: Theme,
    font_size: f32,
    hovered_tab: Option<usize>,
    dragging_tab: Option<usize>,
    renaming: Option<(usize, String)>,
    error: Option<String>,
}

impl App {
    fn new() -> Self {
        Self {
            sender: None,
            terminals: HashMap::new(),
            titles: HashMap::new(),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            theme: Theme::default(),
            font_size: DEFAULT_FONT_SIZE,
            hovered_tab: None,
            dragging_tab: None,
            renaming: None,
            error: None,
        }
    }

    // --- Hilfsfunktionen ---------------------------------------------------

    fn tab_label(&self, tab: &Tab) -> String {
        if let Some(name) = &tab.name {
            return name.clone();
        }
        tab.focused_terminal().and_then(|id| self.titles.get(&id)).cloned().unwrap_or_else(|| "Shell".to_string())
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

    fn spawn(&mut self, cwd: Option<PathBuf>) -> Option<u64> {
        let sender = self.sender.clone()?;
        let id = self.next_id;
        self.next_id += 1;
        match Terminal::new(id, sender, cwd) {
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
        let cwd = self.active_dir();
        if let Some(id) = self.spawn(cwd) {
            let (panes, focus) = pane_grid::State::new(id);
            self.tabs.push(Tab { panes, focus, name: None, sync: false });
            self.active = self.tabs.len() - 1;
        }
    }

    fn split(&mut self, axis: Axis) {
        let cwd = self.active_dir();
        let Some(id) = self.spawn(cwd) else { return };
        let tab = &mut self.tabs[self.active];
        if let Some((pane, _)) = tab.panes.split(axis, tab.focus, id) {
            tab.focus = pane;
        }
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

    // --- Nachrichten -------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PtyReady(sender) => {
                self.sender = Some(sender);
                if self.tabs.is_empty() {
                    self.new_tab();
                }
            }
            Message::Pty(id, event) => return self.handle_pty_event(id, &event),
            Message::Input(id, bytes) => {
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
            Message::RenameCancel => self.renaming = None,
        }
        Task::none()
    }

    /// Alle Sitzungen, die eine Eingabe bekommen: bei Sync alle im Tab.
    fn input_targets(&self, id: u64) -> Vec<u64> {
        match self.tabs.iter().find(|t| t.pane_of(id).is_some()) {
            Some(tab) if tab.sync => tab.terminal_ids(),
            _ => vec![id],
        }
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
            Action::ZoomIn => self.font_size = (self.font_size + 1.0).min(MAX_FONT_SIZE),
            Action::ZoomOut => self.font_size = (self.font_size - 1.0).max(MIN_FONT_SIZE),
            Action::ZoomReset => self.font_size = DEFAULT_FONT_SIZE,
            // Werden direkt im Terminal-Widget erledigt
            Action::Copy | Action::Paste => {}
        }
        Task::none()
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
            let text = self.error.clone().unwrap_or_default();
            return container(iced::widget::text(text)).center(Length::Fill).into();
        };

        let bar = tabbar::view(
            tabbar::BarState {
                tabs: self.tabs.iter().map(|t| tabbar::TabInfo { label: self.tab_label(t), sync: t.sync }).collect(),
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
        let renaming = self.renaming.is_some();

        let grid = PaneGrid::new(&tab.panes, |pane, id, _maximized| {
            let content: Element<'_, Message> = match self.terminals.get(id) {
                Some(terminal) => {
                    let active = pane == tab.focus && !renaming;
                    TerminalView::new(terminal, &self.theme, self.font_size, active, highlight).into()
                }
                None => container(iced::widget::text("")).into(),
            };
            pane_grid::Content::new(content)
        })
        .spacing(SPLIT_WIDTH)
        .on_resize(8, Message::PaneResized)
        .style({
            let accent = to_iced(self.theme.accent);
            move |_| pane_grid::Style {
                hovered_region: pane_grid::Highlight {
                    background: Background::Color(iced::Color::TRANSPARENT),
                    border: iced::Border::default(),
                },
                picked_split: pane_grid::Line { color: accent, width: SPLIT_WIDTH },
                hovered_split: pane_grid::Line { color: iced::Color { a: 0.7, ..accent }, width: SPLIT_WIDTH },
            }
        });

        let separator = to_iced(self.theme.separator);
        let body = container(grid)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style { background: Some(Background::Color(separator)), ..Default::default() });

        column![bar, body].into()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(pty_events),
            event::listen_with(|event, _status, _window| match event {
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::MouseReleased),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::RenameCancel),
                _ => None,
            }),
        ])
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
