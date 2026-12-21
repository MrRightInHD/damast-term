//! Search in the active pane (Ctrl+Shift+F): bar at the bottom, matches in the whole scrollback.

use alacritty_terminal::term::search::{Match, RegexSearch};
use iced::widget::{Space, button, container, mouse_area, row, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use crate::Message;
use crate::terminal::Terminal;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const INPUT: &str = "search-input";
/// We do not show more matches than this (stays fluent with a huge scrollback)
const LIMIT: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Toggle {
    CaseSensitive,
    Regex,
    OnlyBlock,
}

#[derive(Debug, Default)]
pub struct Search {
    /// Session being searched
    pub terminal: u64,
    pub query: String,
    pub case_sensitive: bool,
    pub regex: bool,
    pub only_block: bool,
    pub matches: Vec<Match>,
    /// Current match (index into `matches`)
    pub current: Option<usize>,
    pub error: Option<String>,
}

impl Search {
    pub fn new(terminal: u64, query: String) -> Self {
        Self { terminal, query, ..Default::default() }
    }

    pub fn toggle(&mut self, toggle: Toggle) {
        match toggle {
            Toggle::CaseSensitive => self.case_sensitive = !self.case_sensitive,
            Toggle::Regex => self.regex = !self.regex,
            Toggle::OnlyBlock => self.only_block = !self.only_block,
        }
    }

    /// Searches again. `keep`: keep the current match if possible (counted from the end,
    /// because new output arrives at the bottom); otherwise start at the newest match.
    pub fn refresh(&mut self, terminal: &Terminal, keep: bool) {
        let from_end = self.current.map(|c| self.matches.len().saturating_sub(c + 1));
        self.error = None;
        self.matches.clear();
        if self.query.is_empty() {
            self.current = None;
            return;
        }
        let block = if self.only_block {
            match terminal.selected_block() {
                Some(block) => Some(block),
                None => {
                    self.error = Some(
                        tr!(
                            "No command selected (click the left margin or Ctrl+Shift+↑)",
                            "Kein Befehl markiert (Klick in den linken Rand oder Strg+Shift+↑)"
                        )
                        .into(),
                    );
                    self.current = None;
                    return;
                }
            }
        } else {
            None
        };
        let pattern = self.pattern();
        let mut regex = match RegexSearch::new(&pattern) {
            Ok(regex) => regex,
            Err(_) => {
                self.error = Some(tr!("Invalid regular expression", "Ungültiger regulärer Ausdruck").into());
                self.current = None;
                return;
            }
        };
        self.matches = terminal.search(&mut regex, block, LIMIT);
        self.current = match (self.matches.len(), keep.then_some(from_end).flatten()) {
            (0, _) => None,
            (n, Some(back)) => Some(n.saturating_sub(back + 1)),
            (n, None) => Some(n - 1),
        };
    }

    /// Up (older matches) or down, wrapping around at the end.
    pub fn step(&mut self, up: bool) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        self.current = Some(match self.current {
            Some(c) if up => (c + n - 1) % n,
            Some(c) => (c + 1) % n,
            None => n - 1,
        });
    }

    pub fn current_match(&self) -> Option<&Match> {
        self.matches.get(self.current?)
    }

    /// Search text as a pattern for alacritty: case sensitivity always explicit,
    /// without regex mode special characters are taken literally.
    fn pattern(&self) -> String {
        let flag = if self.case_sensitive { "(?-i)" } else { "(?i)" };
        let body = if self.regex { self.query.clone() } else { escape(&self.query) };
        format!("{flag}{body}")
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn toggle_button<'a>(label: &'a str, active: bool, toggle: Toggle, ui: &Theme) -> Element<'a, Message> {
    let accent = to_iced(ui.accent);
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    button(text(label).font(FONT).size(12))
        .padding(Padding::from([3, 8]))
        .on_press(Message::SearchToggle(toggle))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if active {
                    Color { a: 0.28, ..accent }
                } else if hovered {
                    Color { a: 0.08, ..fg }
                } else {
                    Color::TRANSPARENT
                })),
                text_color: if active { fg } else { muted },
                border: Border {
                    color: if active { accent } else { Color { a: 0.3, ..muted } },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn icon_button<'a>(label: &'a str, message: Message, ui: &Theme) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    button(text(label).font(FONT).size(13))
        .padding(Padding::from([2, 8]))
        .on_press(message)
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(Color { a: 0.1, ..fg })),
            text_color: fg,
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

pub fn view<'a>(search: &'a Search, ui: &'a Theme) -> Element<'a, Message> {
    let muted = to_iced(ui.muted);
    let input = text_input(tr!("Search …", "Suchen …"), &search.query)
        .id(INPUT)
        .on_input(Message::SearchInput)
        .font(FONT)
        .size(13)
        .width(Length::Fixed(280.0))
        .padding(Padding::from([4, 8]));

    let status: Element<'a, Message> = match (&search.error, search.current) {
        (Some(error), _) => text(error.clone()).font(FONT).size(12).color(to_iced(ui.ansi[1])).into(),
        (None, Some(current)) => {
            let more = if search.matches.len() >= LIMIT { "+" } else { "" };
            text(format!("{} / {}{more}", current + 1, search.matches.len())).font(FONT).size(12).color(muted).into()
        }
        (None, None) if !search.query.is_empty() => {
            text(tr!("No matches", "Keine Treffer")).font(FONT).size(12).color(to_iced(ui.ansi[1])).into()
        }
        _ => text(tr!("Enter: up · Shift+Enter: down", "Enter: nach oben · Shift+Enter: nach unten"))
            .font(FONT)
            .size(11)
            .color(muted)
            .into(),
    };

    let bar = row![
        input,
        toggle_button("Aa", search.case_sensitive, Toggle::CaseSensitive, ui),
        toggle_button(".*", search.regex, Toggle::Regex, ui),
        toggle_button(tr!("Selected command only", "Nur markierter Befehl"), search.only_block, Toggle::OnlyBlock, ui),
        status,
        Space::new().width(Length::Fill),
        icon_button("↑", Message::SearchStep { up: true }, ui),
        icon_button("↓", Message::SearchStep { up: false }, ui),
        icon_button("×", Message::SearchClose, ui),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let bg = to_iced(ui.chrome);
    let line = to_iced(ui.separator);
    let opacity = ui.chrome_opacity();
    let bar = container(bar).padding(Padding::from([6, 10])).width(Length::Fill).style(move |_| container::Style {
        background: Some(Background::Color(Color { a: opacity, ..bg })),
        border: Border { color: line, width: 1.0, radius: 0.0.into() },
        ..Default::default()
    });
    // Normal pointer on the bar (not the terminal's text pointer)
    mouse_area(bar).interaction(mouse::Interaction::Idle).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_specials() {
        assert_eq!(escape("a.b*(c)"), "a\\.b\\*\\(c\\)");
        assert_eq!(escape("ls -la"), "ls \\-la");
    }
}
