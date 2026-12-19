//! Befehlspalette (Strg+Shift+P): alles, was Damast kann, in einer Suchliste.

use iced::widget::{Space, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use crate::Message;
use crate::shortcuts::Action;
use crate::sshpanel;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const FILTER_INPUT: &str = "palette-filter";
pub const LIST: &str = "palette-list";
const ROW_HEIGHT: f32 = 34.0;
const VISIBLE_ROWS: f32 = 12.0;

/// Was ein Eintrag auslöst.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Action(Action),
    RenameTab,
    OpenConfig,
    Prompt(&'static str),
    Ssh(String),
    Tab(usize),
    DropdownOpen,
    DropdownQuit,
    DropdownSetup,
    DropdownAutostart,
    EditHooks,
    AiSetKey,
    AiDeleteKey,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub label: String,
    /// Rechts angezeigt: Tastenkürzel oder Zusatzinfo
    pub hint: String,
    /// Weitere Suchbegriffe (auch englisch)
    pub keywords: &'static str,
    pub command: Command,
}

impl Entry {
    pub fn new(label: impl Into<String>, hint: impl Into<String>, keywords: &'static str, command: Command) -> Self {
        Self { label: label.into(), hint: hint.into(), keywords, command }
    }
}

#[derive(Debug, Default)]
pub struct Palette {
    pub filter: String,
    pub selected: usize,
    pub hovered: Option<usize>,
    /// Beim Öffnen zusammengestellt
    pub entries: Vec<Entry>,
}

impl Palette {
    pub fn new(entries: Vec<Entry>) -> Self {
        Self { entries, ..Default::default() }
    }

    /// Passende Einträge, beste zuerst. Ohne Suchtext in der ursprünglichen Reihenfolge.
    pub fn visible(&self) -> Vec<&Entry> {
        let query = self.filter.trim();
        if query.is_empty() {
            return self.entries.iter().collect();
        }
        let mut scored: Vec<(i32, usize, &Entry)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let label = fuzzy(&e.label, query);
                let keywords = fuzzy(e.keywords, query).map(|s| s - 5);
                label.max(keywords).map(|score| (score, i, e))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, e)| e).collect()
    }

    pub fn selected_command(&self) -> Option<Command> {
        self.visible().get(self.selected).map(|e| e.command.clone())
    }

    pub fn scroll_offset(&self) -> f32 {
        let top = (self.selected as f32 - (VISIBLE_ROWS - 3.0)).max(0.0);
        top * ROW_HEIGHT
    }
}

/// Unscharfe Suche: alle Zeichen der Suche müssen in dieser Reihenfolge vorkommen.
/// Wortanfänge und zusammenhängende Treffer zählen mehr, Lücken weniger.
pub fn fuzzy(text: &str, query: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut score = 0;
    let mut position = 0;
    let mut last: Option<usize> = None;
    for wanted in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let found = (position..text.len()).find(|&i| text[i] == wanted)?;
        let word_start = found == 0 || !text[found - 1].is_alphanumeric();
        score += if word_start { 10 } else { 1 };
        match last {
            Some(prev) if prev + 1 == found => score += 6,
            Some(prev) => score -= (found - prev - 1).min(8) as i32,
            None => score -= found.min(8) as i32,
        }
        last = Some(found);
        position = found + 1;
    }
    Some(score)
}

pub fn view<'a>(palette: &'a Palette, ui: &'a Theme) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    let accent = to_iced(ui.accent);

    let header = column![
        text("Befehle").font(FONT).size(15).color(fg),
        text("↑↓ auswählen · Enter ausführen · Esc schließen").font(FONT).size(11).color(muted),
    ]
    .spacing(4);

    let filter = text_input("Befehl, Theme, SSH-Host, Tab …", &palette.filter)
        .id(FILTER_INPUT)
        .on_input(Message::PaletteFilter)
        .on_submit(Message::PaletteRun(None))
        .font(FONT)
        .size(13)
        .padding(Padding::from([6, 10]));

    let visible = palette.visible();
    let mut list = column![].spacing(0);
    for (index, entry) in visible.iter().enumerate() {
        let selected = index == palette.selected;
        let hovered = palette.hovered == Some(index);
        let hint: Element<'a, Message> = if entry.hint.is_empty() {
            Space::new().into()
        } else {
            container(text(entry.hint.clone()).font(FONT).size(11).color(muted))
                .padding(Padding::from([1, 6]))
                .style(move |_| container::Style {
                    border: Border { color: Color { a: 0.35, ..muted }, width: 1.0, radius: 3.0.into() },
                    ..Default::default()
                })
                .into()
        };
        let label_color = if selected { fg } else { Color { a: 0.88, ..fg } };
        let content = row![
            text(entry.label.clone()).font(FONT).size(13).color(label_color),
            Space::new().width(Length::Fill),
            hint
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let row_bg = if selected {
            Some(Background::Color(Color { a: 0.16, ..accent }))
        } else if hovered {
            Some(Background::Color(Color { a: 0.07, ..fg }))
        } else {
            None
        };
        let row_border = if selected {
            accent
        } else if hovered {
            Color { a: 0.35, ..accent }
        } else {
            Color::TRANSPARENT
        };
        let entry_view = container(content)
            .padding(Padding::from([0, 10]))
            .height(ROW_HEIGHT)
            .width(Length::Fill)
            .center_y(ROW_HEIGHT)
            .style(move |_| container::Style {
                background: row_bg,
                border: Border { color: row_border, width: 1.0, radius: 4.0.into() },
                ..Default::default()
            });
        list = list.push(
            mouse_area(entry_view)
                .on_press(Message::PaletteRun(Some(index)))
                .on_enter(Message::PaletteHover(index, true))
                .on_exit(Message::PaletteHover(index, false))
                .interaction(mouse::Interaction::Pointer),
        );
    }
    if visible.is_empty() {
        list = list.push(container(text("Nichts gefunden").font(FONT).size(13).color(muted)).padding(10));
    }

    let content = column![header, filter, scrollable(list).id(LIST).height(Length::Fill)].spacing(12);
    let panel = container(content)
        .padding(16)
        .width(560)
        .max_height(ROW_HEIGHT * VISIBLE_ROWS + 110.0)
        .style(sshpanel::panel_style(ui));
    sshpanel::overlay(panel.into(), Message::PaletteClose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matches() {
        assert!(fuzzy("Neuer Tab", "nt").is_some());
        assert!(fuzzy("Neuer Tab", "tn").is_none());
        // Wortanfänge schlagen Treffer mitten im Wort
        assert!(fuzzy("Neuer Tab", "nt") > fuzzy("Einstellungen", "nt"));
        assert!(fuzzy("Theme wählen", "theme") > fuzzy("Teilen nebeneinander", "theme"));
    }
}
