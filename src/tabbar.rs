//! Die Tab-Leiste: flach, dünne Linien, Akzent am aktiven Tab.

use iced::widget::{Space, column, container, mouse_area, row, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::Message;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const RENAME_INPUT: &str = "tab-rename";
const BAR_HEIGHT: f32 = 34.0;
const MAX_LABEL: usize = 28;

pub struct TabInfo {
    pub label: String,
    pub sync: bool,
    /// Farbe, wenn im aktiven Bereich des Tabs ssh läuft
    pub ssh: Option<Color>,
    /// Was im Hintergrund passiert ist
    pub badge: Option<Badge>,
    /// Farbe aus einem Hook (geht vor der SSH-Farbe)
    pub color: Option<Color>,
}

/// Hinweis an Tabs im Hintergrund (wichtigstes zuerst).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Badge {
    /// Neue Ausgabe
    Activity,
    /// Befehl erfolgreich fertig
    Done,
    /// Programm hat gepiept oder eine Meldung geschickt
    Bell,
    /// Befehl mit Fehler beendet
    Failed,
}

pub struct BarState<'a> {
    pub tabs: Vec<TabInfo>,
    pub active: usize,
    pub hovered: Option<usize>,
    pub renaming: Option<(usize, &'a str)>,
}

fn shorten(label: &str) -> String {
    if label.chars().count() > MAX_LABEL {
        let mut s: String = label.chars().take(MAX_LABEL - 1).collect();
        s.push('…');
        s
    } else {
        label.to_string()
    }
}

pub fn view<'a>(bar: BarState<'a>, theme: &Theme) -> Element<'a, Message> {
    let accent = to_iced(theme.accent);
    let fg = to_iced(theme.foreground);
    let muted = to_iced(theme.muted);
    let sync_color = to_iced(theme.sync);
    let chrome = theme.chrome_color();
    let separator = Color { a: theme.chrome_opacity(), ..to_iced(theme.separator) };
    let background = theme.background_color();
    let hover_bg = Color { a: 0.5, ..background };

    let mut tabs = row![].height(Length::Fill).align_y(Alignment::Center);

    for (index, tab) in bar.tabs.iter().enumerate() {
        let is_active = index == bar.active;
        let is_hovered = bar.hovered == Some(index);

        let label: Element<'a, Message> = match bar.renaming {
            Some((i, value)) if i == index => text_input("Tab-Name", value)
                .id(RENAME_INPUT)
                .on_input(Message::RenameChanged)
                .on_submit(Message::RenameSubmit)
                .font(FONT)
                .size(13)
                .width(160)
                .padding(Padding::from([2, 6]))
                .into(),
            _ => text(shorten(&tab.label)).font(FONT).size(13).color(if is_active { fg } else { muted }).into(),
        };

        let mut content = row![].spacing(8).align_y(Alignment::Center);
        if let Some(ssh_color) = tab.ssh {
            content = content.push(
                container(text("SSH").font(FONT).size(9).color(ssh_color)).padding(Padding::from([1, 4])).style(
                    move |_| container::Style {
                        border: Border { color: ssh_color, width: 1.0, radius: 3.0.into() },
                        ..Default::default()
                    },
                ),
            );
        }
        if tab.sync {
            content = content.push(
                container(text("SYNC").font(FONT).size(9).color(sync_color)).padding(Padding::from([1, 4])).style(
                    move |_| container::Style {
                        border: Border { color: sync_color, width: 1.0, radius: 3.0.into() },
                        ..Default::default()
                    },
                ),
            );
        }
        content = content.push(label);
        if let Some(badge) = tab.badge {
            let (symbol, color, size) = match badge {
                Badge::Activity => ("●", Color { a: 0.8, ..accent }, 9),
                Badge::Done => ("✓", to_iced(theme.ansi[2]), 13),
                Badge::Bell => ("●", sync_color, 11),
                Badge::Failed => ("✗", to_iced(theme.ansi[1]), 13),
            };
            content = content.push(text(symbol).font(FONT).size(size).color(color));
        }

        let close_color = if is_active || is_hovered { muted } else { Color { a: 0.45, ..muted } };
        content = content.push(
            mouse_area(container(text("×").font(FONT).size(15).color(close_color)).padding(Padding::from([0, 2])))
                .on_press(Message::CloseTab(index)),
        );

        let tab_bg = if is_active {
            Some(Background::Color(background))
        } else if is_hovered {
            Some(Background::Color(hover_bg))
        } else {
            None
        };

        let body = container(content)
            .padding(Padding::from([0, 14]))
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style { background: tab_bg, ..Default::default() });

        // Akzentlinie oben am aktiven Tab (liegt über dem Tab)
        // SSH-Tabs tragen ihre Farbe immer, beim aktiven Tab kräftig
        let marker_color = match (tab.color.or(tab.ssh), is_active) {
            (Some(color), true) => color,
            (Some(color), false) => Color { a: 0.5, ..color },
            (None, true) => accent,
            (None, false) => Color::TRANSPARENT,
        };
        let marker = container(Space::new().width(Length::Fill).height(2)).width(Length::Fill).style(move |_| {
            container::Style { background: Some(Background::Color(marker_color)), ..Default::default() }
        });

        let tab_view = stack![body, container(marker).width(Length::Fill).height(Length::Fill).align_top(Length::Fill)]
            .height(Length::Fill);

        tabs = tabs.push(
            mouse_area(tab_view)
                .on_press(Message::TabPressed(index))
                .on_double_click(Message::StartRename(index))
                .on_middle_press(Message::CloseTab(index))
                .on_enter(Message::TabHovered(Some(index)))
                .on_exit(Message::TabHovered(None)),
        );
        // Dünne Trennlinie zwischen den Tabs
        tabs =
            tabs.push(container(Space::new().width(1).height(18)).style(move |_| container::Style {
                background: Some(Background::Color(separator)),
                ..Default::default()
            }));
    }

    let plus = mouse_area(
        container(text("+").font(FONT).size(18).color(muted))
            .padding(Padding::from([0, 12]))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .on_press(Message::NewTab);
    tabs = tabs.push(plus);

    let bar_row = container(tabs)
        .width(Length::Fill)
        .height(BAR_HEIGHT)
        .style(move |_| container::Style { background: Some(Background::Color(chrome)), ..Default::default() });

    let bottom_line = container(Space::new().width(Length::Fill).height(1))
        .style(move |_| container::Style { background: Some(Background::Color(separator)), ..Default::default() });

    column![bar_row, bottom_line].into()
}
