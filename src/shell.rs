//! Shell-Integration: Damast erkennt Prompt, Eingabe, Befehl und Exit-Code.
//!
//! Beim Start der Shell wird automatisch ein kleines Skript geladen (für bash,
//! zsh und fish), ohne dass die eigene .bashrc geändert werden muss. Das Skript
//! sendet unsichtbare Markierungen (OSC 133 und Damasts eigenes OSC 6973).
//!
//! Damast fängt diese Markierungen ab, bevor der Terminal-Parser sie sieht, und
//! übersetzt sie in unsichtbare Links an den Zeichen von Prompt und Ausgabe.
//! Diese Links wandern mit dem Zeichenraster mit (Scrollen, Umbruch, Größe),
//! dadurch weiß Damast jederzeit, wo welcher Befehl beginnt.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use futures::channel::mpsc::UnboundedSender;
use polling::{Event as PollingEvent, PollMode, Poller};

use crate::terminal::{Notice, PtyEvent};

/// Präfix der unsichtbaren Links für Prompts ("dmst-p-<n>") und Ausgaben ("dmst-o-<n>").
/// Kein Doppelpunkt: der trennt in OSC 8 die Parameter.
pub const PROMPT_LINK: &str = "dmst-p-";
pub const OUTPUT_LINK: &str = "dmst-o-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
    Other,
}

/// Informationen zu einem Befehl (ein Block = Prompt + Befehl + Ausgabe).
#[derive(Debug, Clone, Default)]
pub struct Block {
    pub command: Option<String>,
    pub started: Option<Instant>,
    pub exit: Option<i32>,
    pub duration: Option<Duration>,
}

impl Block {
    pub fn is_running(&self) -> bool {
        self.started.is_some() && self.exit.is_none()
    }
}

/// Was Damast über die laufende Shell weiß.
#[derive(Debug, Default)]
pub struct ShellState {
    /// Mindestens eine Markierung kam an (Integration aktiv)
    pub integrated: bool,
    pub kind: Option<ShellKind>,
    /// Nummer des aktuellen Prompts
    pub current: u64,
    /// Zwischen Ende des Prompts und Start eines Befehls: der Benutzer tippt
    pub prompt_active: bool,
    pub blocks: HashMap<u64, Block>,
    /// Aliase und Funktionen der Shell (für das Highlighting)
    pub names: HashSet<String>,
    /// PATH der Shell (kann sich von dem von Damast unterscheiden)
    pub path: Option<String>,
    next: u64,
    output_open: bool,
}

impl ShellState {
    fn new_prompt(&mut self) -> u64 {
        self.next += 1;
        self.current = self.next;
        // Alte Einträge entfernen, damit der Speicher nicht wächst
        if self.blocks.len() > 4000 {
            let limit = self.next.saturating_sub(3000);
            self.blocks.retain(|id, _| *id >= limit);
        }
        self.current
    }
}

pub type SharedState = Arc<Mutex<ShellState>>;

// --- Start der Shell mit Integration -----------------------------------------

pub struct Launch {
    pub shell: Option<tty::Shell>,
    pub env: HashMap<String, String>,
}

impl Launch {
    /// Einen bestimmten Befehl starten (Argumente bleiben unverändert).
    pub fn command(program: String, args: Vec<String>) -> Self {
        let mut env = HashMap::new();
        env.insert("DAMAST_STATE".to_string(), state_dir().display().to_string());
        Self { shell: Some(tty::Shell::new(program, args)), env }
    }
}

fn integration_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join("damast").join("shell")
}

pub fn state_dir() -> PathBuf {
    dirs::state_dir().or_else(dirs::data_dir).unwrap_or_else(|| PathBuf::from("/tmp")).join("damast")
}

/// Schreibt die Integrationsskripte (bei jedem Start, damit Updates ankommen).
pub fn install_scripts() {
    let dir = integration_dir();
    let files: [(&str, &str); 4] = [
        ("bash/damast.bash", BASH_SCRIPT),
        ("zsh/.zshenv", ZSH_ENV),
        ("zsh/damast.zsh", ZSH_SCRIPT),
        ("fish/vendor_conf.d/damast.fish", FISH_SCRIPT),
    ];
    for (name, content) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::read_to_string(&path).ok().as_deref() != Some(content) {
            let _ = std::fs::write(&path, content);
        }
    }
    let _ = std::fs::create_dir_all(state_dir());
}

/// Teilt dem Integrationsskript den gewünschten Prompt-Stil mit
/// (wird beim nächsten Prompt übernommen, ohne Neustart).
pub fn write_prompt_style(style: &str) {
    let path = state_dir().join("prompt");
    if std::fs::read_to_string(&path).ok().as_deref().map(str::trim) != Some(style) {
        let _ = std::fs::write(path, format!("{style}\n"));
    }
}

fn kind_of(program: &str) -> ShellKind {
    match Path::new(program).file_name().and_then(|n| n.to_str()).unwrap_or("") {
        "bash" => ShellKind::Bash,
        "zsh" => ShellKind::Zsh,
        "fish" => ShellKind::Fish,
        _ => ShellKind::Other,
    }
}

/// Bestimmt Shell, Argumente und Umgebung, inklusive Integration.
pub fn launch(configured: &str, integration: bool) -> Launch {
    let mut parts = configured.split_whitespace().map(str::to_string);
    let program = parts.next();
    let args: Vec<String> = parts.collect();
    let program = program
        .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/bin/bash".to_string());

    let mut env = HashMap::new();
    env.insert("DAMAST_STATE".to_string(), state_dir().display().to_string());
    let dir = integration_dir();

    // Integration nur, wenn keine eigenen Argumente angegeben wurden
    if !integration || !args.is_empty() {
        return Launch { shell: Some(tty::Shell::new(program, args)), env };
    }

    let args = match kind_of(&program) {
        ShellKind::Bash => vec!["--rcfile".to_string(), dir.join("bash/damast.bash").display().to_string()],
        ShellKind::Zsh => {
            if let Ok(original) = std::env::var("ZDOTDIR") {
                env.insert("DAMAST_ORIG_ZDOTDIR".to_string(), original);
            }
            env.insert("ZDOTDIR".to_string(), dir.join("zsh").display().to_string());
            env.insert("DAMAST_ZSH".to_string(), dir.join("zsh/damast.zsh").display().to_string());
            Vec::new()
        }
        ShellKind::Fish => {
            let existing = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
            env.insert("XDG_DATA_DIRS".to_string(), format!("{}:{existing}", dir.display()));
            Vec::new()
        }
        ShellKind::Other => Vec::new(),
    };
    Launch { shell: Some(tty::Shell::new(program, args)), env }
}

// --- PTY mit Markierungs-Erkennung --------------------------------------------

/// Hülle um das PTY von alacritty: liest die Ausgabe der Shell, übersetzt die
/// Markierungen und reicht alles andere unverändert weiter.
pub struct MarkingPty {
    inner: tty::Pty,
    reader: MarkReader,
}

impl MarkingPty {
    pub fn new(pty: tty::Pty, state: SharedState, id: u64, sender: UnboundedSender<PtyEvent>) -> io::Result<Self> {
        let file = pty.file().try_clone()?;
        Ok(Self { inner: pty, reader: MarkReader { file, carry: Vec::new(), tmp: Vec::new(), state, id, sender } })
    }

    pub fn child_pid(&self) -> u32 {
        self.inner.child().id()
    }
}

impl EventedReadWrite for MarkingPty {
    type Reader = MarkReader;
    type Writer = File;

    unsafe fn register(&mut self, poll: &Arc<Poller>, event: PollingEvent, mode: PollMode) -> io::Result<()> {
        unsafe { self.inner.register(poll, event, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, event: PollingEvent, mode: PollMode) -> io::Result<()> {
        self.inner.reregister(poll, event, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.inner.deregister(poll)
    }

    fn reader(&mut self) -> &mut MarkReader {
        &mut self.reader
    }

    fn writer(&mut self) -> &mut File {
        self.inner.writer()
    }
}

impl EventedPty for MarkingPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.inner.next_child_event()
    }
}

impl OnResize for MarkingPty {
    fn on_resize(&mut self, size: WindowSize) {
        self.inner.on_resize(size);
    }
}

pub struct MarkReader {
    file: File,
    /// Angefangene Markierung vom Ende des letzten Lesens
    carry: Vec<u8>,
    tmp: Vec<u8>,
    state: SharedState,
    id: u64,
    sender: UnboundedSender<PtyEvent>,
}

const OSC_133: &[u8] = b"\x1b]133;";
const OSC_DAMAST: &[u8] = b"\x1b]6973;";
/// Meldungen von Programmen: OSC 9 (iTerm2/ConEmu) und OSC 777;notify (urxvt/VTE)
const OSC_9: &[u8] = b"\x1b]9;";
const OSC_777: &[u8] = b"\x1b]777;";
const PATTERNS: [&[u8]; 4] = [OSC_133, OSC_DAMAST, OSC_9, OSC_777];
const MAX_SEQUENCE: usize = 256 * 1024;

impl Read for MarkReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        // Übersetzte Markierungen sind höchstens 5x so lang wie das Original
        let max_in = (out.len() / 5).max(64);
        let mut input = std::mem::take(&mut self.carry);
        let mut read_error = None;
        if input.len() < max_in {
            self.tmp.resize(max_in - input.len(), 0);
            match self.file.read(&mut self.tmp) {
                Ok(n) => input.extend_from_slice(&self.tmp[..n]),
                Err(err) => read_error = Some(err),
            }
        }
        if input.is_empty() {
            return match read_error {
                Some(err) => Err(err),
                None => Ok(0),
            };
        }
        let written = self.translate(&input, out);
        if written == 0 {
            // Alles steckt in einer angefangenen Markierung: auf mehr Daten warten
            return Err(read_error.unwrap_or_else(|| ErrorKind::WouldBlock.into()));
        }
        Ok(written)
    }
}

impl MarkReader {
    fn notify(&self, notice: Notice) {
        let _ = self.sender.unbounded_send((self.id, notice));
    }

    /// Kopiert `input` nach `out` und ersetzt dabei die Markierungen.
    fn translate(&mut self, input: &[u8], out: &mut [u8]) -> usize {
        let mut written = 0;
        let push = |out: &mut [u8], written: &mut usize, bytes: &[u8]| {
            out[*written..*written + bytes.len()].copy_from_slice(bytes);
            *written += bytes.len();
        };
        let mut i = 0;
        let mut plain_start = 0;
        while i < input.len() {
            if input[i] != 0x1b {
                i += 1;
                continue;
            }
            let rest = &input[i..];
            let pattern = PATTERNS.into_iter().find(|p| rest.starts_with(p));
            let Some(pattern) = pattern else {
                // Am Ende könnte eine Markierung angeschnitten sein
                if PATTERNS.iter().any(|p| p.starts_with(rest)) {
                    push(out, &mut written, &input[plain_start..i]);
                    self.carry = rest.to_vec();
                    return written;
                }
                i += 1;
                continue;
            };
            // Ende der Sequenz: BEL oder ESC \
            let body_start = i + pattern.len();
            let end = input[body_start..]
                .iter()
                .enumerate()
                .find(|(k, b)| **b == 0x07 || (**b == 0x1b && input.get(body_start + k + 1) == Some(&b'\\')))
                .map(|(k, b)| (body_start + k, if *b == 0x07 { 1 } else { 2 }));
            let Some((body_end, terminator)) = end else {
                if rest.len() < MAX_SEQUENCE {
                    push(out, &mut written, &input[plain_start..i]);
                    self.carry = rest.to_vec();
                    return written;
                }
                i += 1;
                continue;
            };
            push(out, &mut written, &input[plain_start..i]);
            let body = String::from_utf8_lossy(&input[body_start..body_end]).into_owned();
            let replacement = if pattern == OSC_133 {
                self.handle_133(&body)
            } else if pattern == OSC_DAMAST {
                self.handle_damast(&body)
            } else {
                self.handle_notification(pattern == OSC_777, &body);
                String::new()
            };
            push(out, &mut written, replacement.as_bytes());
            i = body_end + terminator;
            plain_start = i;
        }
        push(out, &mut written, &input[plain_start..]);
        written
    }

    /// OSC 9;<text> oder OSC 777;notify;<titel>;<text>. OSC 9;4;… ist eine Fortschrittsanzeige
    /// (z. B. von systemd), keine Meldung.
    fn handle_notification(&self, is_777: bool, body: &str) {
        let (title, text) = if is_777 {
            let mut parts = body.splitn(3, ';');
            if parts.next() != Some("notify") {
                return;
            }
            (parts.next().map(str::to_string), parts.next().unwrap_or_default().to_string())
        } else {
            if body.starts_with("4;") || body.trim().is_empty() {
                return;
            }
            (None, body.to_string())
        };
        let clean = |t: &str| t.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        self.notify(Notice::Notification { title: title.as_deref().map(clean), body: clean(&text) });
    }

    fn handle_133(&mut self, body: &str) -> String {
        let mut state = self.state.lock().unwrap();
        state.integrated = true;
        let mut replacement = String::new();
        let close_output = |state: &mut ShellState, replacement: &mut String| {
            if state.output_open {
                state.output_open = false;
                replacement.push_str("\x1b]8;;\x1b\\");
            }
        };
        match body.chars().next() {
            // Prompt beginnt
            Some('A') => {
                close_output(&mut state, &mut replacement);
                let id = state.new_prompt();
                state.prompt_active = false;
                replacement.push_str(&format!("\x1b]8;id={PROMPT_LINK}{id};damast:p\x1b\\"));
            }
            // Letzte Zeile eines mehrzeiligen Prompts (wird beim Tippen neu gezeichnet,
            // ohne den Anfang des Prompts): wieder als Prompt markieren
            Some('P') => {
                close_output(&mut state, &mut replacement);
                let id = state.current;
                replacement.push_str(&format!("\x1b]8;id={PROMPT_LINK}{id};damast:p\x1b\\"));
            }
            // Prompt endet, Eingabe beginnt
            Some('B') => {
                replacement.push_str("\x1b]8;;\x1b\\");
                state.prompt_active = true;
            }
            // Befehl startet, Ausgabe beginnt
            Some('C') => {
                state.prompt_active = false;
                let id = state.current;
                state.blocks.entry(id).or_default().started = Some(Instant::now());
                state.output_open = true;
                replacement.push_str(&format!("\x1b]8;id={OUTPUT_LINK}{id};damast:o\x1b\\"));
            }
            // Befehl fertig mit Exit-Code
            Some('D') => {
                close_output(&mut state, &mut replacement);
                let id = state.current;
                let exit = body.split(';').nth(1).and_then(|c| c.trim().parse::<i32>().ok()).unwrap_or(0);
                if let Some(block) = state.blocks.get_mut(&id)
                    && block.is_running()
                {
                    let duration = block.started.map(|s| s.elapsed()).unwrap_or_default();
                    block.exit = Some(exit);
                    block.duration = Some(duration);
                    let command = block.command.clone();
                    drop(state);
                    self.notify(Notice::CommandFinished { command, exit, duration });
                }
            }
            _ => {}
        }
        replacement
    }

    fn handle_damast(&mut self, body: &str) -> String {
        let (key, value) = body.split_once(';').unwrap_or((body, ""));
        let mut state = self.state.lock().unwrap();
        match key {
            "cmd" => {
                if let Some(command) = decode_base64(value).and_then(|b| String::from_utf8(b).ok()) {
                    let command = command.trim().to_string();
                    let id = state.current;
                    state.blocks.entry(id).or_default().command = Some(command.clone());
                    drop(state);
                    if !command.is_empty() {
                        self.notify(Notice::CommandStarted { command });
                    }
                }
            }
            "names" => state.names = value.split_whitespace().map(str::to_string).collect(),
            "path" => state.path = Some(value.to_string()),
            "shell" => state.kind = Some(kind_of(value)),
            _ => {}
        }
        String::new()
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in input.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        buffer = (buffer << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

// --- Integrationsskripte ------------------------------------------------------

const BASH_SCRIPT: &str = include_str!("../assets/shell/damast.bash");
const ZSH_ENV: &str = include_str!("../assets/shell/zshenv");
const ZSH_SCRIPT: &str = include_str!("../assets/shell/damast.zsh");
const FISH_SCRIPT: &str = include_str!("../assets/shell/damast.fish");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(decode_base64("bHMgLWxh").unwrap(), b"ls -la");
        assert_eq!(decode_base64("ZWNobyDDpMO2w7w=").unwrap(), "echo äöü".as_bytes());
    }
}
