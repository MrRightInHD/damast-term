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

/// Bug report form on GitHub with version, system, desktop and shell filled in.
/// Only these four go into the link; nothing is sent until the user submits the form.
pub fn bug_report_url(shell: &str) -> String {
    let system = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_default();
    let desktop = match (std::env::var("XDG_CURRENT_DESKTOP"), std::env::var("XDG_SESSION_TYPE")) {
        (Ok(d), Ok(s)) => format!("{d} ({s})"),
        (Ok(d), Err(_)) => d,
        (Err(_), Ok(s)) => s,
        _ => String::new(),
    };
    let shell = if shell.is_empty() {
        std::env::var("SHELL").ok().and_then(|s| s.rsplit('/').next().map(str::to_string)).unwrap_or_default()
    } else {
        shell.to_string()
    };
    format!(
        "{REPOSITORY}/issues/new?template=bug_report.yml&version={}&system={}&desktop={}&shell={}",
        encode(env!("CARGO_PKG_VERSION")),
        encode(&system),
        encode(&desktop),
        encode(&shell)
    )
}

/// Percent-encoding for a query value
fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn report_url() {
        assert_eq!(super::encode("KDE (wayland) ä"), "KDE%20%28wayland%29%20%C3%A4");
        let url = super::bug_report_url("bash");
        assert!(url.contains("template=bug_report.yml"));
        assert!(url.contains("&shell=bash"));
        assert!(url.contains(&format!("version={}", env!("CARGO_PKG_VERSION"))));
    }
}
