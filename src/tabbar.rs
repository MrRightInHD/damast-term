//! The tab bar: flat, thin lines, accent on the active tab.

use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{Space, column, container, mouse_area, row, scrollable, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use crate::Message;
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const RENAME_INPUT: &str = "tab-rename";
pub const BAR_HEIGHT: f32 = 34.0;
pub const SCROLL_ID: &str = "tab-scroll";
const MIN_TAB: f32 = 120.0;
const MAX_TAB: f32 = 240.0;
const PLUS_WIDTH: f32 = 42.0;
/// Approximate advance of one character at size 13
const CHAR_WIDTH: f32 = 7.9;

/// All tabs share one width: as wide as fits, between MIN_TAB and MAX_TAB.
/// Equal widths also keep tab dragging calm.
pub fn tab_width(count: usize, window_width: f32) -> f32 {
    let room = (window_width - PLUS_WIDTH).max(MIN_TAB);
    (room / count.max(1) as f32 - 1.0).clamp(MIN_TAB, MAX_TAB)
}

/// Horizontal scroll offset that keeps the active tab in view (centered when possible)
pub fn scroll_offset(active: usize, count: usize, window_width: f32) -> f32 {
    let width = tab_width(count, window_width) + 1.0;
    let visible = (window_width - PLUS_WIDTH).max(MIN_TAB);
    let total = width * count as f32;
    if total <= visible {
        return 0.0;
    }
    let centered = active as f32 * width - (visible - width) / 2.0;
    centered.clamp(0.0, total - visible)
}

pub struct TabInfo {
    pub label: String,
    pub sync: bool,
    /// Color if ssh runs in the tab's active pane
    pub ssh: Option<Color>,
    /// What happened in the background
    pub badge: Option<Badge>,
    /// Color from a hook (takes precedence over the SSH color)
    pub color: Option<Color>,
}

/// Notice on background tabs (most important first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Badge {
    /// New output
    Activity,
    /// Command finished successfully
    Done,
    /// Program beeped or sent a notification
    Bell,
    /// Command finished with an error
    Failed,
}

pub struct BarState<'a> {
    pub tabs: Vec<TabInfo>,
    pub active: usize,
    pub hovered: Option<usize>,
    pub renaming: Option<(usize, &'a str)>,
    pub window_width: f32,
    /// Tab being dragged and its left edge in strip coordinates
    pub drag: Option<(usize, f32)>,
}

/// Left edge of a tab in strip coordinates (the strip scrolls, see scroll_offset)
pub fn tab_left(index: usize, count: usize, window_width: f32) -> f32 {
    index as f32 * (tab_width(count, window_width) + 1.0)
}

/// Slot the dragged tab belongs in: it moves past a neighbor once it covers half of it
pub fn drop_index(left: f32, count: usize, window_width: f32) -> usize {
    let slot = tab_width(count, window_width) + 1.0;
    ((left / slot).round().max(0.0) as usize).min(count.saturating_sub(1))
}

fn shorten(label: &str, max: usize) -> String {
    let max = max.max(2);
    if label.chars().count() > max {
        let mut s: String = label.chars().take(max - 1).collect();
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
    // The active tab stands out like in Konsole: own opaque background, a little
    // lighter than the terminal, with a strong line on top
    let active_bg = {
        let b = Color { a: 1.0, ..background };
        Color::from_rgb(b.r + (fg.r - b.r) * 0.08, b.g + (fg.g - b.g) * 0.08, b.b + (fg.b - b.b) * 0.08)
    };

    let mut tabs = row![].height(Length::Fill).align_y(Alignment::Center);
    let count = bar.tabs.len();
    let tab_w = tab_width(count, bar.window_width);

    let mut floating: Option<iced::widget::Stack<'a, Message>> = None;
    for (index, tab) in bar.tabs.iter().enumerate() {
        let is_active = index == bar.active;
        let is_hovered = bar.hovered == Some(index);

        let label: Element<'a, Message> = match bar.renaming {
            Some((i, value)) if i == index => text_input(tr!("Tab name", "Tab-Name"), value)
                .id(RENAME_INPUT)
                .on_input(Message::RenameChanged)
                .on_submit(Message::RenameSubmit)
                .font(FONT)
                .size(13)
                .width(Length::Fill)
                .padding(Padding::from([2, 6]))
                .into(),
            _ => {
                // Room for the label: tab minus padding, close button and chips
                let chips = 40.0 * (tab.ssh.is_some() as u8 + tab.sync as u8) as f32
                    + if tab.badge.is_some() { 18.0 } else { 0.0 };
                let room = tab_w - 28.0 - 24.0 - chips;
                let max_chars = (room / CHAR_WIDTH).floor().max(2.0) as usize;
                container(
                    text(shorten(&tab.label, max_chars))
                        .font(FONT)
                        .size(13)
                        .wrapping(text::Wrapping::None)
                        .color(if is_active { fg } else { muted }),
                )
                .width(Length::Fill)
                .clip(true)
                .into()
            }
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
            Some(Background::Color(active_bg))
        } else if is_hovered {
            Some(Background::Color(hover_bg))
        } else {
            None
        };

        let body = container(content)
            .padding(Padding::from([0, 14]))
            .width(tab_w)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style { background: tab_bg, ..Default::default() });

        // Accent line at the top of the active tab (lies above the tab)
        // SSH tabs always carry their color, strong on the active tab
        let marker_color = match (tab.color.or(tab.ssh), is_active) {
            (Some(color), true) => color,
            (Some(color), false) => Color { a: 0.5, ..color },
            (None, true) => accent,
            (None, false) => Color::TRANSPARENT,
        };
        let marker_height = if is_active { 3 } else { 2 };
        let marker =
            container(Space::new().width(Length::Fill).height(marker_height)).width(Length::Fill).style(move |_| {
                container::Style { background: Some(Background::Color(marker_color)), ..Default::default() }
            });

        let tab_view = stack![body, container(marker).width(Length::Fill).height(Length::Fill).align_top(Length::Fill)]
            .width(tab_w)
            .height(Length::Fill);

        let dragged = bar.drag.is_some_and(|(i, _)| i == index);
        if dragged {
            // The dragged tab is drawn floating above; its slot stays free
            tabs = tabs.push(Space::new().width(tab_w).height(Length::Fill));
            floating = Some(tab_view);
        } else {
            tabs = tabs.push(
                mouse_area(tab_view)
                    .on_press(Message::TabPressed(index))
                    .on_move(move |p| Message::TabPointer(index, p.x))
                    .on_double_click(Message::StartRename(index))
                    .on_middle_press(Message::CloseTab(index))
                    .on_enter(Message::TabHovered(Some(index)))
                    .on_exit(Message::TabHovered(None)),
            );
        }
        // Thin divider between tabs
        tabs =
            tabs.push(container(Space::new().width(1).height(18)).style(move |_| container::Style {
                background: Some(Background::Color(separator)),
                ..Default::default()
            }));
    }

    let plus = mouse_area(
        container(text("+").font(FONT).size(18).color(muted))
            .width(PLUS_WIDTH)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(Message::NewTab);

    // Tabs scroll sideways when they don't fit; "+" stays outside and always visible
    let visible = ((tab_w + 1.0) * count as f32).min((bar.window_width - PLUS_WIDTH).max(MIN_TAB));
    let total = (tab_w + 1.0) * count as f32;
    let strip_content: Element<'a, Message> = match (floating, bar.drag) {
        (Some(tab), Some((_, left))) => {
            let left = left.clamp(0.0, (total - tab_w - 1.0).max(0.0));
            stack![tabs, row![Space::new().width(left), tab].height(Length::Fill)].into()
        }
        _ => tabs.into(),
    };
    let tab_strip = scrollable(strip_content)
        .id(SCROLL_ID)
        .direction(Direction::Horizontal(Scrollbar::new().width(0).scroller_width(0)))
        .width(visible)
        .height(Length::Fill);
    // Mouse wheel over the bar switches tabs
    let strip = mouse_area(row![tab_strip, plus].height(Length::Fill)).on_scroll(Message::TabBarScroll);

    let bar_row = container(strip)
        .width(Length::Fill)
        .height(BAR_HEIGHT)
        .style(move |_| container::Style { background: Some(Background::Color(chrome)), ..Default::default() });

    let bottom_line = container(Space::new().width(Length::Fill).height(1))
        .style(move |_| container::Style { background: Some(Background::Color(separator)), ..Default::default() });

    column![bar_row, bottom_line].into()
}
