//! Shell integration: Damast recognizes prompt, input, command and exit code.
//!
//! When the shell starts, a small script is loaded automatically (for bash,
//! zsh and fish), without changing your own .bashrc. The script
//! sends invisible marks (OSC 133 and Damast's own OSC 6973).
//!
//! Damast intercepts these marks before the terminal parser sees them and
//! turns them into invisible links on the cells of prompt and output.
//! These links move with the cell grid (scrolling, wrapping, resizing),
//! so Damast always knows where each command starts.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use futures::channel::mpsc::UnboundedSender;
use polling::{Event as PollingEvent, PollMode, Poller};

use crate::graphics::{self, SharedImages};
use crate::terminal::{Notice, PtyEvent};

/// Prefix of the invisible links for prompts ("dmst-p-<n>") and outputs ("dmst-o-<n>").
/// No colon: in OSC 8 it separates the parameters.
pub const PROMPT_LINK: &str = "dmst-p-";
pub const OUTPUT_LINK: &str = "dmst-o-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
    Other,
}

/// Information about a command (one block = prompt + command + output).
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

/// What Damast knows about the running shell.
#[derive(Debug, Default)]
pub struct ShellState {
    /// At least one mark arrived (integration active)
    pub integrated: bool,
    pub kind: Option<ShellKind>,
    /// Number of the current prompt
    pub current: u64,
    /// Between the end of the prompt and the start of a command: the user is typing
    pub prompt_active: bool,
    pub blocks: HashMap<u64, Block>,
    /// Aliases and functions of the shell (for highlighting)
    pub names: HashSet<String>,
    /// PATH of the shell (may differ from Damast's)
    pub path: Option<String>,
    next: u64,
    output_open: bool,
}

impl ShellState {
    fn new_prompt(&mut self) -> u64 {
        self.next += 1;
        self.current = self.next;
        // Remove old entries so that memory does not grow
        if self.blocks.len() > 4000 {
            let limit = self.next.saturating_sub(3000);
            self.blocks.retain(|id, _| *id >= limit);
        }
        self.current
    }
}

pub type SharedState = Arc<Mutex<ShellState>>;

// --- Starting the shell with integration --------------------------------------

pub struct Launch {
    pub shell: Option<tty::Shell>,
    pub env: HashMap<String, String>,
}

impl Launch {
    /// Start a specific command (arguments stay unchanged).
    pub fn command(program: String, args: Vec<String>) -> Self {
        let mut env = HashMap::new();
        env.insert("DAMAST_STATE".to_string(), state_dir().display().to_string());
        if let Ok(exe) = std::env::current_exe() {
            env.insert("DAMAST_BIN".to_string(), exe.display().to_string());
        }
        Self { shell: Some(tty::Shell::new(program, args)), env }
    }
}

/// macOS would put these under "~/Library/Application Support" (with a space that shell
/// scripts trip over), so Damast uses the same ~/.local folders as on Linux there.
fn xdg_home(linux: Option<PathBuf>, fallback: &str) -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    if cfg!(target_os = "macos") { home.join(fallback) } else { linux.unwrap_or_else(|| home.join(fallback)) }
}

fn integration_dir() -> PathBuf {
    xdg_home(dirs::data_dir(), ".local/share").join("damast").join("shell")
}

pub fn state_dir() -> PathBuf {
    xdg_home(dirs::state_dir().or_else(dirs::data_dir), ".local/state").join("damast")
}

/// Writes the integration scripts (on every start, so that updates arrive).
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

/// Tells the integration script the desired prompt style
/// (applied at the next prompt, without a restart).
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

/// Determines shell, arguments and environment, including the integration.
pub fn launch(configured: &str, integration: bool) -> Launch {
    let mut parts = configured.split_whitespace().map(str::to_string);
    let program = parts.next();
    let args: Vec<String> = parts.collect();
    let program = program
        .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/bash" }.to_string());

    let mut env = HashMap::new();
    env.insert("DAMAST_STATE".to_string(), state_dir().display().to_string());
    if let Ok(exe) = std::env::current_exe() {
        env.insert("DAMAST_BIN".to_string(), exe.display().to_string());
    }
    let dir = integration_dir();

    // Integration only if no custom arguments were given
    if !integration || !args.is_empty() {
        return Launch { shell: Some(tty::Shell::new(program, args)), env };
    }

    // macOS terminals start login shells: only then /etc/zprofile sets up PATH (Homebrew etc.),
    // because apps started from Finder get a minimal environment
    let login = if cfg!(target_os = "macos") { vec!["-l".to_string()] } else { Vec::new() };
    let args = match kind_of(&program) {
        // bash ignores --rcfile as a login shell, so it stays a normal shell (with our rc file)
        ShellKind::Bash => vec!["--rcfile".to_string(), dir.join("bash/damast.bash").display().to_string()],
        ShellKind::Zsh => {
            if let Ok(original) = std::env::var("ZDOTDIR") {
                env.insert("DAMAST_ORIG_ZDOTDIR".to_string(), original);
            }
            env.insert("ZDOTDIR".to_string(), dir.join("zsh").display().to_string());
            env.insert("DAMAST_ZSH".to_string(), dir.join("zsh/damast.zsh").display().to_string());
            login
        }
        ShellKind::Fish => {
            let existing = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
            env.insert("XDG_DATA_DIRS".to_string(), format!("{}:{existing}", dir.display()));
            login
        }
        ShellKind::Other => login,
    };
    Launch { shell: Some(tty::Shell::new(program, args)), env }
}

// --- PTY with mark detection ---------------------------------------------------

/// Wrapper around alacritty's PTY: reads the shell's output, translates the
/// marks and passes everything else on unchanged.
pub struct MarkingPty {
    inner: tty::Pty,
    reader: MarkReader,
}

impl MarkingPty {
    pub fn new(
        pty: tty::Pty,
        state: SharedState,
        images: SharedImages,
        id: u64,
        sender: UnboundedSender<PtyEvent>,
    ) -> io::Result<Self> {
        let file = pty.file().try_clone()?;
        let reader = MarkReader {
            file,
            carry: Vec::new(),
            tmp: Vec::new(),
            state,
            id,
            sender,
            images,
            collecting: None,
            pending_out: Vec::new(),
            kitty_chunks: None,
            iterm_parts: None,
            line: LineScanner::default(),
        };
        Ok(Self { inner: pty, reader })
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
    /// Started beginning of a sequence from the end of the last read
    carry: Vec<u8>,
    tmp: Vec<u8>,
    state: SharedState,
    id: u64,
    sender: UnboundedSender<PtyEvent>,
    images: SharedImages,
    /// Sequence being collected right now (can span many reads)
    collecting: Option<Collect>,
    /// Finished output that did not fit into the parser's buffer any more
    pending_out: Vec<u8>,
    /// Kitty: image in several chunks (m=1), already decoded. Each chunk is
    /// base64-encoded on its own (some programs pad every chunk with "=").
    kitty_chunks: Option<KittyChunks>,
    /// iTerm2: image in several parts (MultipartFile/FilePart/FileEnd)
    iterm_parts: Option<(String, Vec<u8>)>,
    /// Visible text of the current line (for output hooks)
    line: LineScanner,
}

/// Collects visible text line by line (control sequences are skipped).
#[derive(Default)]
struct LineScanner {
    text: String,
    /// 0 = text, 1 = after ESC, 2 = CSI, 3 = OSC/DCS/APC (until BEL or ESC \\)
    state: u8,
    pending: Vec<u8>,
    /// Prompt or typed input (shell integration): these lines are not output
    in_prompt: bool,
}

impl LineScanner {
    /// Returns finished output lines (not prompt and input lines).
    fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let in_prompt = self.in_prompt;
        let lines = self.scan(bytes);
        if in_prompt { Vec::new() } else { lines }
    }

    fn scan(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &b in bytes {
            match self.state {
                0 => match b {
                    0x1b => self.state = 1,
                    b'\n' => {
                        self.flush_pending();
                        lines.push(std::mem::take(&mut self.text));
                    }
                    b'\r' => {}
                    0x08 => {
                        self.text.pop();
                    }
                    _ if b < 0x20 => {}
                    _ => {
                        self.pending.push(b);
                        if self.text.len() + self.pending.len() > 4096 {
                            self.pending.clear();
                        }
                    }
                },
                1 => {
                    self.state = match b {
                        b'[' => 2,
                        b']' | b'P' | b'_' | b'^' | b'X' => 3,
                        _ => 0,
                    }
                }
                2 => {
                    if (0x40..=0x7e).contains(&b) {
                        self.state = 0;
                    }
                }
                _ => {
                    if b == 0x07 {
                        self.state = 0;
                    } else if b == 0x1b {
                        // ESC \\ ends the sequence; the "\\" is skipped in state 1
                        self.state = 1;
                    }
                }
            }
            if self.state == 0 && b >= 0x20 && b != 0x7f {
                // Take multi-byte characters only as a whole
                if let Ok(text) = std::str::from_utf8(&self.pending) {
                    self.text.push_str(text);
                    self.pending.clear();
                }
            }
        }
        lines
    }

    fn flush_pending(&mut self) {
        self.text.push_str(&String::from_utf8_lossy(&self.pending));
        self.pending.clear();
    }
}

/// Kitty image arriving in chunks.
struct KittyChunks {
    command: graphics::KittyCommand,
    data: Vec<u8>,
    /// Base64 characters that do not form a full group of four yet (chunks split anywhere)
    rest: Vec<u8>,
}

/// Decodes a chunk. Full groups of four are decoded, the rest waits for the next
/// chunk. A padded chunk ("=") or the last chunk is decoded completely.
fn decode_chunk(rest: &mut Vec<u8>, chunk: &[u8], last: bool) -> Option<Vec<u8>> {
    rest.extend(chunk.iter().filter(|b| !b.is_ascii_whitespace()));
    let take = if last || rest.last() == Some(&b'=') { rest.len() } else { rest.len() - rest.len() % 4 };
    let decoded = decode_base64_bytes(&rest[..take])?;
    rest.drain(..take);
    Some(decoded)
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Osc133,
    OscDamast,
    Osc9,
    Osc777,
    Osc1337,
    Kitty,
    Sixel(String),
}

impl Kind {
    /// OSC also ends with BEL, APC/DCS only with ESC \
    fn ends_with_bel(&self) -> bool {
        !matches!(self, Kind::Kitty | Kind::Sixel(_))
    }

    fn limit(&self) -> usize {
        match self {
            Kind::Osc1337 | Kind::Kitty | Kind::Sixel(_) => graphics::MAX_SEQUENCE,
            _ => MAX_SEQUENCE,
        }
    }
}

struct Collect {
    kind: Kind,
    body: Vec<u8>,
    /// Too large: discarded, but skipped until its end
    overflow: bool,
}

const OSC_133: &[u8] = b"\x1b]133;";
const OSC_DAMAST: &[u8] = b"\x1b]6973;";
/// Notifications from programs: OSC 9 (iTerm2/ConEmu) and OSC 777;notify (urxvt/VTE)
const OSC_9: &[u8] = b"\x1b]9;";
const OSC_777: &[u8] = b"\x1b]777;";
/// iTerm2 images
const OSC_1337: &[u8] = b"\x1b]1337;";
/// Kitty graphics protocol (APC G)
const APC_KITTY: &[u8] = b"\x1b_G";
const PATTERNS: [(&[u8], Kind); 6] = [
    (OSC_133, Kind::Osc133),
    (OSC_DAMAST, Kind::OscDamast),
    (OSC_9, Kind::Osc9),
    (OSC_777, Kind::Osc777),
    (OSC_1337, Kind::Osc1337),
    (APC_KITTY, Kind::Kitty),
];
/// Primary device attributes: Damast answers itself and reports sixel (4)
const DA1: [&[u8]; 2] = [b"\x1b[c", b"\x1b[0c"];
const DA1_REPLY: &[u8] = b"\x1b[?62;4;22c";
const MAX_SEQUENCE: usize = 256 * 1024;

enum Found {
    Sequence(Kind, usize),
    DeviceAttributes(usize),
    /// Could become a sequence, data is still missing
    Partial,
    Nothing,
}

fn classify(rest: &[u8]) -> Found {
    for (prefix, kind) in PATTERNS.iter() {
        if rest.starts_with(prefix) {
            return Found::Sequence(kind.clone(), prefix.len());
        }
    }
    for da in DA1 {
        if rest.starts_with(da) {
            return Found::DeviceAttributes(da.len());
        }
    }
    // Sixel: ESC P <digits and ;> q
    if rest.starts_with(b"\x1bP") {
        let params_end = rest[2..].iter().position(|b| !(b.is_ascii_digit() || *b == b';')).map(|p| p + 2);
        match params_end {
            Some(end) if rest[end] == b'q' => {
                let params = String::from_utf8_lossy(&rest[2..end]).into_owned();
                return Found::Sequence(Kind::Sixel(params), end + 1);
            }
            Some(_) => return Found::Nothing,
            None if rest.len() < 64 => return Found::Partial,
            None => return Found::Nothing,
        }
    }
    let partial =
        PATTERNS.iter().any(|(p, _)| p.starts_with(rest)) || DA1.iter().any(|d| d.starts_with(rest)) || rest == b"\x1b";
    if partial { Found::Partial } else { Found::Nothing }
}

impl Read for MarkReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            if !self.pending_out.is_empty() {
                let n = self.pending_out.len().min(out.len());
                out[..n].copy_from_slice(&self.pending_out[..n]);
                self.pending_out.drain(..n);
                return Ok(n);
            }
            let mut input = std::mem::take(&mut self.carry);
            self.tmp.resize(out.len().max(4096), 0);
            let read = self.file.read(&mut self.tmp);
            match read {
                Ok(n) => input.extend_from_slice(&self.tmp[..n]),
                Err(err) => {
                    if input.is_empty() {
                        return Err(err);
                    }
                    let produced = self.translate(&input);
                    if produced.is_empty() {
                        return Err(err);
                    }
                    self.pending_out = produced;
                    continue;
                }
            }
            if input.is_empty() {
                // End of the output (shell exited)
                return Ok(0);
            }
            let produced = self.translate(&input);
            if !produced.is_empty() {
                self.pending_out = produced;
            }
            // Nothing visible (e.g. in the middle of an image): keep reading
        }
    }
}

impl MarkReader {
    fn notify(&self, notice: Notice) {
        let _ = self.sender.unbounded_send((self.id, notice));
    }

    fn reply(&self, bytes: Vec<u8>) {
        self.notify(Notice::Reply(bytes));
    }

    /// Passes `input` on, replacing marks and images.
    fn translate(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len() + 64);
        let mut i = 0;
        while i < input.len() {
            if let Some(collect) = &mut self.collecting {
                // ESC at the end of the last chunk, "\\" at the start of this one: sequence ends
                if collect.body.last() == Some(&0x1b) && input[i] == b'\\' {
                    collect.body.pop();
                    i += 1;
                    self.finish(&mut out);
                    continue;
                }
                let bel = collect.kind.ends_with_bel();
                let end = input[i..].iter().enumerate().find_map(|(k, b)| {
                    if bel && *b == 0x07 {
                        Some((k, 1))
                    } else if *b == 0x1b && input.get(i + k + 1) == Some(&b'\\') {
                        Some((k, 2))
                    } else {
                        None
                    }
                });
                let (take, terminator) = match end {
                    Some((k, t)) => (k, Some(t)),
                    None => (input.len() - i, None),
                };
                if !collect.overflow {
                    if collect.body.len() + take > collect.kind.limit() {
                        collect.overflow = true;
                        collect.body = Vec::new();
                    } else {
                        collect.body.extend_from_slice(&input[i..i + take]);
                    }
                }
                i += take;
                if let Some(t) = terminator {
                    i += t;
                    self.finish(&mut out);
                }
                continue;
            }
            let Some(esc) = input[i..].iter().position(|b| *b == 0x1b) else {
                self.scan_output(&input[i..]);
                out.extend_from_slice(&input[i..]);
                break;
            };
            self.scan_output(&input[i..i + esc]);
            out.extend_from_slice(&input[i..i + esc]);
            i += esc;
            match classify(&input[i..]) {
                Found::Sequence(kind, prefix) => {
                    self.collecting = Some(Collect { kind, body: Vec::new(), overflow: false });
                    i += prefix;
                }
                Found::DeviceAttributes(len) => {
                    self.reply(DA1_REPLY.to_vec());
                    i += len;
                }
                Found::Partial => {
                    self.carry = input[i..].to_vec();
                    break;
                }
                Found::Nothing => {
                    self.scan_output(b"\x1b");
                    out.push(0x1b);
                    i += 1;
                }
            }
        }
        out
    }

    /// Output hooks: check the visible text line by line.
    fn scan_output(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || !crate::hooks::watching_output() {
            return;
        }
        for line in self.line.feed(bytes) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            for (generation, hook) in crate::hooks::output_matches(line) {
                self.notify(Notice::OutputMatch { generation, hook, line: line.chars().take(500).collect() });
            }
        }
    }

    /// A sequence is complete: evaluate it and output the replacement.
    fn finish(&mut self, out: &mut Vec<u8>) {
        let Some(collect) = self.collecting.take() else { return };
        if collect.overflow {
            return;
        }
        let body = collect.body;
        let replacement = match collect.kind {
            Kind::Osc133 => self.handle_133(&String::from_utf8_lossy(&body)),
            Kind::OscDamast => self.handle_damast(&String::from_utf8_lossy(&body)),
            Kind::Osc9 | Kind::Osc777 => {
                self.handle_notification(collect.kind == Kind::Osc777, &String::from_utf8_lossy(&body));
                String::new()
            }
            Kind::Osc1337 => self.handle_iterm(&body),
            Kind::Kitty => self.handle_kitty(&body),
            Kind::Sixel(params) => self.handle_sixel(&params, &body),
        };
        out.extend_from_slice(replacement.as_bytes());
    }

    /// Output mark that has to be opened again after an image.
    fn output_link(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        state.output_open.then(|| format!("\x1b]8;id={OUTPUT_LINK}{};damast:o\x1b\\", state.current))
    }

    fn show(&self, placement: graphics::Placement, cursor: graphics::CursorAfter) -> String {
        let link = self.output_link();
        graphics::placeholder(placement, cursor, link.as_deref())
    }

    fn kitty_cursor(command: &graphics::KittyCommand) -> graphics::CursorAfter {
        if command.keep_cursor() { graphics::CursorAfter::Stay } else { graphics::CursorAfter::Right }
    }

    fn handle_kitty(&mut self, body: &[u8]) -> String {
        let split = body.iter().position(|b| *b == b';').unwrap_or(body.len());
        let control = String::from_utf8_lossy(&body[..split]).into_owned();
        let payload = body.get(split + 1..).unwrap_or(&[]);
        let command = graphics::KittyCommand::parse(&control);

        let last = !command.more_chunks();
        // More chunks of an image: only m=… and data
        let mut chunks = match self.kitty_chunks.take() {
            Some(chunks) => chunks,
            None => KittyChunks { command, data: Vec::new(), rest: Vec::new() },
        };
        let Some(decoded) = decode_chunk(&mut chunks.rest, payload, last) else {
            if let Some(bytes) = chunks.command.reply(&Err("EINVAL:base64".into())) {
                self.reply(bytes);
            }
            return String::new();
        };
        if chunks.data.len() + decoded.len() > graphics::MAX_SEQUENCE {
            return String::new();
        }
        chunks.data.extend_from_slice(&decoded);
        if !last {
            self.kitty_chunks = Some(chunks);
            return String::new();
        }
        self.kitty_execute(&chunks.command, &chunks.data)
    }

    fn kitty_execute(&mut self, command: &graphics::KittyCommand, data: &[u8]) -> String {
        let answer = |reader: &Self, result: Result<(), String>| {
            if let Some(bytes) = command.reply(&result) {
                reader.reply(bytes);
            }
        };
        if let Some(err) = command.unsupported() {
            answer(self, Err(err));
            return String::new();
        }
        let action = command.action();
        match action {
            'd' => {
                let mut images = self.images.lock().unwrap();
                match command.delete_target() {
                    'i' | 'I' => images.delete_kitty(command.id()),
                    _ => images.clear(),
                }
                String::new()
            }
            'p' => {
                let placement = self.images.lock().unwrap().place_kitty(command.id(), command.sizing());
                match placement {
                    Some(p) => {
                        answer(self, Ok(()));
                        self.show(p, Self::kitty_cursor(command))
                    }
                    None => {
                        answer(self, Err("ENOENT:unknown image".into()));
                        String::new()
                    }
                }
            }
            't' | 'T' | 'q' => {
                let decoded = command.decode(data);
                match decoded {
                    Err(err) => {
                        answer(self, Err(err));
                        String::new()
                    }
                    // Only a query whether the image would work
                    Ok(_) if action == 'q' => {
                        answer(self, Ok(()));
                        String::new()
                    }
                    Ok(decoded) => {
                        let kitty_id = (command.id() > 0).then_some(command.id());
                        let placement = self.images.lock().unwrap().store(decoded, command.sizing(), kitty_id);
                        answer(self, Ok(()));
                        if action == 'T' { self.show(placement, Self::kitty_cursor(command)) } else { String::new() }
                    }
                }
            }
            // Animations and composition of the Kitty protocol: not supported
            _ => {
                answer(self, Err("EINVAL:action not supported".into()));
                String::new()
            }
        }
    }

    fn handle_iterm(&mut self, body: &[u8]) -> String {
        let text_end = body.iter().position(|b| *b == b':').unwrap_or(body.len());
        let head = String::from_utf8_lossy(&body[..text_end]).into_owned();
        let data = body.get(text_end + 1..).unwrap_or(&[]);
        if let Some(header) = head.strip_prefix("File=") {
            return self.iterm_image(header, data);
        }
        if let Some(header) = head.strip_prefix("MultipartFile=") {
            self.iterm_parts = Some((header.to_string(), Vec::new()));
            return String::new();
        }
        if let Some(part) = String::from_utf8_lossy(body).strip_prefix("FilePart=") {
            if let Some((_, data)) = &mut self.iterm_parts
                && data.len() + part.len() <= graphics::MAX_SEQUENCE
            {
                data.extend_from_slice(part.as_bytes());
            }
            return String::new();
        }
        if body == b"FileEnd"
            && let Some((header, data)) = self.iterm_parts.take()
        {
            return self.iterm_image(&header, &data);
        }
        String::new()
    }

    fn iterm_image(&mut self, header: &str, data_b64: &[u8]) -> String {
        let header = graphics::parse_iterm_header(header);
        if !header.inline {
            // Without inline=1 it would be a download: not supported
            return String::new();
        }
        let Some(data) = decode_base64_bytes(data_b64) else { return String::new() };
        match graphics::decode_file_bytes(&data) {
            Ok(decoded) => {
                let placement = self.images.lock().unwrap().store(decoded, header.sizing, None);
                self.show(placement, graphics::CursorAfter::Right)
            }
            Err(err) => trf!("[image: {err}]\r\n", "[Bild: {err}]\r\n"),
        }
    }

    fn handle_sixel(&mut self, params: &str, data: &[u8]) -> String {
        match graphics::decode_sixel(params, data) {
            Ok(decoded) => {
                let placement = self.images.lock().unwrap().store(decoded, graphics::Sizing::default(), None);
                self.show(placement, graphics::CursorAfter::Below)
            }
            Err(_) => String::new(),
        }
    }

    /// OSC 9;<text> or OSC 777;notify;<title>;<text>. OSC 9;4;… is a progress indicator
    /// (e.g. from systemd), not a notification.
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
            // Prompt starts
            Some('A') => {
                self.line.in_prompt = true;
                close_output(&mut state, &mut replacement);
                let id = state.new_prompt();
                state.prompt_active = false;
                replacement.push_str(&format!("\x1b]8;id={PROMPT_LINK}{id};damast:p\x1b\\"));
            }
            // Last line of a multi-line prompt (redrawn while typing,
            // without the start of the prompt): mark it as prompt again
            Some('P') => {
                close_output(&mut state, &mut replacement);
                let id = state.current;
                replacement.push_str(&format!("\x1b]8;id={PROMPT_LINK}{id};damast:p\x1b\\"));
            }
            // Prompt ends, input starts
            Some('B') => {
                replacement.push_str("\x1b]8;;\x1b\\");
                state.prompt_active = true;
            }
            // Command starts, output starts
            Some('C') => {
                // The line with the typed command is done, what comes now is output
                self.line.text.clear();
                self.line.pending.clear();
                self.line.in_prompt = false;
                state.prompt_active = false;
                let id = state.current;
                state.blocks.entry(id).or_default().started = Some(Instant::now());
                state.output_open = true;
                replacement.push_str(&format!("\x1b]8;id={OUTPUT_LINK}{id};damast:o\x1b\\"));
            }
            // Command finished with exit code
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
            "ssh-failed" => {
                drop(state);
                self.notify(Notice::SshFailed { host: value.to_string() });
            }
            _ => {}
        }
        String::new()
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    decode_base64_bytes(input.as_bytes())
}

/// Base64 (also the URL variant), line breaks and padding characters are skipped.
pub fn decode_base64_bytes(input: &[u8]) -> Option<Vec<u8>> {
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
    for &c in input.iter().filter(|c| !c.is_ascii_whitespace() && **c != b'=') {
        buffer = (buffer << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

// --- Integration scripts -------------------------------------------------------

const BASH_SCRIPT: &str = include_str!("../assets/shell/damast.bash");
const ZSH_ENV: &str = include_str!("../assets/shell/zshenv");
const ZSH_SCRIPT: &str = include_str!("../assets/shell/damast.zsh");
const FISH_SCRIPT: &str = include_str!("../assets/shell/damast.fish");

#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> (MarkReader, SharedImages) {
        let (sender, _receiver) = futures::channel::mpsc::unbounded();
        let images: SharedImages = Arc::new(Mutex::new(crate::graphics::ImageStore::new(64)));
        {
            let mut store = images.lock().unwrap();
            store.cell = (8.0, 16.0);
            store.columns = 120;
            store.lines = 40;
        }
        let reader = MarkReader {
            file: File::open("/dev/null").unwrap(),
            carry: Vec::new(),
            tmp: Vec::new(),
            state: Arc::new(Mutex::new(ShellState::default())),
            id: 1,
            sender,
            images: images.clone(),
            collecting: None,
            pending_out: Vec::new(),
            kitty_chunks: None,
            iterm_parts: None,
            line: LineScanner::default(),
        };
        (reader, images)
    }

    #[test]
    fn kitty_from_chafa_in_pieces() {
        let Ok(data) = std::fs::read("/tmp/t/chafa_kitty.out") else { return };
        // For comparison: all payload together
        let text = String::from_utf8_lossy(&data);
        let mut expected = Vec::new();
        for part in text.split("\x1b_G").skip(1) {
            let body = part.split("\x1b\\").next().unwrap();
            if let Some((_, payload)) = body.split_once(';') {
                expected.extend(decode_base64_bytes(payload.as_bytes()).unwrap());
            }
        }
        for step in [7usize, 100, 4096, data.len()] {
            let (mut reader, images) = reader();
            let mut out = Vec::new();
            for chunk in data.chunks(step) {
                let mut input = std::mem::take(&mut reader.carry);
                input.extend_from_slice(chunk);
                out.extend(reader.translate(&input));
            }
            let store = images.lock().unwrap();
            assert_eq!(store.images.len(), 1, "Stückgröße {step}");
            let text = String::from_utf8_lossy(&out);
            assert!(text.contains("dmst-i-1-0"), "Platzhalter fehlt");
            drop(store);
            // Same bytes as in the original
            let (cmd, payload) = {
                let all = String::from_utf8_lossy(&data);
                let first = all.split("\x1b_G").nth(1).unwrap().split("\x1b\\").next().unwrap().to_string();
                (crate::graphics::KittyCommand::parse(&first), expected.clone())
            };
            let decoded = cmd.decode(&payload).unwrap();
            assert_eq!(decoded.frames[0].0.dimensions(), (240, 40));
            assert_eq!(payload.len(), 240 * 40 * 4, "Bytes pro Teil dekodiert");
            // The stored image matches the original data
            let store = images.lock().unwrap();
            let stored = store.images.values().next().unwrap();
            assert_eq!(stored.display, (240.0, 80.0));
        }
    }

    #[test]
    fn kitty_chunks_split_anywhere() {
        // Continuous base64 stream, split at an odd position (e.g. 5 characters + rest)
        let raw: Vec<u8> = (0..2 * 2 * 3).map(|i| i as u8 * 20).collect();
        let b64 = crate::show::tests_encode(&raw);
        let (first, second) = b64.split_at(5);
        let (mut reader, images) = reader();
        let input = format!("\x1b_Ga=T,f=24,s=2,v=2,m=1;{first}\x1b\\\x1b_Gm=0;{second}\x1b\\");
        let out = reader.translate(input.as_bytes());
        assert!(String::from_utf8_lossy(&out).contains("dmst-i-"));
        assert_eq!(images.lock().unwrap().images.len(), 1);
    }

    #[test]
    fn scans_lines() {
        let mut scanner = LineScanner::default();
        let lines = scanner.feed(b"\x1b[31mERROR\x1b[0m: Datei \xc3\xa4\r\nzweite \x1b]8;;x\x1b\\Zeile");
        assert_eq!(lines, vec!["ERROR: Datei ä".to_string()]);
        assert_eq!(scanner.feed(b"\n"), vec!["zweite Zeile".to_string()]);
    }

    #[test]
    fn base64() {
        assert_eq!(decode_base64("bHMgLWxh").unwrap(), b"ls -la");
        assert_eq!(decode_base64("ZWNobyDDpMO2w7w=").unwrap(), "echo äöü".as_bytes());
    }
}
