//! A terminal session: shell in a pseudo terminal (PTY) plus screen buffer.
//!
//! The VT parser and the cell grid come from `alacritty_terminal`.
//! The PTY output is read in its own thread; events
//! (new output, title, shell exit, commands ...) go to the app over a channel.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use futures::channel::mpsc::UnboundedSender;

use crate::blocks;
use crate::graphics::{ImageStore, SharedImages};
use crate::shell::{self, MarkingPty, SharedState, ShellState};

/// Messages from a terminal session to the app.
#[derive(Debug)]
pub enum Notice {
    /// Event from alacritty (new output, title, exit ...)
    Term(Event),
    /// A command was started (for the history)
    CommandStarted { command: String },
    /// A command finished (for notifications)
    CommandFinished { command: Option<String>, exit: i32, duration: Duration },
    /// Notification from a program (OSC 9 / OSC 777)
    Notification { title: Option<String>, body: String },
    /// Reply to the program (Kitty graphics, device attributes)
    Reply(Vec<u8>),
    /// An output line matches an output hook (generation, hook, line)
    OutputMatch { generation: u64, hook: usize, line: String },
    /// The SSH connection of an SSH tab failed (host)
    SshFailed { host: String },
}

/// Message with the session ID.
pub type PtyEvent = (u64, Notice);

/// Size of the terminal in cells and pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

impl From<GridSize> for WindowSize {
    fn from(size: GridSize) -> Self {
        WindowSize {
            num_lines: size.lines as u16,
            num_cols: size.columns as u16,
            cell_width: size.cell_width.round() as u16,
            cell_height: size.cell_height.round() as u16,
        }
    }
}

/// Forwards terminal events to the app.
/// "Wakeup" (new output) is coalesced, so that with a lot of output
/// we do not redraw for every single read.
#[derive(Clone)]
pub struct EventProxy {
    id: u64,
    sender: UnboundedSender<PtyEvent>,
    wakeup_pending: Arc<AtomicBool>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        if matches!(event, Event::Wakeup) && self.wakeup_pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.sender.unbounded_send((self.id, Notice::Term(event)));
    }
}

/// Settings from the config that concern the terminal itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub scrollback: usize,
    pub cursor_shape: CursorShape,
    pub cursor_blink: bool,
    /// Empty = default shell
    pub shell: String,
    /// Load the shell integration (blocks, highlighting, suggestions, prompt styles)
    pub integration: bool,
    /// Limit for images in memory (MB)
    pub image_memory_mb: usize,
}

impl Options {
    fn term_config(&self) -> term::Config {
        term::Config {
            scrolling_history: self.scrollback,
            default_cursor_style: CursorStyle { shape: self.cursor_shape, blinking: self.cursor_blink },
            ..Default::default()
        }
    }
}

/// Direction when jumping between commands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Jump {
    Previous,
    Next,
}

pub struct Terminal {
    pub id: u64,
    term: Arc<FairMutex<Term<EventProxy>>>,
    notifier: Notifier,
    size: Cell<GridSize>,
    wakeup_pending: Arc<AtomicBool>,
    child_pid: u32,
    shell: SharedState,
    /// Selected command block (prompt number)
    selected_block: Cell<Option<u64>>,
    started: std::time::Instant,
    images: SharedImages,
}

impl Terminal {
    // `..Default::default()` is needed on Windows (extra field)
    #[allow(clippy::needless_update)]
    pub fn new(
        id: u64,
        sender: UnboundedSender<PtyEvent>,
        cwd: Option<std::path::PathBuf>,
        opts: &Options,
        command: Option<(String, Vec<String>)>,
    ) -> std::io::Result<Self> {
        let size = GridSize { columns: 80, lines: 24, cell_width: 9.0, cell_height: 18.0 };

        // Own command (e.g. ssh) instead of the shell, then without integration
        let launch = match command {
            Some((program, args)) => shell::Launch::command(program, args),
            None => shell::launch(&opts.shell, opts.integration),
        };
        let mut env = launch.env;
        env.insert("TERM_PROGRAM".to_string(), "damast".to_string());
        env.insert("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string());

        // The shell takes PWD from its environment when it names the same folder. Damast's own
        // PWD may be the real path (/var/home/… on Bazzite), then prompts show "max" instead of "~".
        let working_directory = cwd.or_else(|| std::env::var_os("HOME").map(Into::into)).map(below_home);
        if let Some(dir) = &working_directory {
            env.insert("PWD".to_string(), dir.display().to_string());
        }
        let options =
            tty::Options { shell: launch.shell, working_directory, drain_on_exit: false, env, ..Default::default() };

        let wakeup_pending = Arc::new(AtomicBool::new(false));
        let proxy = EventProxy { id, sender: sender.clone(), wakeup_pending: wakeup_pending.clone() };
        let shell_state: SharedState = Arc::new(Mutex::new(ShellState::default()));

        let config = opts.term_config();
        let images: SharedImages = Arc::new(Mutex::new(ImageStore::new(opts.image_memory_mb)));
        {
            let mut store = images.lock().unwrap();
            store.cell = (size.cell_width, size.cell_height);
            (store.columns, store.lines) = (size.columns, size.lines);
        }
        let pty =
            MarkingPty::new(tty::new(&options, size.into(), id)?, shell_state.clone(), images.clone(), id, sender)?;
        let child_pid = pty.child_pid();
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));

        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        Ok(Self {
            id,
            term,
            notifier,
            size: Cell::new(size),
            wakeup_pending,
            child_pid,
            shell: shell_state,
            selected_block: Cell::new(None),
            started: std::time::Instant::now(),
            images,
        })
    }

    /// Access to the screen buffer (locked as long as the lock is held).
    pub fn lock(&self) -> impl std::ops::DerefMut<Target = Term<EventProxy>> + '_ {
        self.term.lock()
    }

    /// What is known about the shell (blocks, prompt, names).
    pub fn shell(&self) -> MutexGuard<'_, ShellState> {
        self.shell.lock().unwrap()
    }

    /// Applies changed settings (scrollback, cursor) from the config.
    pub fn apply_options(&self, opts: &Options) {
        self.term.lock().set_options(opts.term_config());
        self.images.lock().unwrap().set_limit(opts.image_memory_mb);
    }

    /// Images of this session (Kitty, Sixel, iTerm2)
    pub fn images(&self) -> std::sync::MutexGuard<'_, ImageStore> {
        self.images.lock().unwrap()
    }

    /// Remove images whose placeholders are no longer in the grid (cleared or
    /// scrolled out of the history) from memory.
    pub fn prune_images(&self) {
        if self.images.lock().unwrap().images.is_empty() {
            return;
        }
        let mut alive = std::collections::HashSet::new();
        {
            let term = self.term.lock();
            let top = blocks::topmost_line(&*term);
            let bottom = blocks::bottommost_line(&*term);
            let columns = term.columns();
            for line in top..=bottom {
                let row = &term.grid()[Line(line)];
                for column in 0..columns {
                    if let Some(link) = row[Column(column)].hyperlink()
                        && let Some((image, _)) = crate::graphics::parse_link(link.id())
                    {
                        alive.insert(image);
                    }
                }
            }
        }
        self.images.lock().unwrap().retain_visible(&alive);
    }

    /// Must be called as soon as the app has handled a "Wakeup".
    pub fn wakeup_handled(&self) {
        self.wakeup_pending.store(false, Ordering::Release);
    }

    /// All matches in the scrollback (or only in a command's output), at most `limit`.
    pub fn search(&self, regex: &mut RegexSearch, block: Option<u64>, limit: usize) -> Vec<Match> {
        let term = self.term.lock();
        let last_column = Column(term.columns().saturating_sub(1));
        let (top, bottom) = match block {
            Some(prompt) => match blocks::output_range(&*term, prompt) {
                Some(range) => range,
                None => return Vec::new(),
            },
            None => (blocks::topmost_line(&*term), blocks::bottommost_line(&*term)),
        };
        let start = Point::new(Line(top), Column(0));
        let end = Point::new(Line(bottom), last_column);
        RegexIter::new(start, end, Direction::Right, &*term, regex).take(limit).collect()
    }

    /// Scrolls so that the line is visible (roughly in the middle).
    pub fn reveal(&self, line: i32) {
        let mut term = self.term.lock();
        let screen = term.screen_lines() as i32;
        let offset = term.grid().display_offset() as i32;
        let visible_top = -offset;
        if line >= visible_top && line < visible_top + screen {
            return;
        }
        let target = (screen / 2 - line).clamp(0, term.grid().history_size() as i32);
        term.scroll_display(Scroll::Delta(target - offset));
    }

    /// Typed command: with shell integration only the input after the prompt,
    /// otherwise the whole line with the cursor (e.g. via SSH).
    pub fn typed_command(&self) -> String {
        let (integrated, at_prompt, prompt) = {
            let shell = self.shell();
            (shell.integrated, shell.prompt_active, shell.current)
        };
        if integrated && at_prompt {
            let term = self.term.lock();
            if let Some(start) = blocks::input_start(&*term, prompt) {
                let text: String = blocks::input_cells(&*term, start).into_iter().map(|(_, c)| c).collect();
                return text.trim().to_string();
            }
        }
        self.current_line_text()
    }

    /// Text of the line with the cursor, with wrapped lines before it (for "before" hooks).
    pub fn current_line_text(&self) -> String {
        let term = self.term.lock();
        let cursor = term.grid().cursor.point.line;
        let columns = term.columns();
        let wraps = |line: Line| {
            let row = &term.grid()[line];
            row[Column(columns.saturating_sub(1))].flags.contains(term::cell::Flags::WRAPLINE)
        };
        let mut start = cursor;
        while start.0 > blocks::topmost_line(&*term) && wraps(start - 1) {
            start -= 1;
        }
        let mut text = String::new();
        let mut line = start;
        while line <= cursor {
            let row = &term.grid()[line];
            for column in 0..columns {
                let cell = &row[Column(column)];
                if !cell.flags.contains(term::cell::Flags::WIDE_CHAR_SPACER) {
                    text.push(if cell.c == '\0' { ' ' } else { cell.c });
                }
            }
            line += 1;
        }
        text.trim().to_string()
    }

    /// Since when the session has been running
    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    /// Is the shell showing its prompt right now (shell integration)?
    pub fn at_prompt(&self) -> bool {
        self.shell().prompt_active
    }

    pub fn selected_block(&self) -> Option<u64> {
        self.selected_block.get()
    }

    pub fn set_selected_block(&self, block: Option<u64>) {
        self.selected_block.set(block);
    }

    /// What runs in the foreground instead of the shell (None while the shell waits),
    /// e.g. "htop" or "ssh pve-01".
    pub fn running_program(&self) -> Option<String> {
        let pid = self.child_pid;
        // The foreground process group of the terminal, if not the shell itself
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
        let foreground: u32 = fields.get(5).and_then(|f| f.parse().ok()).unwrap_or(0);
        let process = if foreground != 0 && foreground != pid {
            foreground
        } else {
            // No job control (e.g. the ssh wrapper "sh -c"): any child process counts
            let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
            children.split_whitespace().next()?.parse().ok()?
        };
        let cmdline = std::fs::read(format!("/proc/{process}/cmdline")).unwrap_or_default();
        let args: Vec<String> = cmdline
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        let program = args
            .first()
            .and_then(|a| std::path::Path::new(a).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "?".to_string());
        Some(match crate::ssh::ssh_destination(&args) {
            Some(host) => format!("ssh {host}"),
            None => program,
        })
    }

    pub fn child_pid(&self) -> u32 {
        self.child_pid
    }

    /// Current folder of the shell (for new tabs, panes and the history).
    /// The kernel reports the real path; where /home is a link (Fedora Atomic,
    /// Bazzite: /var/home) it is written below $HOME again, as the shell shows it.
    pub fn current_dir(&self) -> Option<std::path::PathBuf> {
        let dir = std::fs::read_link(format!("/proc/{}/cwd", self.child_pid)).ok()?;
        Some(below_home(dir))
    }

    pub fn size(&self) -> GridSize {
        self.size.get()
    }

    /// Send bytes to the shell (key presses, replies, paste).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.notifier.notify(bytes);
    }

    /// User input: jumps back to the end of the scrollback and
    /// clears a selection.
    pub fn input(&self, bytes: Vec<u8>) {
        {
            let mut term = self.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.write(bytes);
    }

    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let mut data = Vec::with_capacity(text.len() + 12);
        if bracketed {
            data.extend_from_slice(b"\x1b[200~");
            // Filter out the control characters that end a paste
            data.extend_from_slice(text.replace("\x1b[201~", "").as_bytes());
            data.extend_from_slice(b"\x1b[201~");
        } else {
            // Without bracketed paste, line breaks are sent as Enter
            data.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
        }
        self.input(data);
    }

    pub fn resize(&self, size: GridSize) {
        if size == self.size.get() || size.columns == 0 || size.lines == 0 {
            return;
        }
        crate::debug_log!("session {}: {} x {} cells", self.id, size.columns, size.lines);
        self.size.set(size);
        {
            let mut images = self.images.lock().unwrap();
            images.cell = (size.cell_width, size.cell_height);
            (images.columns, images.lines) = (size.columns, size.lines);
        }
        let mut notifier = Notifier(self.notifier.0.clone());
        notifier.on_resize(size.into());
        self.term.lock().resize(size);
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.term.lock().scroll_display(scroll);
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn display_offset(&self) -> usize {
        self.term.lock().grid().display_offset()
    }

    // --- Command blocks ------------------------------------------------

    /// Scrolls to the previous/next command. Returns the prompt number.
    /// Selects the previous/next command, starting from the selected one (without a selection:
    /// from the last executed one). The prompt you are currently typing at does not count.
    /// Only scrolls if the command is not visible.
    pub fn jump(&self, direction: Jump) -> Option<u64> {
        let mut term = self.term.lock();
        let mut prompts = blocks::all_prompts(&*term);
        if self.shell().prompt_active {
            prompts.pop();
        }
        let index =
            match (self.selected_block.get().and_then(|id| prompts.iter().position(|(_, p)| *p == id)), direction) {
                (Some(i), Jump::Previous) => i.checked_sub(1),
                (Some(i), Jump::Next) => Some(i + 1).filter(|n| *n < prompts.len()),
                (None, Jump::Previous) => prompts.len().checked_sub(1),
                (None, Jump::Next) => None,
            };
        match index.map(|i| prompts[i]) {
            Some((line, id)) => {
                let screen = term.screen_lines() as i32;
                let offset = term.grid().display_offset() as i32;
                let visible = line >= -offset && line < -offset + screen;
                if !visible {
                    // Bring the prompt's line to the top edge
                    let history = term.grid().history_size() as i32;
                    let target = (-line).clamp(0, history);
                    term.scroll_display(Scroll::Delta(target - offset));
                }
                Some(id)
            }
            None => {
                if direction == Jump::Next {
                    term.scroll_display(Scroll::Bottom);
                }
                None
            }
        }
    }

    /// Output of a command as text.
    pub fn block_output(&self, prompt: u64) -> Option<String> {
        let term = self.term.lock();
        blocks::output_text(&*term, prompt)
    }

    /// Command of a block as text.
    pub fn block_command(&self, prompt: u64) -> Option<String> {
        self.shell().blocks.get(&prompt).and_then(|b| b.command.clone())
    }

    // --- Selection -----------------------------------------------------

    pub fn start_selection(&self, ty: SelectionType, point: Point, side: Side) {
        self.term.lock().selection = Some(Selection::new(ty, point, side));
    }

    pub fn update_selection(&self, point: Point, side: Side) {
        if let Some(selection) = self.term.lock().selection.as_mut() {
            selection.update(point, side);
        }
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    /// Converts a line/column in the visible area into a point in the
    /// whole scrollback (takes scrolling back into account).
    pub fn viewport_point(&self, line: usize, column: usize) -> Point {
        let offset = self.display_offset();
        let size = self.size.get();
        let line = line.min(size.lines.saturating_sub(1));
        let column = column.min(size.columns.saturating_sub(1));
        Point::new(Line(line as i32) - offset, Column(column))
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

/// /var/home/max/x -> /home/max/x when $HOME is /home/max and points to /var/home/max.
pub fn below_home(dir: std::path::PathBuf) -> std::path::PathBuf {
    use std::sync::OnceLock;
    static HOMES: OnceLock<Option<(std::path::PathBuf, std::path::PathBuf)>> = OnceLock::new();
    let homes = HOMES.get_or_init(|| {
        let home = dirs::home_dir()?;
        let real = std::fs::canonicalize(&home).ok()?;
        (real != home).then_some((home, real))
    });
    match homes {
        Some((home, real)) => match dir.strip_prefix(real) {
            Ok(rest) => home.join(rest),
            Err(_) => dir,
        },
        None => dir,
    }
}
