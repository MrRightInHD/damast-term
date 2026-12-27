//! The terminal widget: draws the cell grid and handles
//! keyboard, mouse, selection, clipboard and resizing.

use std::cell::Cell as StdCell;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Line, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::Match;
use alacritty_terminal::term::{TermMode, point_to_viewport};
use alacritty_terminal::vte::ansi::CursorShape;
use iced::advanced::clipboard::Kind as ClipboardKind;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::{self, Cursor};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::alignment::Vertical;
use iced::font::{Style as FontStyle, Weight};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size};

use std::collections::HashMap;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor};

use crate::Message;
use crate::blocks::{self, Mark};
use crate::graphics;
use crate::highlight::{self as hl, Class};
use crate::history::{self, History};
use crate::input;
use crate::shell::ShellKind;
use crate::shortcuts::{self, Action};
use crate::terminal::{GridSize, Jump, Terminal};
use crate::theme::{Theme, dim, to_iced};

/// Width of the divider between panes.
pub const SPLIT_GAP: f32 = 4.0;

/// Built-in font (always available, also used for the UI).
pub const FONT: Font = Font::with_name("JetBrains Mono");

/// Display settings from the config.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub font: Font,
    pub font_size: f32,
    pub line_height: f32,
    pub padding: f32,
    /// Blink phase: false = blinking cursor currently invisible
    pub blink_on: bool,
    /// Color the input
    pub highlight_input: bool,
    /// Suggestions from history
    pub autosuggest: bool,
}

/// Highlighting of a pane, so that it is always clear where you type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Highlight {
    /// Only one pane in the tab, no frame needed
    None,
    /// Several panes: the active pane gets an accent frame
    Focus,
    /// Sync active: all panes get a sync frame
    Sync,
}

pub struct TerminalView<'a> {
    terminal: &'a Terminal,
    theme: &'a Theme,
    style: Style,
    /// This pane receives the keyboard input
    active: bool,
    highlight: Highlight,
    history: &'a History,
    /// Host and color if ssh runs in this pane
    ssh: Option<(String, Color)>,
    /// Search matches and current match
    search: Option<(&'a [Match], Option<usize>)>,
    /// AI switched on (then "explain" next to failed commands)
    ai: bool,
    /// AI bar open: Esc closes it and does not go to the shell
    ai_bar: bool,
}

impl<'a> TerminalView<'a> {
    pub fn new(
        terminal: &'a Terminal,
        theme: &'a Theme,
        style: Style,
        active: bool,
        highlight: Highlight,
        history: &'a History,
    ) -> Self {
        Self { terminal, theme, style, active, highlight, history, ssh: None, search: None, ai: false, ai_bar: false }
    }

    pub fn ssh(mut self, ssh: Option<(String, Color)>) -> Self {
        self.ssh = ssh;
        self
    }

    pub fn ai(mut self, enabled: bool, bar_open: bool) -> Self {
        self.ai = enabled;
        self.ai_bar = bar_open;
        self
    }

    pub fn search(mut self, search: Option<(&'a [Match], Option<usize>)>) -> Self {
        self.search = search;
        self
    }
}

/// What to do at the current input line (colors and suggestion).
#[derive(Default)]
struct InputInfo {
    /// Key: (line, column) in the grid
    classes: HashMap<(i32, usize), Class>,
    suggestion: Option<String>,
}

/// Determines highlighting and suggestion for the current input.
fn input_info<T: EventListener>(term: &Term<T>, view: &TerminalView<'_>, with_classes: bool) -> InputInfo {
    let mut info = InputInfo::default();
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return info;
    }
    let shell = view.terminal.shell();
    if !shell.prompt_active || shell.kind == Some(ShellKind::Fish) {
        return info;
    }
    let Some(start) = blocks::input_start(term, shell.current) else { return info };
    let cells = blocks::input_cells(term, start);
    let cursor = term.grid().cursor.point;
    let cwd = view.terminal.current_dir();

    if with_classes && view.style.highlight_input && !cells.is_empty() {
        let text: Vec<char> = cells.iter().map(|(_, c)| *c).collect();
        let fallback_path = std::env::var("PATH").unwrap_or_default();
        let ctx = hl::Context {
            names: &shell.names,
            path: shell.path.as_deref().unwrap_or(&fallback_path),
            cwd: cwd.clone(),
        };
        let classes = hl::classify(&text, &ctx);
        info.classes = cells.iter().map(|(p, _)| (p.line.0, p.column.0)).zip(classes).collect();
    }
    drop(shell);

    // Suggest only if the cursor is at the end of the input
    let at_end = cells.last().is_none_or(|(p, _)| *p < cursor);
    if view.style.autosuggest && at_end && term.grid().display_offset() == 0 {
        let typed: String = cells.iter().filter(|(p, _)| *p < cursor).map(|(_, c)| *c).collect();
        info.suggestion = view.history.suggest(&typed, cwd.as_deref());
    }
    info
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Metrics {
    font: Font,
    font_size: f32,
    line_height: f32,
    cell_width: f32,
    cell_height: f32,
}

#[derive(Default)]
struct State {
    metrics: StdCell<Option<Metrics>>,
    /// Does the window have focus?
    window_focused: bool,
    modifiers: Modifiers,
    last_click: Option<mouse::Click>,
    selecting: bool,
    /// Mouse button currently reported to a program (vim, btop ...)
    reported_button: Option<u8>,
    last_report_cell: Option<(usize, usize)>,
    scroll_pixels: f32,
    /// Last drawn "explain" badges: area and prompt
    explain_badges: std::cell::RefCell<Vec<(Rectangle, u64)>>,
}

impl State {
    fn new() -> Self {
        Self { window_focused: true, ..Default::default() }
    }
}

/// Measures the cell size of the font (once per font size).
fn metrics(state: &State, style: &Style) -> Metrics {
    let (font, font_size, line_height) = (style.font, style.font_size, style.line_height);
    if let Some(m) = state.metrics.get()
        && m.font == font
        && m.font_size == font_size
        && m.line_height == line_height
    {
        return m;
    }
    let sample = "M".repeat(100);
    let paragraph = <iced::Renderer as text::Renderer>::Paragraph::with_text(text::Text {
        content: sample.as_str(),
        bounds: Size::INFINITE,
        size: Pixels(font_size),
        line_height: text::LineHeight::Relative(1.0),
        font,
        align_x: text::Alignment::Left,
        align_y: Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    });
    let cell_width = (paragraph.min_bounds().width / 100.0).max(1.0);
    let cell_height = (font_size * line_height).round().max(1.0);
    let m = Metrics { font, font_size, line_height, cell_width, cell_height };
    crate::debug_log!("cell size {cell_width:.2} x {cell_height:.2} at font size {font_size} ({:?})", font);
    state.metrics.set(Some(m));
    m
}

/// Characters merged with the same style into one piece of text.
/// The built-in font is guaranteed to have these at cell width.
fn is_run_char(c: char) -> bool {
    matches!(c as u32, 0x20..=0x7e | 0xa0..=0x17f)
}

impl TerminalView<'_> {
    fn id(&self) -> u64 {
        self.terminal.id
    }

    fn grid_size(&self, bounds: Rectangle, m: Metrics) -> GridSize {
        let padding = self.style.padding;
        let columns = ((bounds.width - 2.0 * padding) / m.cell_width).floor().max(1.0) as usize;
        let lines = ((bounds.height - 2.0 * padding) / m.cell_height).floor().max(1.0) as usize;
        GridSize { columns, lines, cell_width: m.cell_width, cell_height: m.cell_height }
    }

    /// Pixel position -> (line, column, half of the cell) in the visible area.
    fn cell_at(&self, bounds: Rectangle, m: Metrics, position: Point) -> (usize, usize, Side) {
        let size = self.terminal.size();
        let x = (position.x - bounds.x - self.style.padding).max(0.0);
        let y = (position.y - bounds.y - self.style.padding).max(0.0);
        let column = ((x / m.cell_width) as usize).min(size.columns.saturating_sub(1));
        let line = ((y / m.cell_height) as usize).min(size.lines.saturating_sub(1));
        let side = if x % m.cell_width < m.cell_width / 2.0 { Side::Left } else { Side::Right };
        (line, column, side)
    }

    /// Reports a mouse click/movement to the program in the terminal.
    fn report_mouse(&self, mode: TermMode, button: u8, mods: Modifiers, line: usize, column: usize, pressed: bool) {
        let mut code = button;
        if mods.shift() {
            code += 4;
        }
        if mods.alt() {
            code += 8;
        }
        if mods.control() {
            code += 16;
        }
        if mode.contains(TermMode::SGR_MOUSE) {
            let suffix = if pressed { 'M' } else { 'm' };
            self.terminal.write(format!("\x1b[<{code};{};{}{suffix}", column + 1, line + 1).into_bytes());
        } else {
            // Classic X10 format: release = button 3, coordinates max. 223
            let code = if pressed { code } else { 3 + (code & !3) };
            let x = (column + 1).min(223) as u8 + 32;
            let y = (line + 1).min(223) as u8 + 32;
            self.terminal.write(vec![0x1b, b'[', b'M', 32 + code, x, y]);
        }
    }

    fn handle_key(
        &self,
        key: &Key,
        text: Option<&str>,
        mods: Modifiers,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        let mode = self.terminal.mode();
        let lines = self.terminal.size().lines as i32;

        // AI bar open: Esc only closes the bar (no Esc to the shell)
        if self.ai_bar && matches!(key, Key::Named(Named::Escape)) && mods.is_empty() {
            return true;
        }

        // Accept the suggestion (before the shortcuts, because Alt+Right would otherwise
        // switch panes): Right/End accepts all, Alt/Ctrl+Right one word.
        // Without a suggestion the keys have their normal function.
        let accept = match key {
            Key::Named(Named::ArrowRight | Named::End) if mods.is_empty() => Some(false),
            Key::Named(Named::ArrowRight) if mods == Modifiers::ALT || mods == Modifiers::CTRL => Some(true),
            _ => None,
        };
        if let Some(word_only) = accept {
            let suggestion = {
                let term = self.terminal.lock();
                input_info(&*term, self, false).suggestion
            };
            if let Some(suggestion) = suggestion {
                let text = if word_only { history::next_word(&suggestion) } else { suggestion.as_str() };
                shell.publish(Message::Input(self.id(), text.as_bytes().to_vec()));
                return true;
            }
        }

        // Damast's shortcuts. Ctrl+Enter only for "# description" (otherwise a normal Enter)
        let action = shortcuts::lookup(key, mods).filter(|action| {
            *action != Action::AiCommand
                || (self.ai
                    && !mode.contains(TermMode::ALT_SCREEN)
                    && self.terminal.typed_command().trim_start().starts_with('#'))
        });
        if let Some(action) = action {
            crate::debug_log!("shortcut: {action:?}");
            match action {
                Action::Copy => {
                    // Selected text takes precedence, otherwise the output of the selected block
                    let text = self
                        .terminal
                        .selection_text()
                        .or_else(|| self.terminal.selected_block().and_then(|id| self.terminal.block_output(id)));
                    if let Some(text) = text {
                        clipboard.write(ClipboardKind::Standard, text);
                    }
                }
                Action::CopyCommand => {
                    if let Some(text) = self.terminal.selected_block().and_then(|id| self.terminal.block_command(id)) {
                        clipboard.write(ClipboardKind::Standard, text);
                    }
                }
                Action::PrevBlock | Action::NextBlock => {
                    let direction = if action == Action::PrevBlock { Jump::Previous } else { Jump::Next };
                    self.terminal.set_selected_block(self.terminal.jump(direction));
                }
                Action::Paste => match clipboard.read(ClipboardKind::Standard) {
                    Some(text) => {
                        crate::debug_log!("paste: {} characters from the clipboard", text.chars().count());
                        shell.publish(Message::Paste(self.id(), text));
                    }
                    None => crate::debug_log!("paste: the clipboard gave no text"),
                },
                other => shell.publish(Message::Action(other)),
            }
            return true;
        }

        // Scroll the history (not in full-screen programs like vim)
        if mods.shift() && !mods.control() && !mods.alt() && !mode.contains(TermMode::ALT_SCREEN) {
            let scroll = match key {
                Key::Named(Named::PageUp) => Some(Scroll::Delta(lines - 1)),
                Key::Named(Named::PageDown) => Some(Scroll::Delta(-(lines - 1))),
                Key::Named(Named::Home) => Some(Scroll::Top),
                Key::Named(Named::End) => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                self.terminal.scroll(scroll);
                return true;
            }
        }

        // "before" hooks: Enter goes to the shell only after the check (and confirmation if needed)
        if crate::hooks::has_before()
            && mods.is_empty()
            && matches!(key, Key::Named(Named::Enter))
            && !mode.contains(TermMode::ALT_SCREEN)
        {
            self.terminal.set_selected_block(None);
            shell.publish(Message::EnterPressed(self.id(), self.terminal.typed_command()));
            return true;
        }

        if let Some(bytes) = input::encode(key, text, mods, mode) {
            self.terminal.set_selected_block(None);
            shell.publish(Message::Input(self.id(), bytes));
            return true;
        }
        false
    }

    fn handle_scroll(
        &self,
        state: &mut State,
        delta: mouse::ScrollDelta,
        m: Metrics,
        position: Option<(usize, usize)>,
        shell: &mut Shell<'_, Message>,
    ) {
        let lines = match delta {
            mouse::ScrollDelta::Lines { y, .. } => {
                state.scroll_pixels = 0.0;
                (y * 3.0).round() as i32
            }
            mouse::ScrollDelta::Pixels { y, .. } => {
                state.scroll_pixels += y;
                let lines = (state.scroll_pixels / m.cell_height).trunc();
                state.scroll_pixels -= lines * m.cell_height;
                lines as i32
            }
        };
        if lines == 0 {
            return;
        }

        // Ctrl+wheel zooms (Cmd+wheel on macOS)
        if state.modifiers.command() {
            shell.publish(Message::Action(if lines > 0 { Action::ZoomIn } else { Action::ZoomOut }));
            return;
        }

        let mode = self.terminal.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !state.modifiers.shift() {
            let (line, column) = position.unwrap_or((0, 0));
            let button = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.unsigned_abs().min(10) {
                self.report_mouse(mode, button, state.modifiers, line, column, true);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !state.modifiers.shift() {
            // Programs without mouse support (less, man ...) get arrow keys
            let key = if lines > 0 { Named::ArrowUp } else { Named::ArrowDown };
            let bytes = input::encode(&Key::Named(key), None, Modifiers::empty(), mode).unwrap_or_default();
            let mut data = Vec::new();
            for _ in 0..lines.unsigned_abs() {
                data.extend_from_slice(&bytes);
            }
            self.terminal.write(data);
        } else {
            self.terminal.scroll(Scroll::Delta(lines));
            shell.request_redraw();
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for TerminalView<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new())
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let m = metrics(state, &self.style);

        // Adapt the grid size to the pane size
        self.terminal.resize(self.grid_size(bounds, m));

        match event {
            Event::Window(iced::window::Event::Focused) => {
                state.window_focused = true;
                if self.active && self.terminal.mode().contains(TermMode::FOCUS_IN_OUT) {
                    self.terminal.write(b"\x1b[I".as_slice());
                }
                shell.request_redraw();
            }
            Event::Window(iced::window::Event::Unfocused) => {
                state.window_focused = false;
                if self.active && self.terminal.mode().contains(TermMode::FOCUS_IN_OUT) {
                    self.terminal.write(b"\x1b[O".as_slice());
                }
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(mods)) => {
                state.modifiers = *mods;
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modified_key, location, text, modifiers, .. }) => {
                state.modifiers = *modifiers;
                // Number pad: take the key with the NumLock state ("8" instead of arrow up)
                let key = if *location == keyboard::Location::Numpad { modified_key } else { key };
                if self.active && self.handle_key(key, text.as_deref(), *modifiers, clipboard, shell) {
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse_event) => {
                let mode = self.terminal.mode();
                // Shift forces a normal selection, even if a program uses the mouse
                let reporting = mode.intersects(TermMode::MOUSE_MODE) && !state.modifiers.shift();
                let over = cursor.position_over(bounds);
                let cell = cursor.position().map(|p| self.cell_at(bounds, m, p));

                match mouse_event {
                    mouse::Event::ButtonPressed(button) if over.is_some() => {
                        if !self.active {
                            shell.publish(Message::FocusTerminal(self.id()));
                        }
                        let Some((line, column, side)) = cell else { return };
                        let code = match button {
                            mouse::Button::Left => 0,
                            mouse::Button::Middle => 1,
                            mouse::Button::Right => 2,
                            _ => return,
                        };
                        // Click on "explain" next to a failed command
                        if *button == mouse::Button::Left
                            && !reporting
                            && let Some(position) = over
                            && let Some((_, prompt)) =
                                state.explain_badges.borrow().iter().find(|(r, _)| r.contains(position)).copied()
                        {
                            shell.publish(Message::AiExplain(self.id(), prompt));
                            shell.capture_event();
                            return;
                        }
                        // A click in the left margin selects the command block
                        let in_gutter = over.is_some_and(|p| p.x - bounds.x < self.style.padding.max(6.0));
                        if in_gutter && *button == mouse::Button::Left && !reporting {
                            let grid_line = self.terminal.viewport_point(line, 0).line.0;
                            let block = {
                                let term = self.terminal.lock();
                                blocks::prompt_above(&*term, grid_line, 20_000).map(|(_, id)| id)
                            };
                            self.terminal.set_selected_block(if self.terminal.selected_block() == block {
                                None
                            } else {
                                block
                            });
                            self.terminal.clear_selection();
                            shell.capture_event();
                            shell.request_redraw();
                            return;
                        }
                        if *button == mouse::Button::Left {
                            self.terminal.set_selected_block(None);
                        }
                        if reporting {
                            self.report_mouse(mode, code, state.modifiers, line, column, true);
                            state.reported_button = Some(code);
                            state.last_report_cell = Some((line, column));
                        } else if *button == mouse::Button::Left {
                            let click = mouse::Click::new(over.unwrap(), mouse::Button::Left, state.last_click);
                            state.last_click = Some(click);
                            let ty = match click.kind() {
                                mouse::click::Kind::Single => SelectionType::Simple,
                                mouse::click::Kind::Double => SelectionType::Semantic,
                                mouse::click::Kind::Triple => SelectionType::Lines,
                            };
                            let point = self.terminal.viewport_point(line, column);
                            self.terminal.start_selection(ty, point, side);
                            state.selecting = true;
                        } else if *button == mouse::Button::Middle
                            && let Some(text) = clipboard.read(ClipboardKind::Primary)
                        {
                            shell.publish(Message::Paste(self.id(), text));
                        }
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    mouse::Event::CursorMoved { .. } => {
                        let Some((line, column, side)) = cell else { return };
                        if state.selecting {
                            let point = self.terminal.viewport_point(line, column);
                            self.terminal.update_selection(point, side);
                            shell.request_redraw();
                        } else if reporting && state.last_report_cell != Some((line, column)) {
                            let motion = match state.reported_button {
                                Some(b) if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => {
                                    Some(32 + b)
                                }
                                None if mode.contains(TermMode::MOUSE_MOTION) && over.is_some() => Some(35),
                                _ => None,
                            };
                            if let Some(code) = motion {
                                self.report_mouse(mode, code, state.modifiers, line, column, true);
                                state.last_report_cell = Some((line, column));
                            }
                        }
                    }
                    mouse::Event::ButtonReleased(_) => {
                        if state.selecting {
                            state.selecting = false;
                            match self.terminal.selection_text() {
                                // Selected text goes straight into the Linux selection (middle click)
                                Some(text) => clipboard.write(ClipboardKind::Primary, text),
                                None => self.terminal.clear_selection(),
                            }
                            shell.request_redraw();
                        } else if let Some(code) = state.reported_button.take()
                            && let Some((line, column, _)) = cell
                        {
                            self.report_mouse(mode, code, state.modifiers, line, column, false);
                        }
                    }
                    mouse::Event::WheelScrolled { delta } if over.is_some() => {
                        let position = cell.map(|(l, c, _)| (l, c));
                        self.handle_scroll(state, *delta, m, position, shell);
                        shell.capture_event();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = _tree.state.downcast_ref::<State>();
        if let Some(position) = cursor.position_over(layout.bounds())
            && state.explain_badges.borrow().iter().any(|(r, _)| r.contains(position))
        {
            mouse::Interaction::Pointer
        } else if cursor.is_over(layout.bounds()) && !self.terminal.mode().intersects(TermMode::MOUSE_MODE) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let m = metrics(state, &self.style);
        let theme = self.theme;
        let (cw, ch) = (m.cell_width, m.cell_height);
        let origin = Point::new(bounds.x + self.style.padding, bounds.y + self.style.padding);
        let has_focus = self.active && state.window_focused;

        // Default background with the opacity from the config; colored cells stay opaque
        let background = to_iced(theme.background);
        fill(renderer, bounds, theme.background_color());

        // Draw the dividers to the neighboring pane on the right and below ourselves.
        // That way there is exactly one color layer everywhere and the transparency is even.
        let right_edge = bounds.x + bounds.width;
        let bottom_edge = bounds.y + bounds.height;
        let has_right = right_edge < viewport.x + viewport.width - 1.0;
        let has_below = bottom_edge < viewport.y + viewport.height - 1.0;
        if has_right {
            let extra = if has_below { SPLIT_GAP } else { 0.0 };
            let strip = Rectangle::new(Point::new(right_edge, bounds.y), Size::new(SPLIT_GAP, bounds.height + extra));
            fill(renderer, strip, theme.separator_color());
        }
        if has_below {
            let strip = Rectangle::new(Point::new(bounds.x, bottom_edge), Size::new(bounds.width, SPLIT_GAP));
            fill(renderer, strip, theme.separator_color());
        }

        let term = self.terminal.lock();
        let screen_lines = term.screen_lines();
        let columns = term.columns();
        let history = term.grid().history_size();
        // Color the input and suggestion (the suggestion only makes sense in the active pane)
        let info = input_info(&*term, self, true);
        // Block that starts above the visible area
        let top_line = -(term.grid().display_offset() as i32);
        let block_above = blocks::prompt_above(&*term, top_line - 1, 2000).map(|(_, id)| id);
        let mut row_prompt: Vec<Option<u64>> = vec![None; screen_lines];
        let mut row_end: Vec<usize> = vec![0; screen_lines];
        let content = term.renderable_content();
        let colors = content.colors;
        let offset = content.display_offset;
        let selection = content.selection;
        let cursor = content.cursor;
        // Only search matches that are visible right now
        let view_top = Line(-(offset as i32));
        let view_bottom = Line(-(offset as i32) + screen_lines as i32 - 1);
        let (matches, current_match): (Vec<&Match>, Option<&Match>) = match self.search {
            Some((all, current)) => (
                all.iter().filter(|m| m.end().line >= view_top && m.start().line <= view_bottom).collect(),
                current.and_then(|c| all.get(c)),
            ),
            None => (Vec::new(), None),
        };
        let blink_hidden = has_focus && !self.style.blink_on && term.cursor_style().blinking;
        let cursor_visible =
            content.mode.contains(TermMode::SHOW_CURSOR) && cursor.shape != CursorShape::Hidden && !blink_hidden;
        let block_cursor = cursor_visible && has_focus && cursor.shape == CursorShape::Block;

        let mut bg_run: Option<(usize, usize, usize, Color)> = None; // line, start column, end column, color
        let mut text_run = TextRun::default();
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut decorations: Vec<(Rectangle, Color)> = Vec::new();
        // Output hooks with highlighting: collect the text of every visible line
        let highlight_hooks = crate::hooks::has_highlight();
        let mut row_text: Vec<String> = if highlight_hooks { vec![String::new(); screen_lines] } else { Vec::new() };
        // Images: topmost visible placeholder cell per image (line, column, image row)
        let mut image_cells: HashMap<u32, (usize, usize, usize)> = HashMap::new();

        let flush_bg = |renderer: &mut iced::Renderer, run: &mut Option<(usize, usize, usize, Color)>| {
            if let Some((line, start, end, color)) = run.take() {
                let rect = Rectangle::new(
                    Point::new(origin.x + start as f32 * cw, origin.y + line as f32 * ch),
                    Size::new((end - start) as f32 * cw, ch),
                );
                fill(renderer, rect, color);
            }
        };

        for indexed in content.display_iter {
            let Some(vp) = point_to_viewport(offset, indexed.point) else { continue };
            let (line, column) = (vp.line, vp.column.0);
            let cell = indexed.cell;
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let x = origin.x + column as f32 * cw;
            let y = origin.y + line as f32 * ch;

            // Placeholder of an image: remember the first cell (order: row by row)
            if cell.extra.is_some()
                && let Some(link) = cell.hyperlink()
                && let Some((image, image_row)) = graphics::parse_link(link.id())
            {
                image_cells.entry(image).or_insert((line, column, image_row));
            }

            if highlight_hooks && line < screen_lines {
                row_text[line].push(if cell.c == '\0' { ' ' } else { cell.c });
            }

            // Remember prompts for the command blocks
            if line < screen_lines {
                if let Some(Mark::Prompt(id)) = blocks::mark_of(cell)
                    && row_prompt[line].is_none()
                {
                    row_prompt[line] = Some(id);
                }
                if cell.c != ' ' && cell.c != '\0' {
                    row_end[line] = column + width;
                }
            }

            let mut fg = theme.resolve(cell.fg, colors);
            // Color the input unless the shell colors it itself
            let class = info.classes.get(&(indexed.point.line.0, indexed.point.column.0)).copied();
            if let Some(class) = class
                && cell.fg == AnsiColor::Named(NamedColor::Foreground)
            {
                fg = match class {
                    Class::Command => theme.ansi[2],
                    Class::UnknownCommand => theme.ansi[1],
                    Class::Option => theme.ansi[6],
                    Class::String => theme.ansi[3],
                    Class::Operator => theme.accent,
                    Class::Variable => theme.ansi[5],
                    Class::Comment => theme.muted,
                    Class::Plain | Class::Path => fg,
                };
            }
            let mut bg = theme.resolve(cell.bg, colors);
            if flags.intersects(Flags::DIM) {
                fg = dim(fg, bg);
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if selection.is_some_and(|s| s.contains(indexed.point)) {
                bg = theme.selection;
            }
            if !matches.is_empty() && matches.iter().any(|m| m.contains(&indexed.point)) {
                let current = current_match.is_some_and(|m| m.contains(&indexed.point));
                bg = if current { theme.sync } else { theme.ansi[3] };
                fg = theme.background;
            }
            if block_cursor && indexed.point == cursor.point {
                bg = theme.cursor;
                fg = theme.background;
            }
            if flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            let (fg, bg) = (to_iced(fg), to_iced(bg));

            // Background: same colors next to each other as one rectangle
            if bg != background {
                match &mut bg_run {
                    Some((l, _, end, color)) if *l == line && *end == column && *color == bg => *end += width,
                    _ => {
                        flush_bg(renderer, &mut bg_run);
                        bg_run = Some((line, column, column + width, bg));
                    }
                }
            } else {
                flush_bg(renderer, &mut bg_run);
            }

            // Underline / strikethrough (existing paths are underlined)
            let thickness = (ch / 16.0).round().max(1.0);
            if flags.intersects(Flags::ALL_UNDERLINES) || class == Some(Class::Path) {
                let rect =
                    Rectangle::new(Point::new(x, y + ch - thickness * 2.0), Size::new(cw * width as f32, thickness));
                decorations.push((rect, fg));
                if flags.contains(Flags::DOUBLE_UNDERLINE) {
                    decorations.push((Rectangle { y: rect.y - thickness * 2.0, ..rect }, fg));
                }
            }
            if flags.contains(Flags::STRIKEOUT) {
                let rect = Rectangle::new(Point::new(x, y + ch * 0.5), Size::new(cw * width as f32, thickness));
                decorations.push((rect, fg));
            }

            // Characters
            let c = cell.c;
            let bold = flags.intersects(Flags::BOLD);
            let italic = flags.contains(Flags::ITALIC);
            let font = Font {
                weight: if bold { Weight::Bold } else { Weight::Normal },
                style: if italic { FontStyle::Italic } else { FontStyle::Normal },
                ..self.style.font
            };

            if c == ' ' || c == '\t' || flags.contains(Flags::HIDDEN) {
                // Spaces may continue a running piece of text
                if text_run.continues(line, column, fg, font) {
                    text_run.text.push(' ');
                    text_run.end += 1;
                } else {
                    text_run.flush(&mut glyphs);
                }
                continue;
            }

            if let Some(rects) = powerline(c, Rectangle::new(Point::new(x, y), Size::new(cw, ch))) {
                text_run.flush(&mut glyphs);
                for rect in rects {
                    decorations.push((rect, fg));
                }
                continue;
            }

            if let Some(rects) = block_element(c, Rectangle::new(Point::new(x, y), Size::new(cw, ch))) {
                text_run.flush(&mut glyphs);
                for (rect, alpha) in rects {
                    decorations.push((rect, Color { a: fg.a * alpha, ..fg }));
                }
                continue;
            }

            let zerowidth = cell.zerowidth();
            if width == 1 && zerowidth.is_none() && is_run_char(c) {
                if text_run.continues(line, column, fg, font) {
                    text_run.text.push(c);
                    text_run.end += 1;
                } else {
                    text_run.flush(&mut glyphs);
                    text_run = TextRun { line, end: column + 1, x, y, fg, font, text: c.to_string(), active: true };
                }
            } else {
                text_run.flush(&mut glyphs);
                let mut text = c.to_string();
                if let Some(extra) = zerowidth {
                    text.extend(extra);
                }
                // Emoji in a font the renderer can draw (see emoji.rs)
                let font = match crate::emoji::font() {
                    Some(emoji) if crate::emoji::is_emoji(c, width == 2, zerowidth) => emoji,
                    _ => font,
                };
                glyphs.push(Glyph { text, x: x + cw * width as f32 / 2.0, y, fg, font, centered: true });
            }
        }
        flush_bg(renderer, &mut bg_run);
        text_run.flush(&mut glyphs);

        // Lines an output hook matches: red background, line at the right edge
        if highlight_hooks {
            let warn = to_iced(theme.ansi[1]);
            for (row, text) in row_text.iter().enumerate() {
                let text = text.trim();
                // Not prompt and input lines (output only)
                if !text.is_empty() && row_prompt[row].is_none() && crate::hooks::highlighted(text) {
                    let y = origin.y + row as f32 * ch;
                    fill(
                        renderer,
                        Rectangle::new(Point::new(bounds.x, y), Size::new(bounds.width, ch)),
                        Color { a: 0.16, ..warn },
                    );
                    fill(
                        renderer,
                        Rectangle::new(Point::new(bounds.x + bounds.width - 3.0, y), Size::new(3.0, ch)),
                        warn,
                    );
                }
            }
        }

        // Images above the background, below the text (placeholders are spaces)
        if !image_cells.is_empty() {
            let images = self.terminal.images();
            for (id, (line, column, image_row)) in &image_cells {
                let Some(image) = images.images.get(id) else { continue };
                let (w, h) = image.display;
                let top = origin.y + (*line as f32 - *image_row as f32) * ch;
                let rect = Rectangle::new(Point::new(origin.x + *column as f32 * cw, top), Size::new(w, h));
                let mut picture = iced::advanced::image::Image::new(image.current().clone());
                picture.filter_method = iced::advanced::image::FilterMethod::Linear;
                <iced::Renderer as iced::advanced::image::Renderer>::draw_image(renderer, picture, rect, bounds);
            }
        }

        // --- Command blocks: stripe on the left, badge with exit code and duration ---
        let cursor_row = point_to_viewport(offset, cursor.point).map(|p| p.line).filter(|l| *l < screen_lines);
        let mut segments: Vec<(u64, usize, usize, bool)> = Vec::new(); // prompt, from, to, starts here
        let mut current = block_above.map(|id| (id, 0usize, false));
        for (row, prompt) in row_prompt.iter().enumerate() {
            if let Some(id) = *prompt
                && current.map(|(c, _, _)| c) != Some(id)
            {
                if let Some((c, start, starts)) = current
                    && row > start
                {
                    segments.push((c, start, row - 1, starts));
                }
                current = Some((id, row, true));
            }
        }
        if let Some((c, start, starts)) = current {
            // The last block ends at the last written line or at the cursor
            let last_content = (start..screen_lines).rev().find(|&r| row_end[r] > 0).unwrap_or(start);
            let end = cursor_row.map_or(last_content, |r| r.max(last_content)).max(start);
            segments.push((c, start, end, starts));
        }
        let block_info: HashMap<u64, (Option<i32>, Option<std::time::Duration>, bool)> = {
            let shell = self.terminal.shell();
            segments
                .iter()
                .filter_map(|(id, ..)| shell.blocks.get(id).map(|b| (*id, (b.exit, b.duration, b.is_running()))))
                .collect()
        };
        let mut badges: Vec<(String, Point, Color)> = Vec::new();
        let mut explain_hits: Vec<(Rectangle, u64)> = Vec::new();
        for &(id, start, end, starts_here) in &segments {
            let Some(&(exit, duration, running)) = block_info.get(&id) else { continue };
            let color = match exit {
                _ if running => to_iced(theme.accent),
                Some(0) => to_iced(theme.ansi[2]),
                Some(_) => to_iced(theme.ansi[1]),
                None => continue,
            };
            let selected = self.terminal.selected_block() == Some(id);
            let top = origin.y + start as f32 * ch;
            let height = (end - start + 1) as f32 * ch;
            if selected {
                let tint = Rectangle::new(Point::new(bounds.x, top), Size::new(bounds.width, height));
                fill(renderer, tint, Color { a: 0.10, ..to_iced(theme.accent) });
            }
            // Thin line above every new command
            if starts_here && start > 0 {
                let line = Rectangle::new(Point::new(origin.x, top - 1.0), Size::new(columns as f32 * cw, 1.0));
                fill(renderer, line, Color { a: 0.7, ..to_iced(theme.separator) });
            }
            let stripe_width = if selected { 4.0 } else { 3.0 };
            let stripe_x = bounds.x + ((self.style.padding - stripe_width) / 2.0).max(1.0);
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(stripe_x, top + 2.0),
                        Size::new(stripe_width, (height - 4.0).max(2.0)),
                    ),
                    border: Border { radius: (stripe_width / 2.0).into(), ..Default::default() },
                    ..Default::default()
                },
                Color { a: if selected { 1.0 } else { 0.85 }, ..color },
            );
            // Badge at the prompt: "✓ 0.4 s" or "✗ 1 · 12 s"
            if starts_here && let (Some(exit), Some(duration)) = (exit, duration) {
                let label = if exit == 0 {
                    format!("✓ {}", format_duration(duration))
                } else {
                    format!("✗ {exit} · {}", format_duration(duration))
                };
                let right = origin.x + columns as f32 * cw;
                // Failed and AI on: append "· explain" if there is room
                let explain = trf!("{label} · explain", "{label} · erklären");
                if exit != 0 && self.ai && row_end[start] + explain.chars().count() + 3 < columns {
                    let width = explain.chars().count() as f32 * cw * 0.85;
                    explain_hits.push((Rectangle::new(Point::new(right - width, top), Size::new(width, ch)), id));
                    badges.push((explain, Point::new(right, top), Color { a: 0.9, ..color }));
                } else if row_end[start] + label.chars().count() + 3 < columns {
                    badges.push((label, Point::new(right, top), Color { a: 0.9, ..color }));
                }
            }
        }

        // Gray suggestion after the cursor
        if let Some(suggestion) = &info.suggestion
            && offset == 0
            && let Some(row) = cursor_row
        {
            let column = cursor.point.column.0;
            let room = columns.saturating_sub(column);
            let text: String = suggestion.chars().take(room).collect();
            let x = origin.x + column as f32 * cw;
            let y = origin.y + row as f32 * ch;
            let mut chars = text.chars();
            if let Some(first) = chars.next() {
                // The first character is under the block cursor: then in the background color
                let first_color = if block_cursor { to_iced(theme.background) } else { to_iced(theme.muted) };
                glyphs.push(Glyph {
                    text: first.to_string(),
                    x,
                    y,
                    fg: first_color,
                    font: self.style.font,
                    centered: false,
                });
                let rest: String = chars.collect();
                if !rest.is_empty() {
                    glyphs.push(Glyph {
                        text: rest,
                        x: x + cw,
                        y,
                        fg: to_iced(theme.muted),
                        font: self.style.font,
                        centered: false,
                    });
                }
            }
        }

        // Cursor: beam/underline as requested by the program,
        // only a frame if the pane or the window is not active
        if cursor_visible
            && let Some(vp) = point_to_viewport(offset, cursor.point)
            && vp.line < screen_lines
        {
            let x = origin.x + vp.column.0 as f32 * cw;
            let y = origin.y + vp.line as f32 * ch;
            let color = to_iced(theme.cursor);
            let t = (ch / 9.0).round().max(2.0);
            let outline = |renderer: &mut iced::Renderer| {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(x, y), Size::new(cw, ch)),
                        border: Border { color, width: 1.0, radius: 0.0.into() },
                        ..Default::default()
                    },
                    Color::TRANSPARENT,
                );
            };
            if !has_focus {
                outline(renderer);
            } else {
                match cursor.shape {
                    CursorShape::Beam => fill(renderer, Rectangle::new(Point::new(x, y), Size::new(t, ch)), color),
                    CursorShape::Underline => {
                        fill(renderer, Rectangle::new(Point::new(x, y + ch - t), Size::new(cw, t)), color)
                    }
                    CursorShape::HollowBlock => outline(renderer),
                    _ => {}
                }
            }
        }

        for (rect, color) in decorations {
            fill(renderer, rect, color);
        }

        // Draw the text
        for glyph in glyphs {
            let align_x = if glyph.centered { text::Alignment::Center } else { text::Alignment::Left };
            renderer.fill_text(
                text::Text {
                    content: glyph.text,
                    bounds: Size::new(f32::INFINITY, ch),
                    size: Pixels(m.font_size),
                    line_height: text::LineHeight::Absolute(Pixels(ch)),
                    font: glyph.font,
                    align_x,
                    align_y: Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                Point::new(glyph.x, glyph.y),
                glyph.fg,
                bounds,
            );
        }
        drop(term);

        *state.explain_badges.borrow_mut() = explain_hits;
        for (label, position, color) in badges {
            renderer.fill_text(
                text::Text {
                    content: label,
                    bounds: Size::new(f32::INFINITY, ch),
                    size: Pixels((m.font_size * 0.85).round()),
                    line_height: text::LineHeight::Absolute(Pixels(ch)),
                    font: FONT,
                    align_x: text::Alignment::Right,
                    align_y: Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                position,
                color,
                bounds,
            );
        }

        // Above the text: scroll indicator, dimming of inactive panes, frame
        renderer.with_layer(bounds, |renderer| {
            if offset > 0 && history > 0 {
                let total = (history + screen_lines) as f32;
                let area = bounds.height - 8.0;
                let height = (area * screen_lines as f32 / total).max(24.0);
                let top = bounds.y + 4.0 + (area - height) * (history - offset) as f32 / history as f32;
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(bounds.x + bounds.width - 7.0, top), Size::new(4.0, height)),
                        border: Border { radius: 2.0.into(), ..Default::default() },
                        ..Default::default()
                    },
                    Color { a: 0.8, ..to_iced(theme.scrollbar) },
                );
            }

            if self.highlight != Highlight::None && !self.active {
                fill(renderer, bounds, Color { a: 0.38, ..to_iced(theme.chrome) });
            }

            let ssh_color = self.ssh.as_ref().map(|(_, color)| *color);
            let frame = match (self.highlight, ssh_color) {
                (Highlight::Sync, _) => {
                    let color = to_iced(theme.sync);
                    Some(if self.active { color } else { Color { a: 0.55, ..color } })
                }
                // SSH panes always have a frame in the host color
                (_, Some(color)) => Some(if self.active { color } else { Color { a: 0.55, ..color } }),
                (Highlight::Focus, None) if self.active => Some(to_iced(theme.accent)),
                _ => None,
            };
            if let Some(color) = frame {
                renderer.fill_quad(
                    Quad { bounds, border: Border { color, width: 2.0, radius: 0.0.into() }, ..Default::default() },
                    Color::TRANSPARENT,
                );
            }

            // Small sign at the top right: "SSH · host"
            if let Some((host, color)) = &self.ssh {
                let label = format!("SSH · {host}");
                let size = (m.font_size * 0.75).round().max(9.0);
                let width = label.chars().count() as f32 * size * 0.62 + 12.0;
                let height = size + 8.0;
                let sign = Rectangle { x: bounds.x + bounds.width - width - 8.0, y: bounds.y + 6.0, width, height };
                let bg = to_iced(theme.background);
                renderer.fill_quad(
                    Quad {
                        bounds: sign,
                        border: Border { color: *color, width: 1.0, radius: 4.0.into() },
                        ..Default::default()
                    },
                    Color { a: 0.85, ..bg },
                );
                renderer.fill_text(
                    text::Text {
                        content: label,
                        bounds: Size::new(width, height),
                        size: Pixels(size),
                        line_height: text::LineHeight::Absolute(Pixels(height)),
                        font: FONT,
                        align_x: text::Alignment::Center,
                        align_y: Vertical::Top,
                        shaping: text::Shaping::Advanced,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(sign.x + width / 2.0, sign.y),
                    *color,
                    bounds,
                );
            }
        });
    }
}

impl<'a> From<TerminalView<'a>> for Element<'a, Message> {
    fn from(view: TerminalView<'a>) -> Self {
        Element::new(view)
    }
}

fn fill(renderer: &mut iced::Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(Quad { bounds, ..Default::default() }, color);
}

struct Glyph {
    text: String,
    x: f32,
    y: f32,
    fg: Color,
    font: Font,
    centered: bool,
}

/// Several characters with the same style drawn as one text.
#[derive(Default)]
struct TextRun {
    active: bool,
    line: usize,
    end: usize,
    x: f32,
    y: f32,
    fg: Color,
    font: Font,
    text: String,
}

impl TextRun {
    fn continues(&self, line: usize, column: usize, fg: Color, font: Font) -> bool {
        self.active && self.line == line && self.end == column && self.fg == fg && self.font == font
    }

    fn flush(&mut self, glyphs: &mut Vec<Glyph>) {
        if !self.active {
            return;
        }
        self.active = false;
        let text = std::mem::take(&mut self.text);
        let trimmed = text.trim_end();
        if trimmed.is_empty() {
            return;
        }
        glyphs.push(Glyph {
            text: trimmed.to_string(),
            x: self.x,
            y: self.y,
            fg: self.fg,
            font: self.font,
            centered: false,
        });
    }
}

/// Block characters (U+2580-259F) are drawn as rectangles instead of via the
/// font, so that they join without gaps (bars, visualizers ...).
fn block_element(c: char, cell: Rectangle) -> Option<Vec<(Rectangle, f32)>> {
    let (x, y, w, h) = (cell.x, cell.y, cell.width, cell.height);
    let rect = |fx: f32, fy: f32, fw: f32, fh: f32| {
        Rectangle::new(Point::new(x + w * fx, y + h * fy), Size::new(w * fw, h * fh))
    };
    let code = c as u32;
    let full = |alpha: f32| vec![(rect(0.0, 0.0, 1.0, 1.0), alpha)];
    let quads = |ul: bool, ur: bool, ll: bool, lr: bool| {
        let mut v = Vec::new();
        if ul {
            v.push((rect(0.0, 0.0, 0.5, 0.5), 1.0));
        }
        if ur {
            v.push((rect(0.5, 0.0, 0.5, 0.5), 1.0));
        }
        if ll {
            v.push((rect(0.0, 0.5, 0.5, 0.5), 1.0));
        }
        if lr {
            v.push((rect(0.5, 0.5, 0.5, 0.5), 1.0));
        }
        v
    };
    Some(match code {
        0x2580 => vec![(rect(0.0, 0.0, 1.0, 0.5), 1.0)],
        0x2581..=0x2587 => {
            let f = (code - 0x2580) as f32 / 8.0;
            vec![(rect(0.0, 1.0 - f, 1.0, f), 1.0)]
        }
        0x2588 => full(1.0),
        0x2589..=0x258f => {
            let f = (0x2590 - code) as f32 / 8.0;
            vec![(rect(0.0, 0.0, f, 1.0), 1.0)]
        }
        0x2590 => vec![(rect(0.5, 0.0, 0.5, 1.0), 1.0)],
        0x2591 => full(0.25),
        0x2592 => full(0.5),
        0x2593 => full(0.75),
        0x2594 => vec![(rect(0.0, 0.0, 1.0, 0.125), 1.0)],
        0x2595 => vec![(rect(0.875, 0.0, 0.125, 1.0), 1.0)],
        0x2596 => quads(false, false, true, false),
        0x2597 => quads(false, false, false, true),
        0x2598 => quads(true, false, false, false),
        0x2599 => quads(true, false, true, true),
        0x259a => quads(true, false, false, true),
        0x259b => quads(true, true, true, false),
        0x259c => quads(true, true, false, true),
        0x259d => quads(false, true, false, false),
        0x259e => quads(false, true, true, false),
        0x259f => quads(false, true, true, true),
        _ => return None,
    })
}

/// Short duration: "350 ms", "1.5 s", "12 s", "3 min 5 s", "1 h 2 min" (German: decimal comma).
fn format_duration(duration: std::time::Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 1.0 {
        format!("{} ms", duration.as_millis())
    } else if secs < 10.0 {
        let text = format!("{:.1} s", secs);
        if crate::i18n::de() { text.replace('.', ",") } else { text }
    } else if secs < 60.0 {
        format!("{} s", secs.round() as u64)
    } else if secs < 3600.0 {
        let s = secs as u64;
        format!("{} min {} s", s / 60, s % 60)
    } else {
        let s = secs as u64;
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

/// Draw powerline characters (arrows and half circles) ourselves, so that they
/// fill the full line height and join the neighboring color without gaps.
fn powerline(c: char, cell: Rectangle) -> Option<Vec<Rectangle>> {
    let (x, y, w, h) = (cell.x, cell.y, cell.width, cell.height);
    let rows = h.round().max(1.0) as usize;
    let row_height = h / rows as f32;
    let mut rects = Vec::with_capacity(rows);
    // Distance from the edge per pixel row (0 = outermost, 1 = tip in the middle)
    let tip = |i: usize| 1.0 - ((i as f32 + 0.5) / rows as f32 * 2.0 - 1.0).abs();
    let round = |i: usize| {
        let t = (i as f32 + 0.5) / rows as f32 * 2.0 - 1.0;
        (1.0 - t * t).max(0.0).sqrt()
    };
    let thin = (w / 7.0).max(1.0);
    for i in 0..rows {
        let ry = y + i as f32 * row_height;
        let rect = match c {
            // Filled arrow to the right / half circle on the right
            '\u{e0b0}' => Rectangle::new(Point::new(x, ry), Size::new(w * tip(i), row_height)),
            '\u{e0b4}' => Rectangle::new(Point::new(x, ry), Size::new(w * round(i), row_height)),
            // Filled arrow to the left / half circle on the left
            '\u{e0b2}' => {
                let width = w * tip(i);
                Rectangle::new(Point::new(x + w - width, ry), Size::new(width, row_height))
            }
            '\u{e0b6}' => {
                let width = w * round(i);
                Rectangle::new(Point::new(x + w - width, ry), Size::new(width, row_height))
            }
            // Thin arrows
            '\u{e0b1}' => Rectangle::new(Point::new(x + (w - thin) * tip(i), ry), Size::new(thin, row_height)),
            '\u{e0b3}' => Rectangle::new(Point::new(x + (w - thin) * (1.0 - tip(i)), ry), Size::new(thin, row_height)),
            _ => return None,
        };
        rects.push(rect);
    }
    Some(rects)
}
