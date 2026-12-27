//! SSH window (Ctrl+Shift+H): list of hosts with search, favorites and groups,
//! plus a form to create and edit hosts.

use iced::widget::{Space, button, column, container, mouse_area, pick_list, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use crate::Message;
use crate::ssh::{self, Host, HostMeta, Key, Meta};
use crate::theme::{Theme, to_iced};
use crate::widget::FONT;

pub const SEARCH_INPUT: &str = "ssh-search";
pub const LIST: &str = "ssh-list";
pub const FORM_FIRST: &str = "ssh-form-alias";
pub const ROW_HEIGHT: f32 = 40.0;
const HEADER_HEIGHT: f32 = 26.0;
const LIST_HEIGHT: f32 = 380.0;
/// Entry "no key" in the key list
pub fn no_key_label() -> &'static str {
    tr!("None (ssh default)", "Keiner (Standard von ssh)")
}

fn favorites_label() -> &'static str {
    tr!("★ Favorites", "★ Favoriten")
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Field {
    Alias,
    HostName,
    User,
    Port,
    Group,
}

#[derive(Debug, Clone, Default)]
pub struct Form {
    /// Name of the edited host (None = new host)
    pub original: Option<String>,
    /// Connection details may be changed (not for hosts from your own ~/.ssh/config)
    pub editable: bool,
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: String,
    pub identity: Option<String>,
    pub group: String,
    pub color: Option<String>,
    pub error: Option<String>,
    /// PuTTY conversion commands shown
    pub putty_open: bool,
}

pub struct Panel {
    pub filter: String,
    pub selected: usize,
    pub hosts: Vec<Host>,
    pub keys: Vec<Key>,
    pub form: Option<Form>,
    /// Entry under the mouse (highlight only)
    pub hovered: Option<usize>,
}

enum Row<'a> {
    Header(String),
    Host(usize, &'a Host),
}

impl Panel {
    pub fn open() -> Self {
        Self {
            filter: String::new(),
            selected: 0,
            hosts: ssh::load_hosts(),
            keys: ssh::find_keys(),
            form: None,
            hovered: None,
        }
    }

    /// Hosts in display order: favorites, then groups (alphabetical), then without a group.
    /// Within each: last used first, then by name.
    pub fn ordered<'a>(&'a self, meta: &Meta) -> Vec<(Option<String>, &'a Host)> {
        let filter = self.filter.trim().to_lowercase();
        let default = HostMeta::default();
        let meta_of = |h: &Host| meta.hosts.get(&h.alias).unwrap_or(&default).clone();
        let mut list: Vec<(Option<String>, &Host, HostMeta)> = self
            .hosts
            .iter()
            .map(|h| {
                let m = meta_of(h);
                let section = if m.favorite { Some(favorites_label().to_string()) } else { m.group.clone() };
                (section, h, m)
            })
            .filter(|(section, h, _)| {
                filter.is_empty()
                    || h.alias.to_lowercase().contains(&filter)
                    || h.address().to_lowercase().contains(&filter)
                    || section.as_deref().is_some_and(|s| s.to_lowercase().contains(&filter))
            })
            .collect();
        list.sort_by(|(sa, ha, ma), (sb, hb, mb)| {
            let rank = |s: &Option<String>| match s.as_deref() {
                Some(f) if f == favorites_label() => (0, String::new()),
                Some(g) => (1, g.to_lowercase()),
                None => (2, String::new()),
            };
            rank(sa)
                .cmp(&rank(sb))
                .then(mb.last_used.unwrap_or(0).cmp(&ma.last_used.unwrap_or(0)))
                .then(ha.alias.to_lowercase().cmp(&hb.alias.to_lowercase()))
        });
        list.into_iter().map(|(s, h, _)| (s, h)).collect()
    }

    pub fn selected_host<'a>(&'a self, meta: &Meta) -> Option<&'a Host> {
        self.ordered(meta).get(self.selected).map(|(_, h)| *h)
    }

    /// Scroll position so that the selected entry stays visible.
    pub fn scroll_offset(&self, meta: &Meta) -> f32 {
        let ordered = self.ordered(meta);
        let mut y = 0.0;
        let mut section: Option<&Option<String>> = None;
        for (index, (s, _)) in ordered.iter().enumerate() {
            if section != Some(s) {
                section = Some(s);
                y += HEADER_HEIGHT;
            }
            if index == self.selected {
                break;
            }
            y += ROW_HEIGHT;
        }
        (y - (LIST_HEIGHT - ROW_HEIGHT) / 2.0).max(0.0)
    }

    pub fn form_for(&self, host: Option<&Host>, meta: &Meta) -> Form {
        match host {
            Some(h) => {
                let m = meta.hosts.get(&h.alias).cloned().unwrap_or_default();
                Form {
                    original: Some(h.alias.clone()),
                    editable: h.editable,
                    alias: h.alias.clone(),
                    hostname: h.hostname.clone().unwrap_or_default(),
                    user: h.user.clone().unwrap_or_default(),
                    port: h.port.map(|p| p.to_string()).unwrap_or_default(),
                    identity: h.identity.clone(),
                    group: m.group.unwrap_or_default(),
                    color: m.color,
                    error: None,
                    putty_open: false,
                }
            }
            None => Form { editable: true, ..Default::default() },
        }
    }
}

impl Form {
    /// Checks the input and returns the host.
    pub fn validate(&self, existing: &[Host]) -> Result<Host, String> {
        let alias = self.alias.trim();
        if alias.is_empty() {
            return Err(tr!("Please enter a name", "Bitte einen Namen eingeben").into());
        }
        if alias.contains(char::is_whitespace) || alias.contains(['*', '?', '!', '#']) {
            return Err(tr!(
                "The name must not contain spaces or the characters * ? ! #",
                "Der Name darf keine Leerzeichen und keine Zeichen * ? ! # enthalten"
            )
            .into());
        }
        if self.original.as_deref() != Some(alias) && existing.iter().any(|h| h.alias == alias) {
            return Err(trf!("A host \"{alias}\" already exists", "Einen Host \"{alias}\" gibt es schon"));
        }
        if self.editable && self.hostname.trim().is_empty() {
            return Err(tr!(
                "Please enter the address (IP or hostname)",
                "Bitte die Adresse (IP oder Hostname) eingeben"
            )
            .into());
        }
        let port = match self.port.trim() {
            "" => None,
            p => Some(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or(tr!(
                "The port must be a number from 1 to 65535",
                "Der Port muss eine Zahl von 1 bis 65535 sein"
            ))?),
        };
        let filled = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        Ok(Host {
            alias: alias.to_string(),
            hostname: filled(&self.hostname),
            user: filled(&self.user),
            port,
            identity: self.identity.clone(),
            editable: self.editable,
        })
    }
}

/// Color of a host from the theme (adapts to every theme).
pub fn color_of(name: Option<&str>, theme: &Theme) -> Option<Color> {
    let rgb = match name? {
        "red" => theme.ansi[1],
        "orange" => theme.sync,
        "yellow" => theme.ansi[3],
        "green" => theme.ansi[2],
        "cyan" => theme.ansi[6],
        "blue" => theme.ansi[4],
        "purple" => theme.ansi[5],
        _ => return None,
    };
    Some(to_iced(rgb))
}

pub fn panel_style(ui: &Theme) -> impl Fn(&iced::Theme) -> container::Style {
    let bg = to_iced(ui.chrome);
    let border = to_iced(ui.separator);
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        border: Border { color: border, width: 1.0, radius: 8.0.into() },
        ..Default::default()
    }
}

pub fn overlay<'a>(content: Element<'a, Message>, on_outside: Message) -> Element<'a, Message> {
    // A click next to the window closes it, clicks inside the window do not
    // Normal pointer in the window, otherwise the terminal's text pointer shows through
    let content = mouse_area(content).on_press(Message::Noop).interaction(mouse::Interaction::Idle);
    mouse_area(
        container(content)
            .center(Length::Fill)
            .padding(iced::Padding { top: 44.0, right: 12.0, bottom: 12.0, left: 12.0 })
            .style(|_| container::Style {
                background: Some(Background::Color(Color { a: 0.45, ..Color::BLACK })),
                ..Default::default()
            }),
    )
    .on_press(on_outside)
    .interaction(mouse::Interaction::Idle)
    .into()
}

fn small_button<'a>(label: &'a str, message: Message, ui: &Theme, primary: bool) -> Element<'a, Message> {
    let accent = to_iced(ui.accent);
    let fg = to_iced(ui.foreground);
    let bg = to_iced(ui.background);
    button(text(label).font(FONT).size(12))
        .padding(Padding::from([5, 12]))
        .on_press(message)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if primary {
                    Color { a: if hovered { 0.35 } else { 0.22 }, ..accent }
                } else if hovered {
                    Color { a: 0.8, ..bg }
                } else {
                    bg
                })),
                text_color: fg,
                border: Border {
                    color: if primary { accent } else { Color { a: 0.4, ..fg } },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

pub fn view<'a>(panel: &'a Panel, meta: &'a Meta, ui: &'a Theme) -> Element<'a, Message> {
    if let Some(form) = &panel.form {
        return form_view(form, &panel.keys, ui);
    }
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);
    let accent = to_iced(ui.accent);

    let header = column![
        text(tr!("SSH connections", "SSH-Verbindungen")).font(FONT).size(15).color(fg),
        text(tr!(
            if cfg!(target_os = "macos") {
                "Enter: new tab · ⌘↩: side by side · ⌘N: new · ⌘E: edit · Esc"
            } else {
                "Enter: new tab · Ctrl+Enter: side by side · Ctrl+N: new · Ctrl+E: edit · Esc"
            },
            if cfg!(target_os = "macos") {
                "Enter: neuer Tab · ⌘↩: daneben · ⌘N: neu · ⌘E: bearbeiten · Esc"
            } else {
                "Enter: neuer Tab · Strg+Enter: daneben · Strg+N: neu · Strg+E: bearbeiten · Esc"
            }
        ))
        .font(FONT)
        .size(11)
        .color(muted),
    ]
    .spacing(4);

    let search = text_input(tr!("Search …", "Suchen …"), &panel.filter)
        .id(SEARCH_INPUT)
        .on_input(Message::SshFilter)
        .font(FONT)
        .size(13)
        .padding(Padding::from([6, 10]));

    let ordered = panel.ordered(meta);
    let mut rows: Vec<Row> = Vec::new();
    let mut last_section: Option<&Option<String>> = None;
    for (index, (section, host)) in ordered.iter().enumerate() {
        if last_section != Some(section) {
            last_section = Some(section);
            rows.push(Row::Header(section.clone().unwrap_or_else(|| tr!("No group", "Ohne Gruppe").to_string())));
        }
        rows.push(Row::Host(index, host));
    }

    let mut list = column![].spacing(0);
    for row_item in rows {
        match row_item {
            Row::Header(title) => {
                list = list.push(
                    container(text(title).font(FONT).size(11).color(muted))
                        .padding(Padding::from([0, 8]))
                        .height(HEADER_HEIGHT)
                        .align_y(Alignment::End),
                );
            }
            Row::Host(index, host) => {
                let m = meta.hosts.get(&host.alias).cloned().unwrap_or_default();
                let selected = index == panel.selected;
                let dot_color = color_of(m.color.as_deref(), ui).unwrap_or(Color { a: 0.25, ..muted });
                let star_color = if m.favorite { to_iced(ui.sync) } else { Color { a: 0.5, ..muted } };
                let star = mouse_area(
                    container(text(if m.favorite { "★" } else { "☆" }).size(15).color(star_color))
                        .padding(Padding::from([0, 6]))
                        .center_y(Length::Fill),
                )
                .on_press(Message::SshToggleFavorite(host.alias.clone()))
                .interaction(mouse::Interaction::Pointer);
                let dot = container(Space::new().width(10).height(10)).style(move |_| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: Border { radius: 5.0.into(), ..Default::default() },
                    ..Default::default()
                });
                let names = column![
                    text(host.alias.clone()).font(FONT).size(13).color(fg),
                    text(host.address()).font(FONT).size(11).color(muted),
                ]
                .spacing(1);
                let last = text(m.last_used.map(ssh::ago).unwrap_or_default()).font(FONT).size(11).color(muted);
                let content = row![star, dot, names, Space::new().width(Length::Fill), last]
                    .spacing(10)
                    .align_y(Alignment::Center);
                let hovered = panel.hovered == Some(index);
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
                    mouse_area(entry)
                        .on_press(Message::SshSelect(index))
                        .on_double_click(Message::SshConnect { split: false })
                        .on_enter(Message::SshHover(index, true))
                        .on_exit(Message::SshHover(index, false))
                        .interaction(mouse::Interaction::Pointer),
                );
            }
        }
    }
    if ordered.is_empty() {
        let message = if panel.hosts.is_empty() {
            tr!(
                "No hosts yet. Add one with \"New host\" or in ~/.ssh/config.",
                "Noch keine Hosts. Mit \"Neuer Host\" anlegen oder in ~/.ssh/config eintragen."
            )
        } else {
            tr!("No host found", "Kein Host gefunden")
        };
        list = list.push(container(text(message).font(FONT).size(13).color(muted)).padding(10));
    }

    let buttons = row![
        small_button(tr!("+ New host", "+ Neuer Host"), Message::SshNew, ui, false),
        small_button(tr!("Edit", "Bearbeiten"), Message::SshEdit, ui, false),
        Space::new().width(Length::Fill),
        small_button(tr!("Connect", "Verbinden"), Message::SshConnect { split: false }, ui, true),
    ]
    .spacing(8);

    let panel_view = container(
        column![header, search, scrollable(list).id(LIST).height(Length::Fill).spacing(8), buttons].spacing(12),
    )
    .padding(16)
    .width(520)
    .max_height(LIST_HEIGHT + 160.0)
    .style(panel_style(ui));

    overlay(panel_view.into(), Message::SshClose)
}

fn labeled<'a>(label: &'a str, field: Element<'a, Message>, muted: Color) -> Element<'a, Message> {
    column![text(label).font(FONT).size(11).color(muted), field].spacing(3).into()
}

fn form_view<'a>(form: &'a Form, keys: &'a [Key], ui: &'a Theme) -> Element<'a, Message> {
    let fg = to_iced(ui.foreground);
    let muted = to_iced(ui.muted);

    let input = |id: Option<&'static str>, placeholder: &'a str, value: &'a str, field: Field, enabled: bool| {
        let mut input = text_input(placeholder, value).font(FONT).size(13).padding(Padding::from([6, 10]));
        if let Some(id) = id {
            input = input.id(id);
        }
        if enabled {
            input = input.on_input(move |v| Message::SshForm(field, v)).on_submit(Message::SshSave);
        }
        input
    };

    let title =
        if form.original.is_some() { tr!("Edit host", "Host bearbeiten") } else { tr!("New host", "Neuer Host") };
    let mut content = column![text(title).font(FONT).size(15).color(fg)].spacing(10);
    if !form.editable {
        content = content.push(
            text(tr!(
                "Defined in your ~/.ssh/config. Change the connection details there; group and color still apply.",
                "Steht in deiner ~/.ssh/config. Verbindungsdaten bitte dort ändern, Gruppe und Farbe gelten trotzdem."
            ))
            .font(FONT)
            .size(11)
            .color(muted),
        );
    }

    content = content.push(labeled(
        tr!("Name (what ssh calls the host, e.g. pve01)", "Name (so heißt der Host bei ssh, z. B. pve01)"),
        input(Some(FORM_FIRST), "pve01", &form.alias, Field::Alias, form.editable).into(),
        muted,
    ));
    content = content.push(
        row![
            container(labeled(
                tr!("Address (IP or hostname)", "Adresse (IP oder Hostname)"),
                input(None, "192.168.1.10", &form.hostname, Field::HostName, form.editable).into(),
                muted
            ))
            .width(Length::FillPortion(3)),
            container(labeled("Port", input(None, "22", &form.port, Field::Port, form.editable).into(), muted))
                .width(Length::FillPortion(1)),
        ]
        .spacing(10),
    );
    content = content.push(labeled(
        tr!("User", "Benutzer"),
        input(None, "root", &form.user, Field::User, form.editable).into(),
        muted,
    ));

    // Key: choose from ~/.ssh (only the path is stored)
    let mut options: Vec<String> = vec![no_key_label().to_string()];
    // PuTTY keys can't be used by ssh: not offered, only a conversion hint below
    options.extend(keys.iter().filter(|k| !k.putty).map(|k| k.path.clone()));
    let current = match &form.identity {
        Some(path) => path.clone(),
        None => no_key_label().to_string(),
    };
    let key_field: Element<'a, Message> = if form.editable {
        pick_list(options, Some(current.clone()), Message::SshKey).font(FONT).text_size(13).width(Length::Fill).into()
    } else {
        text(current.clone()).font(FONT).size(13).color(fg).into()
    };
    content = content.push(labeled(tr!("Key", "Schlüssel"), key_field, muted));
    let selected_putty = keys.iter().find(|k| Some(&k.path) == form.identity.as_ref() && k.putty);
    let putty: Vec<&ssh::Key> = match selected_putty {
        Some(key) => vec![key],
        None if form.editable => keys.iter().filter(|k| k.putty).collect(),
        None => Vec::new(),
    };
    if !putty.is_empty() {
        let commands: Vec<String> = putty
            .iter()
            .map(|k| format!("puttygen {} -O private-openssh -o {}", k.path, k.path.trim_end_matches(".ppk")))
            .collect();
        // One short line; the commands only after a click (they can fill half the window)
        let summary = if selected_putty.is_some() {
            tr!(
                "PuTTY key: ssh can't use it, convert it once",
                "PuTTY-Schlüssel: ssh kann ihn nicht nutzen, einmal umwandeln"
            )
            .to_string()
        } else if commands.len() == 1 {
            tr!("1 PuTTY key found, not usable by ssh", "1 PuTTY-Schlüssel gefunden, für ssh nicht nutzbar").to_string()
        } else {
            let n = commands.len();
            trf!("{n} PuTTY keys found, not usable by ssh", "{n} PuTTY-Schlüssel gefunden, für ssh nicht nutzbar")
        };
        let arrow = if form.putty_open { "▾" } else { "▸" };
        let action = if form.putty_open { tr!("hide", "ausblenden") } else { tr!("convert", "umwandeln") };
        let warn = to_iced(ui.sync);
        content = content.push(
            iced::widget::mouse_area(text(format!("{summary} · {action} {arrow}")).font(FONT).size(11).color(warn))
                .on_press(Message::SshTogglePutty)
                .interaction(iced::mouse::Interaction::Pointer),
        );
        if form.putty_open {
            let help = tr!(
                "Run once in a terminal, then the new key shows up in the list:",
                "Einmal im Terminal ausführen, dann steht der neue Schlüssel in der Liste:"
            );
            content = content.push(text(format!("{help}\n{}", commands.join("\n"))).font(FONT).size(11).color(muted));
        }
    }

    content = content.push(labeled(
        tr!("Group (e.g. Homelab, Production)", "Gruppe (z. B. Homelab, Produktion)"),
        input(None, "Homelab", &form.group, Field::Group, true).into(),
        muted,
    ));

    // Color
    let mut colors = row![].spacing(8).align_y(Alignment::Center);
    let none_selected = form.color.is_none();
    colors = colors.push(
        mouse_area(
            container(text("–").font(FONT).size(13).color(muted)).width(24).height(24).center_x(24).center_y(24).style(
                move |_| container::Style {
                    border: Border {
                        color: if none_selected { fg } else { Color { a: 0.3, ..muted } },
                        width: if none_selected { 2.0 } else { 1.0 },
                        radius: 12.0.into(),
                    },
                    ..Default::default()
                },
            ),
        )
        .on_press(Message::SshColor(None))
        .interaction(mouse::Interaction::Pointer),
    );
    for name in ssh::COLORS {
        let color = color_of(Some(name), ui).unwrap_or(fg);
        let selected = form.color.as_deref() == Some(*name);
        colors = colors.push(
            mouse_area(container(Space::new().width(24).height(24)).style(move |_| container::Style {
                background: Some(Background::Color(color)),
                border: Border {
                    color: if selected { fg } else { Color::TRANSPARENT },
                    width: 2.0,
                    radius: 12.0.into(),
                },
                ..Default::default()
            }))
            .on_press(Message::SshColor(Some(name.to_string())))
            .interaction(mouse::Interaction::Pointer),
        );
    }
    content = content.push(labeled(
        tr!(
            "Color (tab and frame, e.g. red for important servers)",
            "Farbe (Tab und Rahmen, z. B. Rot für wichtige Server)"
        ),
        colors.into(),
        muted,
    ));

    if let Some(error) = &form.error {
        content = content.push(text(error.clone()).font(FONT).size(12).color(to_iced(ui.ansi[1])));
    }

    let mut buttons = row![].spacing(8);
    if form.original.is_some() && form.editable {
        buttons = buttons.push(small_button(tr!("Delete", "Löschen"), Message::SshDelete, ui, false));
    }
    buttons = buttons
        .push(Space::new().width(Length::Fill))
        .push(small_button(tr!("Cancel", "Abbrechen"), Message::SshCancelForm, ui, false))
        .push(small_button(tr!("Save", "Speichern"), Message::SshSave, ui, true));
    content = content.push(buttons);

    // In the low drop-down the form can be scrolled
    let panel =
        container(scrollable(content).height(Length::Shrink).spacing(10)).padding(16).width(480).style(panel_style(ui));
    overlay(panel.into(), Message::SshCancelForm)
}
