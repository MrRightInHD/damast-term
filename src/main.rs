//! Damast – ein Terminal, das das Beste aus vielen Terminals vereint.

mod input;
mod terminal;
mod theme;
mod widget;

use alacritty_terminal::event::Event as TermEvent;
use futures::channel::mpsc::{self, UnboundedSender};
use futures::{SinkExt, StreamExt};
use iced::{Element, Size, Subscription, Task, window};

use terminal::{PtyEvent, Terminal};
use theme::Theme;
use widget::{TerminalView, Zoom};

const DEFAULT_FONT_SIZE: f32 = 14.0;
const MIN_FONT_SIZE: f32 = 7.0;
const MAX_FONT_SIZE: f32 = 40.0;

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

/// Ein Ereignis aus der Shell, als Nachricht verpackt.
pub struct Pty(PtyEvent);

impl std::fmt::Debug for Pty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pty({}, {:?})", self.0.0, self.0.1)
    }
}

#[derive(Debug)]
pub enum Message {
    /// Der Ereigniskanal steht bereit, jetzt kann die Shell starten.
    PtyReady(UnboundedSender<PtyEvent>),
    Pty(Pty),
    Zoom(Zoom),
}

struct App {
    terminal: Option<Terminal>,
    theme: Theme,
    font_size: f32,
    title: String,
    error: Option<String>,
}

impl App {
    fn new() -> Self {
        Self {
            terminal: None,
            theme: Theme::default(),
            font_size: DEFAULT_FONT_SIZE,
            title: "Damast".to_string(),
            error: None,
        }
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PtyReady(sender) => match Terminal::new(0, sender) {
                Ok(terminal) => self.terminal = Some(terminal),
                Err(err) => self.error = Some(format!("Shell konnte nicht gestartet werden: {err}")),
            },
            Message::Pty(Pty((_id, event))) => return self.handle_pty_event(event),
            Message::Zoom(zoom) => {
                self.font_size = match zoom {
                    Zoom::In => (self.font_size + 1.0).min(MAX_FONT_SIZE),
                    Zoom::Out => (self.font_size - 1.0).max(MIN_FONT_SIZE),
                    Zoom::Reset => DEFAULT_FONT_SIZE,
                };
            }
        }
        Task::none()
    }

    fn handle_pty_event(&mut self, event: TermEvent) -> Task<Message> {
        let Some(terminal) = &self.terminal else { return Task::none() };
        match event {
            TermEvent::Wakeup => terminal.wakeup_handled(),
            TermEvent::Title(title) => self.title = clean_title(&title),
            TermEvent::ResetTitle => self.title = "Damast".to_string(),
            TermEvent::PtyWrite(text) => terminal.write(text.into_bytes()),
            TermEvent::ClipboardStore(_, text) => return iced::clipboard::write(text),
            TermEvent::ColorRequest(index, format) => {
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
            TermEvent::Exit | TermEvent::ChildExit(_) => return iced::exit(),
            _ => {}
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        match &self.terminal {
            Some(terminal) => TerminalView::new(terminal, &self.theme, self.font_size).into(),
            None => {
                let text = self.error.clone().unwrap_or_default();
                iced::widget::container(iced::widget::text(text)).center(iced::Length::Fill).into()
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::run(pty_events)
    }
}

/// Kanal für Ereignisse aller Terminal-Sitzungen.
fn pty_events() -> impl futures::Stream<Item = Message> {
    iced::stream::channel(256, async |mut output| {
        let (sender, mut receiver) = mpsc::unbounded();
        let _ = output.send(Message::PtyReady(sender)).await;
        while let Some(event) = receiver.next().await {
            if output.send(Message::Pty(Pty(event))).await.is_err() {
                break;
            }
        }
    })
}

/// Bereinigt Fenstertitel von Programmen: keine Steuer- und Bildzeichen,
/// begrenzte Länge (sonst blähen z. B. Emoji-Symbole die Titelleiste auf).
fn clean_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| !c.is_control())
        .filter(|c| !matches!(*c as u32, 0x2300..=0x23ff | 0x2600..=0x27bf | 0xfe00..=0xfe0f | 0x1f000..=0x1faff))
        .collect();
    let cleaned = cleaned.trim();
    let shortened: String = cleaned.chars().take(80).collect();
    if shortened.is_empty() { "Damast".to_string() } else { shortened }
}
