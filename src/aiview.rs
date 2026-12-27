//! AI bar at the bottom of the window: preview, waiting, answer, suggested command, key entry.

use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use crate::Message;
use crate::ai::{Kind, Prompt, Settings};
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const KEY_INPUT: &str = "ai-key-input";

#[derive(Debug, Clone)]
pub enum State {
    /// Before the first send: show what goes out
    Preview,
    Waiting,
    Answer(String),
    /// Suggested command (not yet in the input line)
    Command(String),
    Error(String),
    /// Key missing or rejected
    NeedKey {
        reason: Option<String>,
        input: String,
        saving: bool,
    },
    /// Short confirmation (e.g. key saved)
    Info(String),
}

#[derive(Debug, Clone)]
pub struct Bar {
    /// Session the request comes from (a command lands there)
    pub terminal: u64,
    /// Running number, so that late answers are ignored
    pub request: u64,
    pub title: String,
    pub settings: Settings,
    pub prompt: Option<Prompt>,
    pub state: State,
}

impl Bar {
    /// The keyboard belongs to the bar (not the terminal)
    pub fn is_modal(&self) -> bool {
        matches!(self.state, State::Preview | State::Command(_) | State::NeedKey { .. })
    }
}

fn button_style(color: Color, fg: Color) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: Some(Background::Color(Color {
            a: if matches!(status, button::Status::Hovered | button::Status::Pressed) { 0.35 } else { 0.16 },
            ..color
        })),
        text_color: fg,
        border: Border { color, width: 1.0, radius: 4.0.into() },
        ..Default::default()
    }
}

fn action<'a>(label: &'a str, message: Message, color: Color, fg: Color) -> Element<'a, Message> {
    button(text(label).font(FONT).size(12))
        .padding(Padding::from([3, 10]))
        .on_press(message)
        .style(button_style(color, fg))
        .into()
}

/// Models like to answer with Markdown, which nobody renders here.
fn plain(answer: &str) -> String {
    answer
        .lines()
        .map(|line| {
            let line = line.replace("**", "");
            let trimmed = line.trim_start();
            match trimmed
                .strip_prefix("### ")
                .or_else(|| trimmed.strip_prefix("## "))
                .or_else(|| trimmed.strip_prefix("# "))
            {
                Some(rest) if !trimmed.starts_with("#!") => rest.to_string(),
                _ => line,
            }
        })
        .filter(|line| !line.trim_start().starts_with("```"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn view<'a>(bar: &'a Bar, ui: &'a Theme, max_height: f32) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    let accent = to_iced(ui.accent);
    let red = to_iced(ui.ansi[1]);
    let green = to_iced(ui.ansi[2]);
    let provider = bar.settings.provider;

    let header = row![
        text("✦").font(FONT).size(14).color(accent),
        text(bar.title.clone()).font(FONT).size(13).color(fg),
        text(format!("{} · {}", provider.label(), bar.settings.model)).font(FONT).size(11).color(muted),
        Space::new().width(Length::Fill),
        button(text("×").font(FONT).size(14)).padding(Padding::from([0, 8])).on_press(Message::AiClose).style(
            move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then_some(Background::Color(Color { a: 0.1, ..fg })),
                text_color: fg,
                border: Border { radius: 4.0.into(), ..Default::default() },
                ..Default::default()
            }
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let scroll_text = |content: String, color: Color| {
        scrollable(container(text(content).font(FONT).size(13).color(color)).padding(Padding {
            top: 2.0,
            right: 12.0,
            bottom: 2.0,
            left: 2.0,
        }))
        .height(Length::Shrink)
        .width(Length::Fill)
    };

    let body: Element<'a, Message> = match &bar.state {
        State::Preview => {
            let prompt = bar.prompt.as_ref();
            let masked = prompt.map_or(0, |p| p.masked);
            let info = if masked > 0 {
                trf!(
                    "This is sent to {} ({masked} secret(s) hidden as {}):",
                    "Das wird an {} gesendet ({masked} Geheimnis(se) als {} ausgeblendet):",
                    provider.label(),
                    crate::ai::mask()
                )
            } else {
                trf!("This is sent to {}:", "Das wird an {} gesendet:", provider.label())
            };
            column![
                text(info).font(FONT).size(12).color(muted),
                container(scroll_text(prompt.map(|p| p.user.clone()).unwrap_or_default(), fg))
                    .padding(Padding::from([6, 10]))
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        border: Border { color: Color { a: 0.5, ..muted }, width: 1.0, radius: 4.0.into() },
                        ..Default::default()
                    }),
                row![
                    text(tr!(
                        "This preview is shown only the first time per provider (ai_preview in config.toml).",
                        "Diese Vorschau kommt pro Anbieter nur beim ersten Mal (ai_preview in der config.toml)."
                    ))
                    .font(FONT)
                    .size(11)
                    .color(muted),
                    Space::new().width(Length::Fill),
                    action(tr!("Cancel (Esc)", "Abbrechen (Esc)"), Message::AiClose, muted, fg),
                    action(tr!("Send (Enter)", "Senden (Enter)"), Message::AiSend, accent, fg),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .into()
        }
        State::Waiting => {
            text(tr!("Waiting for the answer …", "Warte auf Antwort …")).font(FONT).size(13).color(muted).into()
        }
        State::Answer(answer) => column![
            scroll_text(plain(answer), fg),
            row![
                text(tr!("Esc = close", "Esc = schließen")).font(FONT).size(11).color(muted),
                Space::new().width(Length::Fill),
                action(tr!("Copy", "Kopieren"), Message::AiCopy, muted, fg),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .into(),
        State::Command(command) => {
            let not_possible = command.starts_with('#');
            let mut buttons = row![
                text(if not_possible {
                    tr!("No suitable command · Esc = close", "Kein passender Befehl · Esc = schließen")
                } else {
                    tr!(
                        "Enter = put it into the prompt (it is not run) · Esc = discard",
                        "Enter = in die Eingabezeile übernehmen (wird nicht ausgeführt) · Esc = verwerfen"
                    )
                })
                .font(FONT)
                .size(11)
                .color(muted),
                Space::new().width(Length::Fill),
                action(tr!("Discard", "Verwerfen"), Message::AiClose, muted, fg),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if !not_possible {
                buttons = buttons.push(action(tr!("Use (Enter)", "Übernehmen (Enter)"), Message::AiAccept, green, fg));
            }
            column![
                container(text(command.clone()).font(FONT).size(14).color(if not_possible { muted } else { fg }))
                    .padding(Padding::from([6, 10]))
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(Color { a: 0.10, ..green })),
                        border: Border { color: Color { a: 0.6, ..green }, width: 1.0, radius: 4.0.into() },
                        ..Default::default()
                    }),
                buttons,
            ]
            .spacing(8)
            .into()
        }
        State::Error(error) => column![
            scroll_text(error.clone(), red),
            row![
                text(tr!("Esc = close", "Esc = schließen")).font(FONT).size(11).color(muted),
                Space::new().width(Length::Fill),
                action(tr!("Change key", "Schlüssel ändern"), Message::AiSetKey, muted, fg),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .into(),
        State::Info(info) => text(info.clone()).font(FONT).size(13).color(green).into(),
        State::NeedKey { reason, input, saving } => {
            let mut content = column![].spacing(8);
            if let Some(reason) = reason {
                content = content.push(text(reason.clone()).font(FONT).size(12).color(red));
            }
            content = content.push(
                text(trf!(
                    "API key for {}. Where to get it: {}",
                    "API-Schlüssel für {}. So bekommst du ihn: {}",
                    provider.label(),
                    provider.key_hint()
                ))
                .font(FONT)
                .size(12)
                .color(fg),
            );
            let mut input = text_input(tr!("Paste the key …", "Schlüssel einfügen …"), input)
                .id(KEY_INPUT)
                .secure(true)
                .font(FONT)
                .size(13)
                .padding(Padding::from([4, 8]));
            if !saving {
                input = input.on_input(Message::AiKeyInput).on_submit(Message::AiKeySave);
            }
            let env = provider
                .env_var()
                .map(|v| trf!(" Alternatively: environment variable {v}.", " Alternativ: Umgebungsvariable {v}."))
                .unwrap_or_default();
            content = content.push(
                row![
                    input,
                    action(
                        if *saving {
                            tr!("Saving …", "Speichere …")
                        } else {
                            tr!("Save (Enter)", "Speichern (Enter)")
                        },
                        Message::AiKeySave,
                        accent,
                        fg
                    )
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
            content = content.push(
                text({
                    let store = crate::ai::keyring_name();
                    trf!(
                        "Stored encrypted in {store}, never in a file.{env} Esc = cancel",
                        "Wird verschlüsselt in {store} abgelegt, nie in einer Datei.{env} Esc = abbrechen"
                    )
                })
                .font(FONT)
                .size(11)
                .color(muted),
            );
            content.into()
        }
    };

    let border_color = match bar.state {
        State::Error(_) => red,
        _ => accent,
    };
    let bg = to_iced(ui.chrome);
    let opacity = ui.chrome_opacity();
    let content = column![header, body].spacing(8);
    let bar = container(content).padding(Padding::from([8, 12])).width(Length::Fill).max_height(max_height).style(
        move |_| container::Style {
            background: Some(Background::Color(Color { a: opacity.max(0.92), ..bg })),
            border: Border { color: border_color, width: 1.0, radius: 0.0.into() },
            ..Default::default()
        },
    );
    mouse_area(bar).interaction(mouse::Interaction::Idle).into()
}

/// Providers whose preview was already confirmed once
pub fn load_previewed(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("ai.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["previewed"].as_array().cloned())
        .map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

pub fn save_previewed(dir: &std::path::Path, list: &[String]) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join("ai.json"), serde_json::json!({ "previewed": list }).to_string());
}

/// Title of the bar depending on the kind of request
pub fn title(kind: Kind, selection: bool) -> &'static str {
    match kind {
        Kind::Explain => tr!("Explain error", "Fehler erklären"),
        Kind::Summarize if selection => tr!("Explain selection", "Markierung erklären"),
        Kind::Summarize => tr!("Summarize output", "Ausgabe zusammenfassen"),
        Kind::Command => tr!("Command from description", "Befehl aus Beschreibung"),
    }
}
