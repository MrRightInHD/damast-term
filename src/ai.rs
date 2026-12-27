//! AI help: explain errors, summarize output, command from a description.
//!
//! Principles:
//! - The AI never runs anything. A suggested command at most lands in the
//!   input line; the user presses Enter.
//! - Only what the user selects is sent (selection, command block, input line).
//! - Secrets (passwords, tokens, keys) are hidden before sending.
//! - API keys live in the keyring (KWallet / Secret Service), never in a file.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    OpenAi,
    Claude,
    Ollama,
}

impl Provider {
    /// Provider from the config. `Ok(None)` = AI switched off.
    pub fn from_config(name: &str) -> Result<Option<Provider>, String> {
        match name {
            "" | "off" | "none" | "aus" => Ok(None),
            "github" | "github-models" | "copilot" => Err(
                tr!(
                    "GitHub Models was shut down on 2026-07-30. Set ai_provider in config.toml to \"ollama\", \"claude\" or \"openai\".",
                    "GitHub Models wurde am 30.07.2026 eingestellt. In der config.toml ai_provider auf \"ollama\", \"claude\" oder \"openai\" stellen."
                )
                .to_string(),
            ),
            "openai" => Ok(Some(Provider::OpenAi)),
            "claude" | "anthropic" => Ok(Some(Provider::Claude)),
            "ollama" => Ok(Some(Provider::Ollama)),
            other => Err(trf!(
                "unknown AI provider “{other}” (ollama, claude, openai or off)",
                "unbekannter KI-Anbieter „{other}“ (ollama, claude, openai oder off)"
            )),
        }
    }

    /// Name in config and keyring
    pub fn id(self) -> &'static str {
        match self {
            Provider::OpenAi => "openai",
            Provider::Claude => "claude",
            Provider::Ollama => "ollama",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::OpenAi => "OpenAI",
            Provider::Claude => "Claude",
            Provider::Ollama => "Ollama",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Provider::OpenAi => "gpt-6-luna",
            Provider::Claude => "claude-haiku-5-5",
            Provider::Ollama => "qwen2.5-coder:7b",
        }
    }

    fn default_url(self) -> &'static str {
        match self {
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Claude => "https://api.anthropic.com/v1",
            Provider::Ollama => "http://localhost:11434",
        }
    }

    pub fn needs_key(self) -> bool {
        self != Provider::Ollama
    }

    /// Environment variable used instead of the keyring if set
    pub fn env_var(self) -> Option<&'static str> {
        match self {
            Provider::OpenAi => Some("OPENAI_API_KEY"),
            Provider::Claude => Some("ANTHROPIC_API_KEY"),
            Provider::Ollama => None,
        }
    }

    /// Where to get the key
    pub fn key_hint(self) -> &'static str {
        match self {
            Provider::OpenAi => "platform.openai.com → API keys → Create new secret key",
            Provider::Claude => "platform.claude.com → API Keys → Create Key",
            Provider::Ollama => tr!("Ollama needs no key.", "Ollama braucht keinen Schlüssel."),
        }
    }
}

/// Everything fixed for a request.
#[derive(Debug, Clone)]
pub struct Settings {
    pub provider: Provider,
    pub model: String,
    pub url: String,
}

impl Settings {
    pub fn new(provider: Provider, model: &str, url: &str) -> Self {
        let model = if model.trim().is_empty() { provider.default_model() } else { model.trim() };
        let url = if url.trim().is_empty() { provider.default_url() } else { url.trim() };
        Self { provider, model: model.to_string(), url: url.trim_end_matches('/').to_string() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Failed command: why, and how to fix it
    Explain,
    /// Output or selected text: summarize or explain briefly
    Summarize,
    /// "# description" -> one command
    Command,
}

/// Finished request as it is sent (already without secrets).
#[derive(Debug, Clone)]
pub struct Prompt {
    pub kind: Kind,
    pub system: String,
    pub user: String,
    /// Number of hidden secrets
    pub masked: usize,
}

/// Environment, so that the answer fits.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub shell: String,
    pub os: String,
    /// ssh is running (then it is about another machine)
    pub remote: bool,
}

pub fn system_name() -> String {
    if cfg!(target_os = "macos") {
        let version = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        return format!("macOS {version}").trim().to_string();
    }
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "Linux".to_string())
}

fn system_prompt(kind: Kind, ctx: &Context) -> String {
    // Instructions in English (models follow them best), answer in the UI language
    let place = if ctx.remote {
        "The command ran via SSH on another machine (system unknown, usually Linux).".to_string()
    } else {
        format!("System: {}.", ctx.os)
    };
    let language = if crate::i18n::de() { "German" } else { "English" };
    let base = format!(
        "You are the AI helper in the terminal \"Damast\". Shell: {}. {place} \
         Answer in {language}, short and concrete, as plain text without headings; \
         put commands in `backticks`. You cannot run anything and never claim you did. \
         Parts like {} were hidden on purpose.",
        if ctx.shell.is_empty() { "unknown" } else { &ctx.shell },
        mask()
    );
    match kind {
        Kind::Explain => format!(
            "{base} Explain in a few sentences why the command failed \
             and give the most likely fix, ideally with the matching command."
        ),
        Kind::Summarize => format!(
            "{base} Summarize the text briefly (at most about 8 lines) and point out anything notable \
             such as errors or warnings. If it is a command, explain what it does."
        ),
        Kind::Command => format!(
            "{base} The user describes what they want to do. Reply with exactly one command line for \
             this shell and nothing else: no explanation, no backticks, no Markdown. \
             If it cannot sensibly be done, reply with \"# \" followed by a short reason in {language}."
        ),
    }
}

/// Request for a command block.
pub fn block_prompt(command: &str, exit: Option<i32>, output: &str, max_lines: usize, ctx: &Context) -> Prompt {
    let failed = exit.is_some_and(|e| e != 0);
    let kind = if failed { Kind::Explain } else { Kind::Summarize };
    let (output, cut) = last_lines(output, max_lines);
    let mut user = trf!("Command: {}\n", "Befehl: {}\n", command.trim());
    if let Some(exit) = exit {
        user.push_str(&format!("Exit-Code: {exit}\n"));
    }
    if cut > 0 {
        user.push_str(&trf!(
            "Output (only the last {max_lines} lines, {cut} before them left out):\n",
            "Ausgabe (nur die letzten {max_lines} Zeilen, {cut} davor weggelassen):\n"
        ));
    } else {
        user.push_str(tr!("Output:\n", "Ausgabe:\n"));
    }
    user.push_str(if output.trim().is_empty() { tr!("(no output)", "(keine Ausgabe)") } else { output.trim_end() });
    finish(kind, user, ctx)
}

/// Request for selected text.
pub fn selection_prompt(selection: &str, max_lines: usize, ctx: &Context) -> Prompt {
    let (text, cut) = last_lines(selection, max_lines);
    let mut user = String::from(tr!("Selected text from the terminal", "Markierter Text aus dem Terminal"));
    if cut > 0 {
        user.push_str(&trf!(" (only the last {max_lines} lines)", " (nur die letzten {max_lines} Zeilen)"));
    }
    user.push_str(":\n");
    user.push_str(text.trim_end());
    finish(Kind::Summarize, user, ctx)
}

/// Request "command from description".
pub fn command_prompt(description: &str, ctx: &Context) -> Prompt {
    finish(Kind::Command, description.trim().to_string(), ctx)
}

fn finish(kind: Kind, user: String, ctx: &Context) -> Prompt {
    let (user, masked) = mask_secrets(&user);
    Prompt { kind, system: system_prompt(kind, ctx), user, masked }
}

/// Only the last `max` lines; also returns the number of lines left out.
fn last_lines(text: &str, max: usize) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return (text.to_string(), 0);
    }
    let cut = lines.len() - max;
    (lines[cut..].join("\n"), cut)
}

// --- Hiding secrets -----------------------------------------------------------------------

/// Placeholder for hidden secrets
pub fn mask() -> &'static str {
    tr!("[SECRET]", "[GEHEIM]")
}

/// (pattern, number of the group that is replaced; 0 = whole match)
static SECRET_PATTERNS: LazyLock<Vec<(Regex, usize)>> = LazyLock::new(|| {
    let list: &[(&str, usize)] = &[
        // Private keys as a block
        (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----.*?-----END [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----", 0),
        (r"PuTTY-User-Key-File-\d(?s:.*?)Private-MAC: \S+", 0),
        // Known token formats
        (r"\bgithub_pat_[A-Za-z0-9_]{20,}", 0),
        (r"\bgh[pousr]_[A-Za-z0-9]{30,}", 0),
        (r"\bsk-ant-[A-Za-z0-9_\-]{20,}", 0),
        (r"\bsk-[A-Za-z0-9_\-]{20,}", 0),
        (r"\b(AKIA|ASIA)[A-Z0-9]{16}\b", 0),
        (r"\bxox[abposr]-[A-Za-z0-9\-]{10,}", 0),
        (r"\bglpat-[A-Za-z0-9_\-]{20,}", 0),
        (r"\bAIza[0-9A-Za-z_\-]{35}", 0),
        (r"\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}", 0),
        // Authorization headers
        (r"(?i)\b(authorization:\s*(?:bearer|basic|token)\s+)(\S+)", 2),
        (r"(?i)\b(bearer\s+)([A-Za-z0-9._~+/\-]{16,}=*)", 2),
        // Credentials in addresses: proto://user:pass@host
        (r"([a-zA-Z][a-zA-Z0-9+.\-]*://[^\s:/@]+:)([^\s@/]+)(@)", 2),
        // name=value / name: value, if the name sounds like a secret
        (
            r#"(?i)\b([A-Za-z0-9_.\-]*(?:passw(?:or)?d|passwort|kennwort|secret|token|api[_\-]?key|apikey|access[_\-]?key|private[_\-]?key|client[_\-]?secret|credentials?|auth)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*["']?)([^\s"',;]{3,})"#,
            2,
        ),
        // Command line switches with a password: --password xyz, -p'xyz' (mysql), sshpass -p xyz
        (r#"(?i)(--(?:password|passwd|pass|token|secret|api-key)[= ]["']?)([^\s"']+)"#, 2),
        (r#"(\bsshpass\s+-p\s*["']?)([^\s"']+)"#, 2),
        (r#"(\bmysql\b[^\n]*?\s-p["']?)([^\s"']+)"#, 2),
    ];
    list.iter().map(|(p, g)| (Regex::new(p).expect("Geheimnis-Muster"), *g)).collect()
});

/// Replaces secrets with the mask. Returns the text and the number of replacements.
pub fn mask_secrets(text: &str) -> (String, usize) {
    let mut out = text.to_string();
    let mut count = 0;
    for (regex, group) in SECRET_PATTERNS.iter() {
        let mut result = String::with_capacity(out.len());
        let mut last = 0;
        for caps in regex.captures_iter(&out) {
            let Some(m) = caps.get(*group) else { continue };
            if matches!(m.as_str(), "[SECRET]" | "[GEHEIM]") {
                continue;
            }
            result.push_str(&out[last..m.start()]);
            result.push_str(mask());
            last = m.end();
            count += 1;
        }
        result.push_str(&out[last..]);
        out = result;
    }
    (out, count)
}

// --- Keys ---------------------------------------------------------------------------------

const KEYRING_SERVICE: &str = "damast";

/// Key for the provider: environment variable, otherwise the keyring.
/// Blocks (D-Bus), so do not call it on the UI thread.
pub fn load_key(provider: Provider) -> Result<Option<String>, String> {
    if let Some(var) = provider.env_var()
        && let Ok(value) = std::env::var(var)
        && !value.trim().is_empty()
    {
        return Ok(Some(value.trim().to_string()));
    }
    let entry = keyring::Entry::new(KEYRING_SERVICE, provider.id()).map_err(keyring_error)?;
    match entry.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(keyring_error(err)),
    }
}

pub fn store_key(provider: Provider, key: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, provider.id()).map_err(keyring_error)?;
    entry.set_password(key.trim()).map_err(keyring_error)
}

pub fn delete_key(provider: Provider) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, provider.id()).map_err(keyring_error)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(keyring_error(err)),
    }
}

/// Name of the system keyring for messages
pub fn keyring_name() -> &'static str {
    if cfg!(target_os = "macos") {
        tr!("the macOS Keychain", "dem macOS-Schlüsselbund")
    } else {
        "KWallet (Secret Service)"
    }
}

fn keyring_error(err: keyring::Error) -> String {
    match err {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) if cfg!(target_os = "macos") => {
            trf!("Keychain not reachable: {err}", "Schlüsselbund nicht erreichbar: {err}")
        }
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => trf!(
            "Keyring not reachable (KWallet / Secret Service is not running or locked): {err}",
            "Schlüsselbund nicht erreichbar (KWallet bzw. Secret Service läuft nicht oder ist gesperrt): {err}"
        ),
        other => trf!("Keyring: {other}", "Schlüsselbund: {other}"),
    }
}

// --- Sending ------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Failure {
    /// No key stored for the provider
    NoKey,
    /// Key rejected (401/403)
    BadKey(String),
    Other(String),
}

/// Sends the request and returns the answer text. Blocks.
pub fn ask(settings: &Settings, prompt: &Prompt) -> Result<String, Failure> {
    let key = if settings.provider.needs_key() {
        match load_key(settings.provider) {
            Ok(Some(key)) => Some(key),
            Ok(None) => return Err(Failure::NoKey),
            Err(err) => return Err(Failure::Other(err)),
        }
    } else {
        None
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(90)))
        .http_status_as_error(false)
        .build()
        .into();

    let max_tokens = if prompt.kind == Kind::Command { 300 } else { 1000 };
    let (url, body) = match settings.provider {
        Provider::Claude => (
            format!("{}/messages", settings.url),
            json!({
                "model": settings.model,
                "max_tokens": max_tokens,
                "system": prompt.system,
                "messages": [{ "role": "user", "content": prompt.user }],
            }),
        ),
        _ => {
            let url = match settings.provider {
                // Ollama: OpenAI-compatible API under /v1
                Provider::Ollama if !settings.url.ends_with("/v1") => format!("{}/v1/chat/completions", settings.url),
                _ => format!("{}/chat/completions", settings.url),
            };
            let mut body = json!({
                "model": settings.model,
                "messages": [
                    { "role": "system", "content": prompt.system },
                    { "role": "user", "content": prompt.user },
                ],
            });
            // Newer OpenAI models only know max_completion_tokens
            let field = if settings.provider == Provider::OpenAi { "max_completion_tokens" } else { "max_tokens" };
            body[field] = json!(max_tokens);
            (url, body)
        }
    };

    let mut request = agent.post(&url).header("Content-Type", "application/json");
    match (settings.provider, &key) {
        (Provider::Claude, Some(key)) => {
            request = request.header("x-api-key", key).header("anthropic-version", "2023-06-01");
        }
        (_, Some(key)) => request = request.header("Authorization", &format!("Bearer {key}")),
        (_, None) => {}
    }
    let mut response = request.send(body.to_string()).map_err(|e| Failure::Other(connection_error(settings, e)))?;
    let status = response.status().as_u16();
    let content_type =
        response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    let text = response.body_mut().read_to_string().map_err(|e| {
        Failure::Other(trf!(
            "Cannot read the answer from {}: {e}",
            "Antwort von {} nicht lesbar: {e}",
            settings.provider.label()
        ))
    })?;
    if status == 401 || status == 403 {
        return Err(Failure::BadKey(trf!(
            "{} rejects the key ({status}): {}",
            "{} lehnt den Schlüssel ab ({status}): {}",
            settings.provider.label(),
            error_text(&text)
        )));
    }
    if !(200..300).contains(&status) {
        let mut message = trf!(
            "{} reports error {status}: {}",
            "{} meldet Fehler {status}: {}",
            settings.provider.label(),
            error_text(&text)
        );
        if (status == 400 || status == 404) && text.to_lowercase().contains("model") {
            let hint = if settings.provider == Provider::Ollama {
                tr!(
                    " (Ollama: load the model with “ollama pull <name>”)",
                    " (bei Ollama: Modell mit „ollama pull <name>“ laden)"
                )
            } else {
                ""
            };
            message.push_str(&trf!(
                "\nCheck the model “{}”: ai_model in config.toml{hint}",
                "\nModell „{}“ prüfen: ai_model in der config.toml{hint}",
                settings.model
            ));
        }
        return Err(Failure::Other(message));
    }
    // Some providers send only the text for certain Accept headers
    if content_type.starts_with("text/plain") && !text.trim_start().starts_with('{') {
        let answer = text.trim();
        if answer.is_empty() {
            return Err(Failure::Other(tr!("Received an empty answer", "Leere Antwort erhalten").to_string()));
        }
        return Ok(answer.to_string());
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        let snippet: String = text.trim().chars().take(200).collect();
        Failure::Other(trf!(
            "Cannot read the answer from {} ({e}).\nStatus {status}, type “{content_type}”, start: {snippet}",
            "Antwort von {} nicht lesbar ({e}).\nStatus {status}, Typ „{content_type}“, Anfang: {snippet}",
            settings.provider.label()
        ))
    })?;
    let answer = match settings.provider {
        Provider::Claude => value["content"]
            .as_array()
            .map(|parts| parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("")),
        _ => value["choices"][0]["message"]["content"].as_str().map(str::to_string),
    };
    let answer = answer.unwrap_or_default();
    if answer.trim().is_empty() {
        return Err(Failure::Other(tr!("Received an empty answer", "Leere Antwort erhalten").to_string()));
    }
    Ok(answer.trim().to_string())
}

fn connection_error(settings: &Settings, err: ureq::Error) -> String {
    match settings.provider {
        Provider::Ollama => trf!(
            "Ollama not reachable at {} (is it running?): {err}",
            "Ollama unter {} nicht erreichbar (läuft es?): {err}",
            settings.url
        ),
        _ => trf!("{} not reachable: {err}", "{} nicht erreichbar: {err}", settings.provider.label()),
    }
}

/// Pull the error message out of a JSON answer, otherwise the shortened text.
fn error_text(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        for path in [&value["error"]["message"], &value["message"], &value["error"], &value["detail"]] {
            if let Some(text) = path.as_str() {
                return text.to_string();
            }
        }
    }
    let body = body.trim();
    if body.is_empty() { tr!("(no details)", "(keine Details)").to_string() } else { body.chars().take(300).collect() }
}

/// Clean up the answer to "command from description" (backticks, prompt sign, multiple lines).
pub fn clean_command(answer: &str) -> String {
    let mut text = answer.trim();
    if let Some(rest) = text.strip_prefix("```") {
        // ```bash\n...\n```
        let rest = rest.split_once('\n').map(|(_, r)| r).unwrap_or(rest);
        text = rest.rsplit_once("```").map(|(r, _)| r).unwrap_or(rest).trim();
    }
    let text = text.trim_matches('`').trim();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let line = if lines.len() > 1 { lines.join(" && ") } else { lines.first().copied().unwrap_or("").to_string() };
    let line = line.strip_prefix("$ ").unwrap_or(&line).to_string();
    // Never put control characters into the input line
    line.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_common_secrets() {
        let text = "export GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789\n\
                    curl -H 'Authorization: Bearer abc.def.ghi1234567890' https://x\n\
                    mysql -u root -pGeheim123 db\n\
                    git clone https://max:supersecret@git.example.com/repo\n\
                    password = hunter22\n\
                    ls -la /etc";
        let (masked, count) = mask_secrets(text);
        assert!(!masked.contains("ghp_abc"), "{masked}");
        assert!(!masked.contains("abc.def.ghi"), "{masked}");
        assert!(!masked.contains("Geheim123"), "{masked}");
        assert!(!masked.contains("supersecret"), "{masked}");
        assert!(!masked.contains("hunter22"), "{masked}");
        assert!(masked.contains("ls -la /etc"));
        assert!(masked.contains("git.example.com"));
        assert!(count >= 5, "{count}: {masked}");
    }

    #[test]
    fn masks_private_key_block() {
        let text = "a\n-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\nBBBB\n-----END OPENSSH PRIVATE KEY-----\nb";
        let (masked, _) = mask_secrets(text);
        assert!(masked == "a\n[SECRET]\nb" || masked == "a\n[GEHEIM]\nb", "{masked}");
    }

    #[test]
    fn leaves_normal_output() {
        let text = "Permission denied (publickey).\nerror: failed to push some refs\ntoken count: 5";
        let (masked, _) = mask_secrets(text);
        assert!(masked.contains("Permission denied"));
        assert!(masked.contains("failed to push"));
    }

    #[test]
    fn cleans_command_answers() {
        assert_eq!(clean_command("```bash\nls -la\n```"), "ls -la");
        assert_eq!(clean_command("`df -h`"), "df -h");
        assert_eq!(clean_command("$ du -sh *"), "du -sh *");
    }
}

#[cfg(test)]
mod keyring_tests {
    use super::*;

    /// Needs a running Secret Service: `cargo test -- --ignored keyring`
    #[test]
    #[ignore]
    fn keyring_roundtrip() {
        store_key(Provider::Ollama, "test-123").unwrap();
        assert_eq!(load_key(Provider::Ollama).unwrap().as_deref(), Some("test-123"));
        delete_key(Provider::Ollama).unwrap();
        assert_eq!(load_key(Provider::Ollama).unwrap(), None);
    }
}
