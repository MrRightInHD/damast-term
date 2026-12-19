//! "About Damast": version, license, author, link and the main building blocks.

use iced::widget::{Space, button, column, container, image, row, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::Message;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const AUTHOR: &str = "MrRightInHD";
pub const LICENSE: &str = "MIT OR Apache-2.0";
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Main building blocks with their licenses (all others: see Cargo.lock)
const CREDITS: &[(&str, &str)] = &[
    ("iced", "MIT"),
    ("alacritty_terminal", "Apache-2.0"),
    ("JetBrains Mono", "SIL OFL 1.1"),
    ("image, regex, serde, toml", "MIT / Apache-2.0"),
    ("ureq, keyring", "MIT / Apache-2.0"),
];

pub fn view<'a>(ui: &'a Theme) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    let accent = to_iced(ui.accent);

    let icon = image(image::Handle::from_bytes(crate::install::WINDOW_ICON)).width(72).height(72);
    let title = column![
        text("Damast").font(FONT).size(24).color(fg),
        text(trf!("Version {}", "Version {}", env!("CARGO_PKG_VERSION"))).font(FONT).size(13).color(muted),
        text(tr!(
            "A terminal that combines the best of many terminals in one.",
            "Ein Terminal, das das Beste aus vielen Terminals vereint."
        ))
        .font(FONT)
        .size(13)
        .color(fg),
    ]
    .spacing(4);
    let header = row![icon, title].spacing(16).align_y(Alignment::Center);

    let link_label = REPOSITORY.trim_start_matches("https://");
    let link = button(text(link_label).font(FONT).size(13).color(accent))
        .padding(0)
        .on_press(Message::OpenUrl(REPOSITORY.to_string()))
        .style(|_, _| button::Style::default());

    let mut credits = column![text(tr!("Built with", "Gebaut mit")).font(FONT).size(12).color(muted)].spacing(3);
    for (name, license) in CREDITS {
        credits = credits.push(
            row![
                text(*name).font(FONT).size(12).color(fg).width(Length::Fill),
                text(*license).font(FONT).size(12).color(muted)
            ]
            .spacing(10),
        );
    }
    credits = credits.push(
        text(tr!(
            "and other open source crates (see Cargo.lock).",
            "und weitere Open-Source-Crates (siehe Cargo.lock)."
        ))
        .font(FONT)
        .size(11)
        .color(muted),
    );

    let close = button(text(tr!("Close (Esc)", "Schließen (Esc)")).font(FONT).size(12))
        .padding(Padding::from([4, 12]))
        .on_press(Message::CloseAbout)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(Color {
                a: if matches!(status, button::Status::Hovered | button::Status::Pressed) { 0.3 } else { 0.15 },
                ..muted
            })),
            text_color: fg,
            border: Border { color: muted, width: 1.0, radius: 4.0.into() },
            ..Default::default()
        });

    let content = column![
        header,
        column![
            text(format!("© 2026 {AUTHOR}")).font(FONT).size(13).color(fg),
            text(trf!("License: {LICENSE}", "Lizenz: {LICENSE}")).font(FONT).size(13).color(fg),
            link,
        ]
        .spacing(4),
        container(credits).padding(Padding::from([8, 10])).width(Length::Fill).style(move |_| container::Style {
            border: Border { color: Color { a: 0.4, ..muted }, width: 1.0, radius: 4.0.into() },
            ..Default::default()
        }),
        row![Space::new().width(Length::Fill), close],
    ]
    .spacing(14);

    let panel = container(content).padding(20).width(460).style(crate::sshpanel::panel_style(ui));
    crate::sshpanel::overlay(panel.into(), Message::CloseAbout)
}
