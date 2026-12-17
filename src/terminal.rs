//! Eine Terminal-Sitzung: Shell im Pseudo-Terminal (PTY) plus Bildschirmspeicher.
//!
//! Der VT-Parser und das Zeichenraster kommen von `alacritty_terminal`.
//! Die PTY-Ausgabe wird in einem eigenen Thread gelesen; Ereignisse
//! (neue Ausgabe, Titel, Ende der Shell, Befehle ...) gehen über einen Kanal an die App.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use futures::channel::mpsc::UnboundedSender;

use crate::blocks;
use crate::shell::{self, MarkingPty, SharedState, ShellState};

/// Meldungen einer Terminal-Sitzung an die App.
#[derive(Debug)]
pub enum Notice {
    /// Ereignis von alacritty (neue Ausgabe, Titel, Ende ...)
    Term(Event),
    /// Ein Befehl wurde gestartet (für den Verlauf)
    CommandStarted { command: String },
    /// Ein Befehl ist fertig (für Benachrichtigungen)
    CommandFinished { command: Option<String>, exit: i32, duration: Duration },
}

/// Meldung mit ID der Sitzung.
pub type PtyEvent = (u64, Notice);

/// Größe des Terminals in Zellen und Pixeln.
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

/// Leitet Ereignisse des Terminals an die App weiter.
/// "Wakeup" (neue Ausgabe) wird zusammengefasst, damit bei viel Ausgabe
/// nicht für jedes einzelne Lesen neu gezeichnet wird.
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

/// Einstellungen aus der Config, die das Terminal selbst betreffen.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub scrollback: usize,
    pub cursor_shape: CursorShape,
    pub cursor_blink: bool,
    /// Leer = Standard-Shell
    pub shell: String,
    /// Shell-Integration laden (Blöcke, Highlighting, Vorschläge, Prompt-Stile)
    pub integration: bool,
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

/// Richtung beim Springen zwischen Befehlen.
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
}

impl Terminal {
    // `..Default::default()` wird unter Windows gebraucht (zusätzliches Feld)
    #[allow(clippy::needless_update)]
    pub fn new(
        id: u64,
        sender: UnboundedSender<PtyEvent>,
        cwd: Option<std::path::PathBuf>,
        opts: &Options,
        command: Option<(String, Vec<String>)>,
    ) -> std::io::Result<Self> {
        let size = GridSize { columns: 80, lines: 24, cell_width: 9.0, cell_height: 18.0 };

        // Eigener Befehl (z. B. ssh) statt der Shell, dann ohne Integration
        let launch = match command {
            Some((program, args)) => shell::Launch::command(program, args),
            None => shell::launch(&opts.shell, opts.integration),
        };
        let mut env = launch.env;
        env.insert("TERM_PROGRAM".to_string(), "damast".to_string());
        env.insert("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string());

        let options = tty::Options {
            shell: launch.shell,
            working_directory: cwd.or_else(|| std::env::var_os("HOME").map(Into::into)),
            drain_on_exit: false,
            env,
            ..Default::default()
        };

        let wakeup_pending = Arc::new(AtomicBool::new(false));
        let proxy = EventProxy { id, sender: sender.clone(), wakeup_pending: wakeup_pending.clone() };
        let shell_state: SharedState = Arc::new(Mutex::new(ShellState::default()));

        let config = opts.term_config();
        let pty = MarkingPty::new(tty::new(&options, size.into(), id)?, shell_state.clone(), id, sender)?;
        let child_pid = pty.child_pid();
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));

        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        Ok(Self { id, term, notifier, size: Cell::new(size), wakeup_pending, child_pid, shell: shell_state })
    }

    /// Zugriff auf den Bildschirmspeicher (gesperrt, solange die Sperre gehalten wird).
    pub fn lock(&self) -> impl std::ops::DerefMut<Target = Term<EventProxy>> + '_ {
        self.term.lock()
    }

    /// Was über die Shell bekannt ist (Blöcke, Prompt, Namen).
    pub fn shell(&self) -> MutexGuard<'_, ShellState> {
        self.shell.lock().unwrap()
    }

    /// Übernimmt geänderte Einstellungen (Verlauf, Cursor) aus der Config.
    pub fn apply_options(&self, opts: &Options) {
        self.term.lock().set_options(opts.term_config());
    }

    /// Muss aufgerufen werden, sobald die App ein "Wakeup" verarbeitet hat.
    pub fn wakeup_handled(&self) {
        self.wakeup_pending.store(false, Ordering::Release);
    }

    pub fn child_pid(&self) -> u32 {
        self.child_pid
    }

    /// Aktueller Ordner der Shell (für neue Tabs, Bereiche und den Verlauf).
    pub fn current_dir(&self) -> Option<std::path::PathBuf> {
        std::fs::read_link(format!("/proc/{}/cwd", self.child_pid)).ok()
    }

    pub fn size(&self) -> GridSize {
        self.size.get()
    }

    /// Bytes an die Shell senden (Tastatureingaben, Antworten, Einfügen).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.notifier.notify(bytes);
    }

    /// Eingabe des Benutzers: springt zurück ans Ende des Verlaufs und
    /// hebt eine Auswahl auf.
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
            // Steuerzeichen für das Ende des Einfügens herausfiltern
            data.extend_from_slice(text.replace("\x1b[201~", "").as_bytes());
            data.extend_from_slice(b"\x1b[201~");
        } else {
            // Ohne Bracketed Paste werden Zeilenumbrüche als Enter gesendet
            data.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
        }
        self.input(data);
    }

    pub fn resize(&self, size: GridSize) {
        if size == self.size.get() || size.columns == 0 || size.lines == 0 {
            return;
        }
        self.size.set(size);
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

    // --- Befehlsblöcke ---------------------------------------------------

    /// Scrollt zum vorherigen/nächsten Befehl. Liefert die Nummer des Prompts.
    pub fn jump(&self, direction: Jump) -> Option<u64> {
        let mut term = self.term.lock();
        let top = -(term.grid().display_offset() as i32);
        let prompts = blocks::all_prompts(&*term);
        let target = match direction {
            Jump::Previous => prompts.iter().rev().find(|(line, _)| *line < top),
            Jump::Next => prompts.iter().find(|(line, _)| *line > top),
        };
        match target {
            Some(&(line, id)) => {
                // Zeile des Prompts an den oberen Rand holen
                let history = term.grid().history_size() as i32;
                let offset = (-line).clamp(0, history);
                let delta = offset - term.grid().display_offset() as i32;
                term.scroll_display(Scroll::Delta(delta));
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

    /// Ausgabe eines Befehls als Text.
    pub fn block_output(&self, prompt: u64) -> Option<String> {
        let term = self.term.lock();
        blocks::output_text(&*term, prompt)
    }

    /// Befehl eines Blocks als Text.
    pub fn block_command(&self, prompt: u64) -> Option<String> {
        self.shell().blocks.get(&prompt).and_then(|b| b.command.clone())
    }

    // --- Auswahl -------------------------------------------------------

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

    /// Wandelt eine Zeile/Spalte im sichtbaren Bereich in einen Punkt im
    /// gesamten Verlauf um (berücksichtigt das Zurückscrollen).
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
