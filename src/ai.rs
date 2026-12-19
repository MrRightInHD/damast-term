//! KI-Hilfe: Fehler erklären, Ausgabe zusammenfassen, Befehl aus einer Beschreibung.
//!
//! Grundsätze:
//! - Die KI führt nie etwas aus. Ein vorgeschlagener Befehl landet höchstens in der
//!   Eingabezeile, Enter drückt der Benutzer selbst.
//! - Gesendet wird nur, was der Benutzer auswählt (Markierung, Befehlsblock, Eingabezeile).
//! - Geheimnisse (Passwörter, Tokens, Schlüssel) werden vor dem Senden ausgeblendet.
//! - API-Schlüssel liegen im Schlüsselbund (KWallet / Secret Service), nie in einer Datei.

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

    /// Anbieter laut Config. `Ok(None)` = KI ausgeschaltet.
    pub fn from_config(name: &str) -> Result<Option<Provider>, String> {
        match name {
            "" | "off" | "none" | "aus" => Ok(None),
            "github" | "github-models" | "copilot" => Err(
                "GitHub Models wurde am 30.07.2026 eingestellt. In der config.toml ai_provider auf \"ollama\", \"claude\" oder \"openai\" stellen."
                    .to_string(),
            ),
            "openai" => Ok(Some(Provider::OpenAi)),
            "claude" | "anthropic" => Ok(Some(Provider::Claude)),
            "ollama" => Ok(Some(Provider::Ollama)),
            other => Err(format!("unbekannter KI-Anbieter „{other}“ (ollama, claude, openai oder off)")),
        }
    }

    /// Name in Config und Schlüsselbund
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

    /// Umgebungsvariable, die statt des Schlüsselbunds genutzt wird, falls gesetzt
    pub fn env_var(self) -> Option<&'static str> {
        match self {
            Provider::OpenAi => Some("OPENAI_API_KEY"),
            Provider::Claude => Some("ANTHROPIC_API_KEY"),
            Provider::Ollama => None,
        }
    }

    /// Wo man den Schlüssel bekommt
    pub fn key_hint(self) -> &'static str {
        match self {
            Provider::OpenAi => "platform.openai.com → API keys → Create new secret key",
            Provider::Claude => "platform.claude.com → API Keys → Create Key",
            Provider::Ollama => "Ollama braucht keinen Schlüssel.",
        }
    }
}

/// Alles, was für eine Anfrage feststeht.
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
    /// Fehlgeschlagener Befehl: warum, und wie beheben
    Explain,
    /// Ausgabe oder markierter Text: kurz zusammenfassen bzw. erklären
    Summarize,
    /// "# Beschreibung" -> ein Befehl
    Command,
}

/// Fertige Anfrage, so wie sie gesendet wird (schon ohne Geheimnisse).
#[derive(Debug, Clone)]
pub struct Prompt {
    pub kind: Kind,
    pub system: String,
    pub user: String,
    /// Anzahl ausgeblendeter Geheimnisse
    pub masked: usize,
}

/// Umgebung, damit die Antwort passt.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub shell: String,
    pub os: String,
    /// Läuft gerade ssh (dann geht es um einen anderen Rechner)
    pub remote: bool,
}

pub fn system_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "Linux".to_string())
}

fn system_prompt(kind: Kind, ctx: &Context) -> String {
    let place = if ctx.remote {
        "Der Befehl lief per SSH auf einem anderen Linux-Rechner (System unbekannt).".to_string()
    } else {
        format!("System: {}.", ctx.os)
    };
    let base = format!(
        "Du bist die KI-Hilfe im Terminal „Damast“. Shell: {}. {place} \
         Antworte auf Deutsch, kurz und konkret, als reiner Text ohne Überschriften; \
         Befehle in `Backticks`. Du kannst nichts ausführen und behauptest das auch nie. \
         Stellen wie [GEHEIM] wurden absichtlich ausgeblendet.",
        if ctx.shell.is_empty() { "unbekannt" } else { &ctx.shell }
    );
    match kind {
        Kind::Explain => format!(
            "{base} Erkläre in wenigen Sätzen, warum der Befehl fehlgeschlagen ist, \
             und nenne die wahrscheinlichste Lösung, gern mit dem passenden Befehl."
        ),
        Kind::Summarize => format!(
            "{base} Fasse den Text knapp zusammen (höchstens etwa 8 Zeilen) und nenne Auffälligkeiten \
             wie Fehler oder Warnungen. Ist es ein Befehl, erkläre was er tut."
        ),
        Kind::Command => format!(
            "{base} Der Benutzer beschreibt, was er tun möchte. Antworte mit genau einer Befehlszeile für \
             diese Shell und sonst nichts: keine Erklärung, keine Backticks, kein Markdown. \
             Ist es nicht sinnvoll machbar, antworte mit „# “ und einem kurzen Grund."
        ),
    }
}

/// Baut die Anfrage für einen Befehlsblock.
pub fn block_prompt(command: &str, exit: Option<i32>, output: &str, max_lines: usize, ctx: &Context) -> Prompt {
    let failed = exit.is_some_and(|e| e != 0);
    let kind = if failed { Kind::Explain } else { Kind::Summarize };
    let (output, cut) = last_lines(output, max_lines);
    let mut user = format!("Befehl: {}\n", command.trim());
    if let Some(exit) = exit {
        user.push_str(&format!("Exit-Code: {exit}\n"));
    }
    if cut > 0 {
        user.push_str(&format!("Ausgabe (nur die letzten {max_lines} Zeilen, {cut} davor weggelassen):\n"));
    } else {
        user.push_str("Ausgabe:\n");
    }
    user.push_str(if output.trim().is_empty() { "(keine Ausgabe)" } else { output.trim_end() });
    finish(kind, user, ctx)
}

/// Anfrage für markierten Text.
pub fn selection_prompt(selection: &str, max_lines: usize, ctx: &Context) -> Prompt {
    let (text, cut) = last_lines(selection, max_lines);
    let mut user = String::from("Markierter Text aus dem Terminal");
    if cut > 0 {
        user.push_str(&format!(" (nur die letzten {max_lines} Zeilen)"));
    }
    user.push_str(":\n");
    user.push_str(text.trim_end());
    finish(Kind::Summarize, user, ctx)
}

/// Anfrage "Befehl aus Beschreibung".
pub fn command_prompt(description: &str, ctx: &Context) -> Prompt {
    finish(Kind::Command, description.trim().to_string(), ctx)
}

fn finish(kind: Kind, user: String, ctx: &Context) -> Prompt {
    let (user, masked) = mask_secrets(&user);
    Prompt { kind, system: system_prompt(kind, ctx), user, masked }
}

/// Nur die letzten `max` Zeilen; zurück kommt auch die Zahl der weggelassenen.
fn last_lines(text: &str, max: usize) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return (text.to_string(), 0);
    }
    let cut = lines.len() - max;
    (lines[cut..].join("\n"), cut)
}

// --- Geheimnisse ausblenden ----------------------------------------------------------------

pub const MASK: &str = "[GEHEIM]";

/// (Muster, Nummer der Gruppe, die ersetzt wird; 0 = ganzer Treffer)
static SECRET_PATTERNS: LazyLock<Vec<(Regex, usize)>> = LazyLock::new(|| {
    let list: &[(&str, usize)] = &[
        // Private Schlüssel als Block
        (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----.*?-----END [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----", 0),
        (r"PuTTY-User-Key-File-\d(?s:.*?)Private-MAC: \S+", 0),
        // Bekannte Token-Formate
        (r"\bgithub_pat_[A-Za-z0-9_]{20,}", 0),
        (r"\bgh[pousr]_[A-Za-z0-9]{30,}", 0),
        (r"\bsk-ant-[A-Za-z0-9_\-]{20,}", 0),
        (r"\bsk-[A-Za-z0-9_\-]{20,}", 0),
        (r"\b(AKIA|ASIA)[A-Z0-9]{16}\b", 0),
        (r"\bxox[abposr]-[A-Za-z0-9\-]{10,}", 0),
        (r"\bglpat-[A-Za-z0-9_\-]{20,}", 0),
        (r"\bAIza[0-9A-Za-z_\-]{35}", 0),
        (r"\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}", 0),
        // Authorization-Header
        (r"(?i)\b(authorization:\s*(?:bearer|basic|token)\s+)(\S+)", 2),
        (r"(?i)\b(bearer\s+)([A-Za-z0-9._~+/\-]{16,}=*)", 2),
        // Zugangsdaten in Adressen: proto://user:pass@host
        (r"([a-zA-Z][a-zA-Z0-9+.\-]*://[^\s:/@]+:)([^\s@/]+)(@)", 2),
        // name=wert / name: wert, wenn der Name nach Geheimnis klingt
        (
            r#"(?i)\b([A-Za-z0-9_.\-]*(?:passw(?:or)?d|passwort|kennwort|secret|token|api[_\-]?key|apikey|access[_\-]?key|private[_\-]?key|client[_\-]?secret|credentials?|auth)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*["']?)([^\s"',;]{3,})"#,
            2,
        ),
        // Kommandozeilen-Schalter mit Passwort: --password xyz, -p'xyz' (mysql), sshpass -p xyz
        (r#"(?i)(--(?:password|passwd|pass|token|secret|api-key)[= ]["']?)([^\s"']+)"#, 2),
        (r#"(\bsshpass\s+-p\s*["']?)([^\s"']+)"#, 2),
        (r#"(\bmysql\b[^\n]*?\s-p["']?)([^\s"']+)"#, 2),
    ];
    list.iter().map(|(p, g)| (Regex::new(p).expect("Geheimnis-Muster"), *g)).collect()
});

/// Ersetzt Geheimnisse durch [GEHEIM]. Zurück: Text und Anzahl der Ersetzungen.
pub fn mask_secrets(text: &str) -> (String, usize) {
    let mut out = text.to_string();
    let mut count = 0;
    for (regex, group) in SECRET_PATTERNS.iter() {
        let mut result = String::with_capacity(out.len());
        let mut last = 0;
        for caps in regex.captures_iter(&out) {
            let Some(m) = caps.get(*group) else { continue };
            if m.as_str() == MASK || m.as_str().starts_with('[') && m.as_str().contains("GEHEIM") {
                continue;
            }
            result.push_str(&out[last..m.start()]);
            result.push_str(MASK);
            last = m.end();
            count += 1;
        }
        result.push_str(&out[last..]);
        out = result;
    }
    (out, count)
}

// --- Schlüssel ---------------------------------------------------------------------------

const KEYRING_SERVICE: &str = "damast";

/// Schlüssel für den Anbieter: Umgebungsvariable, sonst Schlüsselbund.
/// Blockiert (D-Bus), also nicht im UI-Thread aufrufen.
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

fn keyring_error(err: keyring::Error) -> String {
    match err {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => format!(
            "Schlüsselbund nicht erreichbar (KWallet bzw. Secret Service läuft nicht oder ist gesperrt): {err}"
        ),
        other => format!("Schlüsselbund: {other}"),
    }
}

// --- Senden ------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Failure {
    /// Für den Anbieter ist kein Schlüssel hinterlegt
    NoKey,
    /// Schlüssel abgelehnt (401/403)
    BadKey(String),
    Other(String),
}

/// Schickt die Anfrage ab und liefert den Antworttext. Blockiert.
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
                // Ollama: OpenAI-kompatible Schnittstelle unter /v1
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
            // Neuere OpenAI-Modelle kennen nur noch max_completion_tokens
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
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| Failure::Other(format!("Antwort von {} nicht lesbar: {e}", settings.provider.label())))?;
    if status == 401 || status == 403 {
        return Err(Failure::BadKey(format!("{} lehnt den Schlüssel ab ({status}): {}", settings.provider.label(), error_text(&text))));
    }
    if !(200..300).contains(&status) {
        let mut message = format!("{} meldet Fehler {status}: {}", settings.provider.label(), error_text(&text));
        if (status == 400 || status == 404) && text.to_lowercase().contains("model") {
            message.push_str(&format!(
                "\nModell „{}“ prüfen: ai_model in der config.toml{}",
                settings.model,
                if settings.provider == Provider::Ollama {
                    " (bei Ollama: Modell mit „ollama pull <name>“ laden)"
                } else {
                    ""
                }
            ));
        }
        return Err(Failure::Other(message));
    }
    // Manche Anbieter schicken bei passendem Accept-Header nur den Text
    if content_type.starts_with("text/plain") && !text.trim_start().starts_with('{') {
        let answer = text.trim();
        if answer.is_empty() {
            return Err(Failure::Other("Leere Antwort erhalten".to_string()));
        }
        return Ok(answer.to_string());
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        let snippet: String = text.trim().chars().take(200).collect();
        Failure::Other(format!(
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
        return Err(Failure::Other("Leere Antwort erhalten".to_string()));
    }
    Ok(answer.trim().to_string())
}

fn connection_error(settings: &Settings, err: ureq::Error) -> String {
    match settings.provider {
        Provider::Ollama => format!("Ollama unter {} nicht erreichbar (läuft „ollama serve“?): {err}", settings.url),
        _ => format!("{} nicht erreichbar: {err}", settings.provider.label()),
    }
}

/// Fehlermeldung aus einer JSON-Antwort ziehen, sonst den Text gekürzt.
fn error_text(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        for path in [&value["error"]["message"], &value["message"], &value["error"], &value["detail"]] {
            if let Some(text) = path.as_str() {
                return text.to_string();
            }
        }
    }
    let body = body.trim();
    if body.is_empty() { "(keine Details)".to_string() } else { body.chars().take(300).collect() }
}

/// Antwort auf "Befehl aus Beschreibung" säubern (Backticks, Prompt-Zeichen, Mehrzeiliges).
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
    // Steuerzeichen nie in die Eingabezeile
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
        assert_eq!(masked, format!("a\n{MASK}\nb"));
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

    /// Braucht einen laufenden Secret Service: `cargo test -- --ignored keyring`
    #[test]
    #[ignore]
    fn keyring_roundtrip() {
        store_key(Provider::Ollama, "test-123").unwrap();
        assert_eq!(load_key(Provider::Ollama).unwrap().as_deref(), Some("test-123"));
        delete_key(Provider::Ollama).unwrap();
        assert_eq!(load_key(Provider::Ollama).unwrap(), None);
    }
}
