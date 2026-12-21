//! Hooks: "when X happens, do Y" – defined in ~/.config/damast/hooks.toml.
//!
//! Triggers: SSH connection, command finished, text in the output, folder change and
//! "before running" (confirmation for dangerous commands).
//! Actions: run a command, type text, desktop notification, push, highlight,
//! color the tab, confirmation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use regex::{Regex, RegexBuilder};
use serde::Deserialize;

// --- File ------------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HookFile {
    #[serde(default)]
    push: PushConfig,
    #[serde(default, rename = "hook")]
    hooks: Vec<HookDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    /// SSH connection established
    Ssh,
    /// Command finished (shell integration)
    Finished,
    /// Text in the output
    Output,
    /// Changed into a folder
    Cd,
    /// Before running a typed command
    Before,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn list(&self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s.clone()],
            OneOrMany::Many(v) => v.clone(),
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct HookDef {
    name: String,
    // "enable" is a common slip, accept it too
    #[serde(default = "yes", alias = "enable")]
    enabled: bool,
    on: Trigger,
    // Conditions
    host: Option<String>,
    group: Option<String>,
    command: Option<String>,
    exit: Option<String>,
    min_seconds: Option<u64>,
    pattern: Option<String>,
    dir: Option<String>,
    /// Exception: if this pattern matches, the hook does not apply (command, line, host or folder)
    except: Option<String>,
    // Actions
    run: Option<String>,
    #[serde(rename = "type")]
    type_text: Option<String>,
    notify: Option<String>,
    push: Option<OneOrMany>,
    message: Option<String>,
    highlight: Option<bool>,
    tab_color: Option<String>,
    confirm: Option<String>,
    /// Minimum interval in seconds between two firings (output hooks)
    cooldown: Option<u64>,
}

/// Secret directly, from a file or from an environment variable.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Secret {
    value: Option<String>,
    file: Option<String>,
    env: Option<String>,
}

impl Secret {
    fn resolve(&self, what: &str) -> Result<String, String> {
        if let Some(value) = &self.value
            && !value.is_empty()
        {
            return Ok(value.clone());
        }
        if let Some(file) = &self.file {
            return std::fs::read_to_string(expand_home(file))
                .map(|s| s.trim().to_string())
                .map_err(|e| trf!("{what}: file {file}: {e}", "{what}: Datei {file}: {e}"));
        }
        if let Some(env) = &self.env {
            return std::env::var(env)
                .map_err(|_| trf!("{what}: variable {env} not set", "{what}: Variable {env} nicht gesetzt"));
        }
        Err(trf!("{what} missing", "{what} fehlt"))
    }
}

/// Reads `token`, `token_file`, `token_env` (or `user`, `user_file`, `user_env`).
macro_rules! secret_fields {
    ($name:ident { $($field:ident, $file:ident, $env:ident;)* } $($extra:tt)*) => {
        #[derive(Debug, Clone, Default, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $name {
            $(
                $field: Option<String>,
                $file: Option<String>,
                $env: Option<String>,
            )*
            $($extra)*
        }
        impl $name {
            $(
                fn $field(&self) -> Result<String, String> {
                    Secret { value: self.$field.clone(), file: self.$file.clone(), env: self.$env.clone() }
                        .resolve(stringify!($field))
                }
            )*
        }
    };
}

secret_fields!(Pushover { token, token_file, token_env; user, user_file, user_env; });
secret_fields!(Gotify { token, token_file, token_env; } url: String, priority: Option<u8>,);
secret_fields!(Ntfy { token, token_file, token_env; } url: Option<String>, topic: String,);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Webhook {
    url: String,
    /// Custom body, {title} and {message} are replaced. Without: JSON for the common services.
    body: Option<String>,
    content_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PushConfig {
    pushover: Option<Pushover>,
    gotify: Option<Gotify>,
    ntfy: Option<Ntfy>,
    webhook: Option<Webhook>,
}

// --- Checked hooks -----------------------------------------------------------------------

pub struct Hook {
    def: HookDef,
    command: Option<Regex>,
    pattern: Option<Regex>,
    except: Option<Regex>,
}

impl Hook {
    pub fn trigger(&self) -> Trigger {
        self.def.on
    }

    pub fn tab_color(&self) -> Option<&str> {
        self.def.tab_color.as_deref()
    }

    pub fn type_text(&self, ctx: &Context) -> Option<String> {
        self.def.type_text.as_ref().map(|t| ctx.fill(t).replace("\\n", "\r").replace('\n', "\r"))
    }

    pub fn confirm_text(&self, ctx: &Context) -> String {
        match &self.def.confirm {
            Some(text) => ctx.fill(text),
            None => match &ctx.host {
                Some(host) => trf!("Really run this on {host}?\n{}", "Wirklich auf {host} ausführen?\n{}", ctx.line),
                None => trf!("Really run this?\n{}", "Wirklich ausführen?\n{}", ctx.line),
            },
        }
    }

    /// Does the hook match this situation?
    pub fn matches(&self, ctx: &Context) -> bool {
        let def = &self.def;
        if !def.enabled {
            return false;
        }
        // Exception against what the trigger is about
        if let Some(except) = &self.except {
            let subject = match def.on {
                Trigger::Finished => ctx.command.as_str(),
                Trigger::Output | Trigger::Before => ctx.line.as_str(),
                Trigger::Ssh => ctx.host.as_deref().unwrap_or(""),
                Trigger::Cd => ctx.dir.as_deref().unwrap_or(""),
            };
            if except.is_match(subject.trim()) {
                return false;
            }
        }
        if let Some(host) = &def.host
            && !ctx.host.as_deref().is_some_and(|h| glob(&host.to_lowercase(), &h.to_lowercase()))
        {
            return false;
        }
        if let Some(group) = &def.group
            && !ctx.group.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(group))
        {
            return false;
        }
        match def.on {
            Trigger::Ssh => true,
            Trigger::Finished => {
                let exit_ok = match def.exit.as_deref().unwrap_or("any") {
                    "error" => ctx.exit.is_some_and(|e| e != 0),
                    "ok" => ctx.exit == Some(0),
                    _ => true,
                };
                exit_ok
                    && def.min_seconds.is_none_or(|min| ctx.duration.is_some_and(|d| d.as_secs() >= min))
                    && self.command.as_ref().is_none_or(|re| re.is_match(&ctx.command))
            }
            Trigger::Output => self.pattern.as_ref().is_some_and(|re| re.is_match(&ctx.line)),
            Trigger::Cd => def
                .dir
                .as_ref()
                .is_some_and(|pattern| ctx.dir.as_deref().is_some_and(|d| dir_matches(&expand_home(pattern), d))),
            Trigger::Before => self.command.as_ref().is_some_and(|re| re.is_match(&ctx.line)),
        }
    }
}

/// What is known when a hook fires (for placeholders and environment variables).
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub command: String,
    pub exit: Option<i32>,
    pub duration: Option<Duration>,
    pub host: Option<String>,
    pub group: Option<String>,
    pub dir: Option<String>,
    /// Line (output match or typed command)
    pub line: String,
}

impl Context {
    /// Replaces {command}, {exit}, {duration}, {host}, {group}, {dir}, {line}.
    pub fn fill(&self, text: &str) -> String {
        let duration = self.duration.map(|d| format!("{} s", d.as_secs())).unwrap_or_default();
        text.replace("{command}", &self.command)
            .replace("{exit}", &self.exit.map(|e| e.to_string()).unwrap_or_default())
            .replace("{duration}", &duration)
            .replace("{host}", self.host.as_deref().unwrap_or(""))
            .replace("{group}", self.group.as_deref().unwrap_or(""))
            .replace("{dir}", self.dir.as_deref().unwrap_or(""))
            .replace("{line}", &self.line)
    }

    fn env(&self, hook: &str) -> Vec<(String, String)> {
        let mut env = vec![
            ("DAMAST_HOOK".into(), hook.to_string()),
            ("DAMAST_COMMAND".into(), self.command.clone()),
            ("DAMAST_LINE".into(), self.line.clone()),
        ];
        if let Some(exit) = self.exit {
            env.push(("DAMAST_EXIT".into(), exit.to_string()));
        }
        if let Some(d) = self.duration {
            env.push(("DAMAST_DURATION".into(), d.as_secs().to_string()));
        }
        for (key, value) in [("DAMAST_HOST", &self.host), ("DAMAST_GROUP", &self.group), ("DAMAST_DIR", &self.dir)] {
            if let Some(value) = value {
                env.push((key.into(), value.clone()));
            }
        }
        env
    }
}

// --- Shared data for filter and widget ---------------------------------------------------

/// Output hooks with actions: (number, pattern). The filter checks every line with them.
static OUTPUT_WATCH: RwLock<Vec<(usize, Regex)>> = RwLock::new(Vec::new());
/// Output hooks with highlighting: the widget colors matching lines
static HIGHLIGHT: RwLock<Vec<Regex>> = RwLock::new(Vec::new());
/// Are there "before" hooks? Then the widget intercepts Enter.
static BEFORE: AtomicBool = AtomicBool::new(false);
/// Counts reloads, so that old matches do not go to the wrong hook
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn has_before() -> bool {
    BEFORE.load(Ordering::Relaxed)
}

pub fn watching_output() -> bool {
    OUTPUT_WATCH.read().is_ok_and(|w| !w.is_empty())
}

/// Output hooks matching this line: (generation, number).
pub fn output_matches(line: &str) -> Vec<(u64, usize)> {
    let generation = GENERATION.load(Ordering::Relaxed);
    OUTPUT_WATCH
        .read()
        .map(|w| w.iter().filter(|(_, re)| re.is_match(line)).map(|(i, _)| (generation, *i)).collect())
        .unwrap_or_default()
}

pub fn highlighted(line: &str) -> bool {
    HIGHLIGHT.read().is_ok_and(|h| h.iter().any(|re| re.is_match(line)))
}

pub fn has_highlight() -> bool {
    HIGHLIGHT.read().is_ok_and(|h| !h.is_empty())
}

// --- Loading -----------------------------------------------------------------------------

pub struct Hooks {
    pub hooks: Vec<Hook>,
    push: PushConfig,
    modified: Option<SystemTime>,
    last_fired: HashMap<usize, Instant>,
}

impl Hooks {
    pub fn empty() -> Self {
        Self { hooks: Vec::new(), push: PushConfig::default(), modified: None, last_fired: HashMap::new() }
    }

    /// Reloads if the file changed. `Some(Err)`: error to show,
    /// `Some(Ok)`: reloaded, `None`: unchanged.
    pub fn reload_if_changed(&mut self) -> Option<Result<(), String>> {
        let path = path();
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if modified == self.modified {
            return None;
        }
        self.modified = modified;
        Some(self.load(&path))
    }

    fn load(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        restrict_permissions(path);
        let file: HookFile = toml::from_str(&text).map_err(|e| format!("hooks.toml: {}", e.message()))?;
        let mut hooks = Vec::new();
        for def in file.hooks {
            let regex = |pattern: &Option<String>, what: &str| -> Result<Option<Regex>, String> {
                pattern
                    .as_ref()
                    .map(|p| {
                        RegexBuilder::new(p).case_insensitive(true).build().map_err(|_| {
                            trf!(
                                "hooks.toml, hook “{}”: {what} is not a valid pattern",
                                "hooks.toml, Hook „{}“: {what} ist kein gültiges Muster",
                                def.name
                            )
                        })
                    })
                    .transpose()
            };
            let command = regex(&def.command, "command")?;
            let pattern = regex(&def.pattern, "pattern")?;
            let except = regex(&def.except, "except")?;
            let missing = match def.on {
                Trigger::Output if pattern.is_none() => Some("pattern"),
                Trigger::Before if command.is_none() => Some("command"),
                Trigger::Cd if def.dir.is_none() => Some("dir"),
                _ => None,
            };
            if let Some(field) = missing {
                return Err(trf!(
                    "hooks.toml, hook “{}”: {field} missing",
                    "hooks.toml, Hook „{}“: {field} fehlt",
                    def.name
                ));
            }
            if let Some(list) = &def.push {
                for provider in list.list() {
                    if !["pushover", "gotify", "ntfy", "webhook"].contains(&provider.as_str()) {
                        return Err(trf!(
                            "hooks.toml, hook “{}”: unknown push service “{provider}”",
                            "hooks.toml, Hook „{}“: unbekannter Push-Dienst „{provider}“",
                            def.name
                        ));
                    }
                }
            }
            hooks.push(Hook { def, command, pattern, except });
        }
        self.hooks = hooks;
        self.push = file.push;
        self.last_fired.clear();
        self.publish();
        Ok(())
    }

    /// Gives filter and widget the current patterns.
    fn publish(&self) {
        GENERATION.fetch_add(1, Ordering::Relaxed);
        let active = || self.hooks.iter().enumerate().filter(|(_, h)| h.def.enabled);
        let watch: Vec<(usize, Regex)> = active()
            .filter(|(_, h)| h.def.on == Trigger::Output && h.has_alert())
            .filter_map(|(i, h)| h.pattern.clone().map(|re| (i, re)))
            .collect();
        let highlight: Vec<Regex> = active()
            .filter(|(_, h)| h.def.on == Trigger::Output && h.def.highlight.unwrap_or(true))
            .filter_map(|(_, h)| h.pattern.clone())
            .collect();
        if let Ok(mut w) = OUTPUT_WATCH.write() {
            *w = watch;
        }
        if let Ok(mut h) = HIGHLIGHT.write() {
            *h = highlight;
        }
        BEFORE.store(active().any(|(_, h)| h.def.on == Trigger::Before), Ordering::Relaxed);
    }

    /// Matching hooks for a trigger (numbers).
    pub fn matching(&self, trigger: Trigger, ctx: &Context) -> Vec<usize> {
        self.hooks.iter().enumerate().filter(|(_, h)| h.def.on == trigger && h.matches(ctx)).map(|(i, _)| i).collect()
    }

    pub fn current_generation(&self) -> u64 {
        GENERATION.load(Ordering::Relaxed)
    }

    /// Minimum interval kept? (output hooks: default 10 s)
    pub fn ready(&mut self, index: usize) -> bool {
        let Some(hook) = self.hooks.get(index) else { return false };
        let default = if hook.def.on == Trigger::Output { 10 } else { 0 };
        let cooldown = Duration::from_secs(hook.def.cooldown.unwrap_or(default));
        let now = Instant::now();
        if self.last_fired.get(&index).is_some_and(|t| now.duration_since(*t) < cooldown) {
            return false;
        }
        self.last_fired.insert(index, now);
        true
    }

    /// Runs the actions that need no terminal: command, notification, push.
    /// Typing, highlighting and tab color are handled by the app.
    pub fn run_side_effects(&self, index: usize, ctx: &Context) {
        let Some(hook) = self.hooks.get(index) else { return };
        let def = &hook.def;
        crate::debug_log!("{}", trf!("hook “{}” fired", "Hook „{}“ ausgelöst", def.name));
        let message = def.message.as_ref().map(|m| ctx.fill(m)).unwrap_or_else(|| default_message(def.on, ctx));
        if let Some(run) = &def.run {
            let mut command = std::process::Command::new("sh");
            command.arg("-c").arg(ctx.fill(run)).envs(ctx.env(&def.name));
            command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
            command.stderr(std::process::Stdio::null());
            if let Err(err) = command.spawn() {
                eprintln!("damast: hook “{}”: command not started: {err}", def.name);
            }
        }
        if let Some(text) = &def.notify {
            let body = if text.is_empty() { message.clone() } else { ctx.fill(text) };
            crate::send_notification(&def.name, &body, "dialog-information");
        }
        if let Some(list) = &def.push {
            for provider in list.list() {
                let push = self.push.clone();
                let (title, message) = (def.name.clone(), message.clone());
                std::thread::spawn(move || {
                    if let Err(err) = send_push(&push, &provider, &title, &message) {
                        eprintln!("damast: push via {provider}: {err}");
                        crate::send_notification(
                            tr!("Damast: push failed", "Damast: Push fehlgeschlagen"),
                            &format!("{provider}: {err}"),
                            "dialog-error",
                        );
                    }
                });
            }
        }
    }
}

impl Hook {
    /// Does the hook have actions besides highlighting?
    fn has_alert(&self) -> bool {
        let d = &self.def;
        d.run.is_some() || d.notify.is_some() || d.push.is_some() || d.type_text.is_some()
    }
}

fn default_message(trigger: Trigger, ctx: &Context) -> String {
    match trigger {
        Trigger::Finished => match ctx.exit {
            Some(0) => format!("✓ {} ({})", ctx.command, ctx.fill("{duration}")),
            Some(code) => {
                trf!("✗ {} – error {code} ({})", "✗ {} – Fehler {code} ({})", ctx.command, ctx.fill("{duration}"))
            }
            None => ctx.command.clone(),
        },
        Trigger::Ssh => format!("SSH: {}", ctx.host.as_deref().unwrap_or("")),
        Trigger::Cd => trf!("Folder: {}", "Ordner: {}", ctx.dir.as_deref().unwrap_or("")),
        Trigger::Output | Trigger::Before => ctx.line.clone(),
    }
}

// --- Push ----------------------------------------------------------------------------------

fn send_push(config: &PushConfig, provider: &str, title: &str, message: &str) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
    let fail = |e: ureq::Error| e.to_string();
    match provider {
        "pushover" => {
            let c = config.pushover.as_ref().ok_or(tr!("[push.pushover] missing", "[push.pushover] fehlt"))?;
            let (token, user) = (c.token()?, c.user()?);
            agent
                .post("https://api.pushover.net/1/messages.json")
                .send_form([("token", token.as_str()), ("user", user.as_str()), ("title", title), ("message", message)])
                .map_err(fail)?;
        }
        "gotify" => {
            let c = config.gotify.as_ref().ok_or(tr!("[push.gotify] missing", "[push.gotify] fehlt"))?;
            let url = format!("{}/message", c.url.trim_end_matches('/'));
            let body = serde_json_like(&[
                ("title", title.to_string()),
                ("message", message.to_string()),
                ("priority", c.priority.unwrap_or(5).to_string()),
            ]);
            agent
                .post(&url)
                .header("X-Gotify-Key", &c.token()?)
                .header("Content-Type", "application/json")
                .send(body)
                .map_err(fail)?;
        }
        "ntfy" => {
            let c = config.ntfy.as_ref().ok_or(tr!("[push.ntfy] missing", "[push.ntfy] fehlt"))?;
            let base = c.url.as_deref().unwrap_or("https://ntfy.sh").trim_end_matches('/');
            let mut request = agent.post(&format!("{base}/{}", c.topic)).header("Title", title);
            if let Ok(token) = c.token() {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
            request.send(message).map_err(fail)?;
        }
        "webhook" => {
            let c = config.webhook.as_ref().ok_or(tr!("[push.webhook] missing", "[push.webhook] fehlt"))?;
            let (body, content_type) = match &c.body {
                Some(template) => (
                    template.replace("{title}", title).replace("{message}", message),
                    c.content_type.clone().unwrap_or_else(|| "application/json".into()),
                ),
                // Fits Discord (content), Home Assistant, Matrix bots and custom services
                None => (
                    serde_json_like(&[
                        ("title", title.to_string()),
                        ("message", message.to_string()),
                        ("content", format!("**{title}**\n{message}")),
                        ("text", format!("{title}: {message}")),
                    ]),
                    "application/json".into(),
                ),
            };
            agent.post(&c.url).header("Content-Type", &content_type).send(body).map_err(fail)?;
        }
        other => return Err(trf!("unknown push service {other}", "unbekannter Push-Dienst {other}")),
    }
    Ok(())
}

/// Small JSON object from text fields (numbers as numbers).
fn serde_json_like(fields: &[(&str, String)]) -> String {
    let mut map = serde_json::Map::new();
    for (key, value) in fields {
        let json = value.parse::<i64>().map(serde_json::Value::from).unwrap_or_else(|_| value.clone().into());
        map.insert(key.to_string(), json);
    }
    serde_json::Value::Object(map).to_string()
}

// --- Helpers -------------------------------------------------------------------------------

pub fn path() -> PathBuf {
    crate::config::dir().join("hooks.toml")
}

/// Creates the file with examples if it does not exist yet.
pub fn ensure_exists() {
    let path = path();
    if !path.exists() {
        let _ = std::fs::write(&path, tr!(TEMPLATE_EN, TEMPLATE_DE));
        restrict_permissions(&path);
    }
}

/// Only the user may read it (it can contain push tokens).
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path)
        && meta.permissions().mode() & 0o077 != 0
    {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

fn expand_home(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().map(|h| h.join(rest).display().to_string()).unwrap_or_else(|| path.to_string()),
        None => path.to_string(),
    }
}

/// Folder condition. On some systems (Fedora Atomic, Bazzite) /home is a link to
/// /var/home and the shell reports the real path: both spellings count.
fn dir_matches(pattern: &str, dir: &str) -> bool {
    glob(pattern, dir) || home_alias(dir).is_some_and(|alt| glob(pattern, &alt))
}

/// The same folder written below $HOME instead of the real home path (or the other way round).
fn home_alias(dir: &str) -> Option<String> {
    let home = dirs::home_dir()?;
    let real = std::fs::canonicalize(&home).ok()?;
    if real == home {
        return None;
    }
    let (home, real) = (home.display().to_string(), real.display().to_string());
    let swap = |from: &str, to: &str| {
        let rest = dir.strip_prefix(from)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
    };
    swap(&real, &home).or_else(|| swap(&home, &real))
}

/// Simple wildcards: * any number of characters, ? exactly one.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

const TEMPLATE_EN: &str = r##"# Damast hooks: "when X happens, do Y".
# Changes take effect immediately. All examples are switched off (enabled = false).
#
# Triggers (on):
#   "ssh"       SSH connection established         Conditions: host, group
#   "finished"  Command finished (shell integration) Conditions: command, exit ("error"/"ok"/"any"), min_seconds
#   "output"    Text in the output                 Condition:  pattern (regular expression)
#   "cd"        Changed into a folder              Condition:  dir (with * and ?)
#   "before"    Before running (Enter)             Conditions: command (regular expression), host, group
#   For all:    except = pattern for exceptions (command, line, host or folder), e.g. '^(ssh|htop)\b'
#
# Actions:
#   run       = command on this machine (sh -c). Variables: DAMAST_HOOK, DAMAST_COMMAND,
#               DAMAST_EXIT, DAMAST_DURATION, DAMAST_HOST, DAMAST_GROUP, DAMAST_DIR, DAMAST_LINE
#   type      = type text into the terminal ("\n" = Enter)
#   notify    = desktop notification ("" = default text)
#   push      = "pushover", "gotify", "ntfy", "webhook" or a list of them
#   message   = text for notification and push
#   highlight = highlight the line (only "output", default: on)
#   tab_color = color the tab: "red", "orange", "yellow", "green", "cyan", "blue", "purple"
#               (only "ssh" and "cd", as long as the connection or folder lasts)
#   confirm   = confirmation text (only "before")
#   cooldown  = seconds until the hook may fire again (default for "output": 10)
#   enabled   = false switches a hook off (default: on)
#
# Placeholders in texts: {command} {exit} {duration} {host} {group} {dir} {line}
#
# Only you can read this file (chmod 600). If you want to share or back it up,
# read tokens from a file or a variable instead:
#   token = "…"   or   token_file = "~/.secrets/pushover"   or   token_env = "PUSHOVER_TOKEN"

# --- Push services (fill in only the ones you need) ---

# [push.pushover]
# token = "application token"
# user = "user key"

# [push.gotify]
# url = "https://gotify.example.org"
# token = "app token"
# priority = 5

# [push.ntfy]
# url = "https://ntfy.sh"          # or your own server
# topic = "my-secret-topic"
# token = ""                       # only for a protected topic

# [push.webhook]
# url = "https://discord.com/api/webhooks/…"
# Without body, JSON with title, message, content (Discord) and text is sent.
# body = '{"text": "{title}: {message}"}'

# --- Examples ---

[[hook]]
name = "Homelab status"
enabled = false
on = "ssh"
group = "Homelab"
type = "pveversion; uptime\n"
tab_color = "green"

[[hook]]
name = "Long command failed"
enabled = false
on = "finished"
exit = "error"
min_seconds = 60
# Interactive programs run long on purpose: do not report them
except = '^(sudo\s+)?(ssh|htop|top|btop|nano|vim?|nvim|less|more|man|watch|tail\s+-f|journalctl\s+-f)\b'
push = "pushover"
message = "✗ {command} (error {exit} after {duration})"

[[hook]]
name = "Errors in the output"
enabled = false
on = "output"
pattern = "error|permission denied|failed"
highlight = true

[[hook]]
name = "Projects"
enabled = false
on = "cd"
dir = "~/Projects/*"
type = "git status -sb\n"

[[hook]]
name = "Careful on production servers"
enabled = false
on = "before"
group = "Production"
command = '(^|\s)(rm\s+-rf|reboot|shutdown|poweroff|dd\s|mkfs)'
confirm = "Really run this on {host}?\n{line}"
"##;

const TEMPLATE_DE: &str = r##"# Damast-Hooks: "wenn X passiert, mach Y".
# Änderungen wirken sofort. Alle Beispiele sind ausgeschaltet (enabled = false).
#
# Auslöser (on):
#   "ssh"       SSH-Verbindung aufgebaut           Bedingungen: host, group
#   "finished"  Befehl fertig (Shell-Integration)  Bedingungen: command, exit ("error"/"ok"/"any"), min_seconds
#   "output"    Text in der Ausgabe                Bedingung:   pattern (regulärer Ausdruck)
#   "cd"        In einen Ordner gewechselt         Bedingung:   dir (mit * und ?)
#   "before"    Vor dem Ausführen (Enter)          Bedingungen: command (regulärer Ausdruck), host, group
#   Bei allen:  except = Muster für Ausnahmen (Befehl, Zeile, Host bzw. Ordner), z. B. '^(ssh|htop)\b'
#
# Aktionen:
#   run       = Befehl auf diesem Rechner (sh -c). Variablen: DAMAST_HOOK, DAMAST_COMMAND,
#               DAMAST_EXIT, DAMAST_DURATION, DAMAST_HOST, DAMAST_GROUP, DAMAST_DIR, DAMAST_LINE
#   type      = Text ins Terminal tippen ("\n" = Enter)
#   notify    = Desktop-Meldung ("" = Standardtext)
#   push      = "pushover", "gotify", "ntfy", "webhook" oder eine Liste davon
#   message   = Text für Meldung und Push
#   highlight = Zeile hervorheben (nur "output", Standard: an)
#   tab_color = Tab einfärben: "red", "orange", "yellow", "green", "cyan", "blue", "purple"
#               (nur "ssh" und "cd", solange die Verbindung bzw. der Ordner besteht)
#   confirm   = Rückfrage-Text (nur "before")
#   cooldown  = Sekunden bis zur nächsten Auslösung (Standard bei "output": 10)
#   enabled   = false schaltet einen Hook aus (Standard: an)
#
# Platzhalter in Texten: {command} {exit} {duration} {host} {group} {dir} {line}
#
# Diese Datei ist nur für dich lesbar (chmod 600). Tokens lieber aus einer Datei oder
# Variablen lesen, wenn du die Datei teilen oder sichern willst:
#   token = "…"   oder   token_file = "~/.secrets/pushover"   oder   token_env = "PUSHOVER_TOKEN"

# --- Push-Dienste (nur die nötigen ausfüllen) ---

# [push.pushover]
# token = "Anwendungs-Token"
# user = "Benutzerschlüssel"

# [push.gotify]
# url = "https://gotify.example.org"
# token = "App-Token"
# priority = 5

# [push.ntfy]
# url = "https://ntfy.sh"          # oder eigener Server
# topic = "mein-geheimes-thema"
# token = ""                       # nur bei geschütztem Thema

# [push.webhook]
# url = "https://discord.com/api/webhooks/…"
# Ohne body wird JSON mit title, message, content (Discord) und text gesendet.
# body = '{"text": "{title}: {message}"}'

# --- Beispiele ---

[[hook]]
name = "Homelab-Status"
enabled = false
on = "ssh"
group = "Homelab"
type = "pveversion; uptime\n"
tab_color = "green"

[[hook]]
name = "Langer Befehl fehlgeschlagen"
enabled = false
on = "finished"
exit = "error"
min_seconds = 60
# Interaktive Programme laufen absichtlich lange: nicht melden
except = '^(sudo\s+)?(ssh|htop|top|btop|nano|vim?|nvim|less|more|man|watch|tail\s+-f|journalctl\s+-f)\b'
push = "pushover"
message = "✗ {command} (Fehler {exit} nach {duration})"

[[hook]]
name = "Fehler in der Ausgabe"
enabled = false
on = "output"
pattern = "error|permission denied|failed"
highlight = true

[[hook]]
name = "Projekte"
enabled = false
on = "cd"
dir = "~/Projekte/*"
type = "git status -sb\n"

[[hook]]
name = "Vorsicht auf Produktivservern"
enabled = false
on = "before"
group = "Produktion"
command = '(^|\s)(rm\s+-rf|reboot|shutdown|poweroff|dd\s|mkfs)'
confirm = "Wirklich auf {host} ausführen?\n{line}"
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        for template in [TEMPLATE_EN, TEMPLATE_DE] {
            let file: HookFile = toml::from_str(template).expect("template is valid");
            assert_eq!(file.hooks.len(), 5);
            assert!(file.hooks.iter().all(|h| !h.enabled));
        }
    }

    #[test]
    fn globs() {
        assert!(glob("pve*", "pve01"));
        assert!(glob("/home/max/Projekte/*", "/home/max/Projekte/damast-term"));
        assert!(!glob("/home/max/Projekte/*", "/home/max"));
        assert!(glob("web-?", "web-1"));
    }

    #[test]
    fn matching() {
        let text = r#"
            [[hook]]
            name = "a"
            on = "before"
            group = "Produktion"
            command = '(^|\s)rm\s+-rf'
            [[hook]]
            name = "b"
            on = "finished"
            exit = "error"
            min_seconds = 5
        "#;
        let file: HookFile = toml::from_str(text).unwrap();
        let mut hooks = Hooks::empty();
        for def in file.hooks {
            let command = def.command.as_ref().map(|c| Regex::new(c).unwrap());
            hooks.hooks.push(Hook { def, command, pattern: None, except: None });
        }
        let ctx = Context {
            line: "root@srv:~# rm -rf /tmp/x".into(),
            group: Some("produktion".into()),
            ..Default::default()
        };
        assert_eq!(hooks.matching(Trigger::Before, &ctx), vec![0]);
        let other = Context { line: "ls".into(), group: Some("Produktion".into()), ..Default::default() };
        assert!(hooks.matching(Trigger::Before, &other).is_empty());
        let done = Context { exit: Some(1), duration: Some(Duration::from_secs(9)), ..Default::default() };
        assert_eq!(hooks.matching(Trigger::Finished, &done), vec![1]);
        let quick = Context { exit: Some(1), duration: Some(Duration::from_secs(1)), ..Default::default() };
        assert!(hooks.matching(Trigger::Finished, &quick).is_empty());
        assert_eq!(done.fill("{exit}/{duration}"), "1/9 s");
        // Exception
        let mut hooks = Hooks::empty();
        let file: HookFile =
            toml::from_str("[[hook]]\nname = \"f\"\non = \"finished\"\nmin_seconds = 1\nexcept = '^(ssh|htop)\\b'\n")
                .unwrap();
        for def in file.hooks {
            let except = def.except.as_ref().map(|c| Regex::new(c).unwrap());
            hooks.hooks.push(Hook { def, command: None, pattern: None, except });
        }
        let ssh =
            Context { command: "ssh proxmox".into(), duration: Some(Duration::from_secs(90)), ..Default::default() };
        assert!(hooks.matching(Trigger::Finished, &ssh).is_empty());
        let update = Context {
            command: "rpm-ostree upgrade".into(),
            duration: Some(Duration::from_secs(90)),
            ..Default::default()
        };
        assert_eq!(hooks.matching(Trigger::Finished, &update), vec![0]);
    }

    #[test]
    fn enable_alias() {
        let file: HookFile =
            toml::from_str("[[hook]]\nname = \"x\"\nenable = false\non = \"cd\"\ndir = \"/tmp\"\n").unwrap();
        assert!(!file.hooks[0].enabled);
    }
}
