//! Theme picker (Ctrl+Shift+P): list with live preview, search and favorites.

use iced::widget::{Space, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use crate::Message;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const FILTER_INPUT: &str = "theme-filter";
pub const LIST: &str = "theme-list";
pub const ROW_HEIGHT: f32 = 36.0;
const LIST_HEIGHT: f32 = 400.0;

pub struct Picker {
    pub filter: String,
    pub selected: usize,
    /// Theme before opening, for Esc
    pub original: String,
    /// Entry under the mouse (highlight only, does not change the selection)
    pub hovered: Option<usize>,
}

/// Filtered list: favorites first, then the rest in a fixed order.
pub fn entries<'a>(themes: &'a [Theme], favorites: &[String], filter: &str) -> Vec<&'a Theme> {
    let filter = filter.trim().to_lowercase();
    let matches = |t: &&Theme| filter.is_empty() || t.label.to_lowercase().contains(&filter) || t.id.contains(&filter);
    let mut list: Vec<&Theme> =
        favorites.iter().filter_map(|f| themes.iter().find(|t| &t.id == f)).filter(matches).collect();
    list.extend(themes.iter().filter(|t| !favorites.contains(&t.id)).filter(matches));
    list
}

/// Scroll position so that the selected entry is visible in the middle.
pub fn scroll_offset(selected: usize) -> f32 {
    (selected as f32 * ROW_HEIGHT - (LIST_HEIGHT - ROW_HEIGHT) / 2.0).max(0.0)
}

fn preview<'a>(theme: &Theme) -> Element<'a, Message> {
    let bg = to_iced(theme.background);
    let mut swatches = row![].spacing(3).align_y(Alignment::Center);
    for index in [1, 2, 3, 4, 5, 6] {
        let color = to_iced(theme.ansi[index]);
        swatches = swatches.push(container(Space::new().width(8).height(8)).style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border { radius: 2.0.into(), ..Default::default() },
            ..Default::default()
        }));
    }
    let content = row![text("Aa").font(FONT).size(12).color(to_iced(theme.foreground)), swatches]
        .spacing(8)
        .align_y(Alignment::Center);
    let border = to_iced(theme.separator);
    container(content)
        .padding(Padding::from([3, 8]))
        .width(110)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: border, width: 1.0, radius: 4.0.into() },
            ..Default::default()
        })
        .into()
}

pub fn view<'a>(picker: &'a Picker, list: &[&Theme], favorites: &[String], ui: &Theme) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    let accent = to_iced(ui.accent);
    let panel_bg = to_iced(ui.chrome);
    let separator = to_iced(ui.separator);

    let header = column![
        text(tr!("Choose theme", "Theme wählen")).font(FONT).size(15).color(fg),
        text(tr!(
            "↑↓ preview · Enter apply · Esc cancel · ★ favorite",
            "↑↓ Vorschau · Enter übernehmen · Esc abbrechen · ★ Favorit"
        ))
        .font(FONT)
        .size(11)
        .color(muted),
    ]
    .spacing(4);

    let filter = text_input(tr!("Search …", "Suchen …"), &picker.filter)
        .id(FILTER_INPUT)
        .on_input(Message::PickerFilter)
        .on_submit(Message::PickerConfirm)
        .font(FONT)
        .size(13)
        .padding(Padding::from([6, 10]));

    let mut rows = column![].spacing(0);
    for (index, theme) in list.iter().enumerate() {
        let selected = index == picker.selected;
        let favorite = favorites.contains(&theme.id);
        let star_color = if favorite { to_iced(ui.sync) } else { Color { a: 0.5, ..muted } };
        let star = mouse_area(
            container(text(if favorite { "★" } else { "☆" }).size(15).color(star_color))
                .padding(Padding::from([0, 6]))
                .center_y(Length::Fill),
        )
        .on_press(Message::ToggleFavorite(theme.id.clone()))
        .interaction(mouse::Interaction::Pointer);

        let label_color = if selected { fg } else { Color { a: 0.85, ..fg } };
        let mut label = row![text(theme.label.clone()).font(FONT).size(13).color(label_color)]
            .spacing(6)
            .align_y(Alignment::Center);
        if theme.is_light() {
            label = label.push(text(tr!("light", "hell")).font(FONT).size(10).color(muted));
        }

        let content = row![star, preview(theme), label].spacing(10).align_y(Alignment::Center);
        let hovered = picker.hovered == Some(index);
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
        let entry = container(content)
            .padding(Padding::from([0, 8]))
            .height(ROW_HEIGHT)
            .width(Length::Fill)
            .center_y(ROW_HEIGHT)
            .style(move |_| container::Style {
                background: row_bg,
                border: Border { color: row_border, width: 1.0, radius: 4.0.into() },
                ..Default::default()
            });
        rows = rows.push(
            mouse_area(entry)
                .on_press(Message::PickerSelect(index))
                .on_double_click(Message::PickerConfirm)
                .on_enter(Message::PickerHover(index, true))
                .on_exit(Message::PickerHover(index, false))
                .interaction(mouse::Interaction::Pointer),
        );
    }
    if list.is_empty() {
        rows = rows.push(
            container(text(tr!("No theme found", "Kein Theme gefunden")).font(FONT).size(13).color(muted)).padding(10),
        );
    }

    // Fills the space up to the maximum height, adapts in small windows (drop-down)
    let list_view = scrollable(rows).id(LIST).height(Length::Fill).spacing(8);

    let panel = container(column![header, filter, list_view].spacing(12))
        .padding(16)
        .width(440)
        .max_height(LIST_HEIGHT + 110.0)
        .style(move |_| container::Style {
            background: Some(Background::Color(panel_bg)),
            border: Border { color: separator, width: 1.0, radius: 8.0.into() },
            ..Default::default()
        });

    // A click next to the window cancels, clicks inside the window do not
    // Normal pointer in the window, otherwise the terminal's text pointer shows through
    let panel = mouse_area(panel).on_press(Message::Noop).interaction(mouse::Interaction::Idle);
    mouse_area(
        container(panel)
            .center(Length::Fill)
            .padding(iced::Padding { top: 44.0, right: 12.0, bottom: 12.0, left: 12.0 })
            .style(|_| container::Style {
                background: Some(Background::Color(Color { a: 0.45, ..Color::BLACK })),
                ..Default::default()
            }),
    )
    .on_press(Message::PickerCancel)
    .interaction(mouse::Interaction::Idle)
    .into()
}
