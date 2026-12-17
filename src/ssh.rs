//! SSH-Manager: Hosts aus ~/.ssh/config, eigene Hosts, Schlüssel, Erkennung.
//!
//! - Gelesen wird ~/.ssh/config inklusive Include-Dateien.
//! - In Damast angelegte Hosts landen in ~/.ssh/config.d/damast.conf. Diese Datei
//!   wird einmalig per Include oben in ~/.ssh/config eingebunden (vorher Sicherung).
//! - Farbe, Gruppe, Favorit und "zuletzt verbunden" speichert Damast getrennt in
//!   ~/.local/state/damast/ssh.toml, die SSH-Config bleibt davon unberührt.
//! - Passwörter oder Schlüsselinhalte speichert Damast nie, nur den Pfad zum Schlüssel.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const DAMAST_FILE: &str = "config.d/damast.conf";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Host {
    /// Name, unter dem der Host in der SSH-Config steht (Host ...)
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity: Option<String>,
    /// Steht in damast.conf und darf von Damast geändert werden
    pub editable: bool,
}

impl Host {
    /// Kurzform für die Liste: benutzer@adresse:port
    pub fn address(&self) -> String {
        let mut text = String::new();
        if let Some(user) = &self.user {
            text.push_str(user);
            text.push('@');
        }
        text.push_str(self.hostname.as_deref().unwrap_or(&self.alias));
        if let Some(port) = self.port
            && port != 22
        {
            text.push_str(&format!(":{port}"));
        }
        text
    }
}

pub fn ssh_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".ssh")
}

// --- Lesen ----------------------------------------------------------------------

/// Alle Hosts aus ~/.ssh/config und eingebundenen Dateien (ohne Platzhalter-Hosts).
pub fn load_hosts() -> Vec<Host> {
    let mut hosts = Vec::new();
    let dir = ssh_dir();
    let damast_file = dir.join(DAMAST_FILE);
    let mut visited = Vec::new();
    parse_file(&dir.join("config"), &dir, &damast_file, &mut hosts, &mut visited, 0);
    // Damast-Datei auch lesen, falls das Include (noch) fehlt
    if !visited.contains(&damast_file) {
        parse_file(&damast_file, &dir, &damast_file, &mut hosts, &mut visited, 0);
    }
    // Doppelte Namen: der erste gewinnt (wie bei ssh)
    let mut seen = std::collections::HashSet::new();
    hosts.retain(|h| seen.insert(h.alias.clone()));
    hosts
}

fn split_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (key, value) = match line.find(|c: char| c.is_whitespace() || c == '=') {
        Some(pos) => (&line[..pos], line[pos..].trim_start_matches(|c: char| c.is_whitespace() || c == '=')),
        None => (line, ""),
    };
    Some((key.to_lowercase(), value.trim().trim_matches('"').to_string()))
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(path),
    }
}

/// Einfache Platzhalter (* und ?) im Dateinamen für Include.
fn wildcard_match(pattern: &str, name: &str) -> bool {
    fn matches(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => matches(&p[1..], n) || (!n.is_empty() && matches(p, &n[1..])),
            (Some('?'), Some(_)) => matches(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a == b => matches(&p[1..], &n[1..]),
            _ => false,
        }
    }
    matches(&pattern.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
}

fn include_paths(pattern: &str, ssh_dir: &Path) -> Vec<PathBuf> {
    let path = expand_home(pattern);
    let path = if path.is_absolute() { path } else { ssh_dir.join(path) };
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    if !file_name.contains('*') && !file_name.contains('?') {
        return vec![path];
    }
    let Some(parent) = path.parent() else { return Vec::new() };
    let mut found: Vec<PathBuf> = std::fs::read_dir(parent)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| wildcard_match(&file_name, n)))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn parse_file(
    path: &Path,
    ssh_dir: &Path,
    damast_file: &Path,
    hosts: &mut Vec<Host>,
    visited: &mut Vec<PathBuf>,
    depth: usize,
) {
    if depth > 5 || visited.iter().any(|v| v == path) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return };
    visited.push(path.to_path_buf());
    let editable = path == damast_file;
    // Hosts des aktuellen Blocks (Host a b c -> drei Einträge)
    let mut current: Vec<usize> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = split_line(line) else { continue };
        match key.as_str() {
            "host" => {
                current.clear();
                for alias in value.split_whitespace() {
                    if alias.contains(['*', '?', '!']) {
                        continue;
                    }
                    hosts.push(Host { alias: alias.to_string(), editable, ..Default::default() });
                    current.push(hosts.len() - 1);
                }
            }
            "match" => current.clear(),
            "include" => {
                for pattern in value.split_whitespace() {
                    for included in include_paths(pattern, ssh_dir) {
                        parse_file(&included, ssh_dir, damast_file, hosts, visited, depth + 1);
                    }
                }
            }
            _ => {
                for &index in &current {
                    let host = &mut hosts[index];
                    match key.as_str() {
                        "hostname" if host.hostname.is_none() => host.hostname = Some(value.clone()),
                        "user" if host.user.is_none() => host.user = Some(value.clone()),
                        "port" if host.port.is_none() => host.port = value.parse().ok(),
                        "identityfile" if host.identity.is_none() => host.identity = Some(value.clone()),
                        _ => {}
                    }
                }
            }
        }
    }
}

// --- Schreiben ------------------------------------------------------------------

/// Stellt sicher, dass ~/.ssh/config die Damast-Datei einbindet.
/// Vor der ersten Änderung wird eine Sicherung angelegt.
fn ensure_include() -> Result<(), String> {
    let dir = ssh_dir();
    let config = dir.join("config");
    let existing = std::fs::read_to_string(&config).unwrap_or_default();
    let included = existing.lines().filter_map(split_line).any(|(key, value)| {
        key == "include" && value.split_whitespace().any(|p| p.contains("damast.conf") || p.ends_with("config.d/*"))
    });
    if included {
        return Ok(());
    }
    if config.exists() {
        let backup = dir.join("config.damast-backup");
        if !backup.exists() {
            std::fs::copy(&config, &backup).map_err(|e| format!("Sicherung von ~/.ssh/config fehlgeschlagen: {e}"))?;
        }
    }
    // Include muss vor dem ersten Host-Block stehen, sonst gilt es nur für diesen Host
    let content =
        format!("# Von Damast eingefügt: Hosts, die in Damast angelegt werden\nInclude {DAMAST_FILE}\n\n{existing}");
    write_private(&config, &content)
}

fn write_private(path: &Path, content: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    std::fs::write(path, content).map_err(|e| format!("{} nicht speicherbar: {e}", path.display()))?;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Ok(())
}

/// Schreibt alle in Damast verwalteten Hosts nach ~/.ssh/config.d/damast.conf.
pub fn save_damast_hosts(hosts: &[Host]) -> Result<(), String> {
    ensure_include()?;
    let mut text = String::from(
        "# Von Damast verwaltet. Änderungen hier sind möglich, Damast liest sie beim Öffnen des SSH-Fensters.\n",
    );
    for host in hosts.iter().filter(|h| h.editable) {
        text.push_str(&format!("\nHost {}\n", host.alias));
        if let Some(v) = host.hostname.as_deref().filter(|v| !v.is_empty()) {
            text.push_str(&format!("    HostName {v}\n"));
        }
        if let Some(v) = host.user.as_deref().filter(|v| !v.is_empty()) {
            text.push_str(&format!("    User {v}\n"));
        }
        if let Some(port) = host.port.filter(|p| *p != 22) {
            text.push_str(&format!("    Port {port}\n"));
        }
        if let Some(v) = host.identity.as_deref().filter(|v| !v.is_empty()) {
            text.push_str(&format!("    IdentityFile {v}\n    IdentitiesOnly yes\n"));
        }
    }
    write_private(&ssh_dir().join(DAMAST_FILE), &text)
}

// --- Schlüssel ------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// Pfad wie in der Config (~/.ssh/name)
    pub path: String,
    pub name: String,
    /// PuTTY-Format (.ppk): von OpenSSH nicht direkt nutzbar
    pub putty: bool,
}

/// Private Schlüssel in ~/.ssh (OpenSSH- und PuTTY-Format).
pub fn find_keys() -> Vec<Key> {
    let dir = ssh_dir();
    let mut keys = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else { return keys };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if !path.is_file() || name.ends_with(".pub") {
            continue;
        }
        let head: String = std::fs::read(&path)
            .map(|b| String::from_utf8_lossy(&b[..b.len().min(80)]).into_owned())
            .unwrap_or_default();
        let putty = head.starts_with("PuTTY-User-Key-File");
        let openssh = head.starts_with("-----BEGIN") && head.contains("PRIVATE KEY");
        if putty || openssh {
            keys.push(Key { path: format!("~/.ssh/{name}"), name, putty });
        }
    }
    keys.sort_by(|a, b| a.putty.cmp(&b.putty).then(a.name.cmp(&b.name)));
    keys
}

// --- Zusatzangaben (Farbe, Gruppe, Favorit) -------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HostMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub hosts: BTreeMap<String, HostMeta>,
}

fn meta_path(state_dir: &Path) -> PathBuf {
    state_dir.join("ssh.toml")
}

pub fn load_meta(state_dir: &Path) -> Meta {
    std::fs::read_to_string(meta_path(state_dir)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_meta(state_dir: &Path, meta: &Meta) {
    if let Ok(text) = toml::to_string(meta) {
        let _ = std::fs::write(meta_path(state_dir), text);
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "vor 5 min", "gestern", "vor 3 Tagen"
pub fn ago(timestamp: u64) -> String {
    let secs = now().saturating_sub(timestamp);
    match secs {
        0..=59 => "gerade eben".to_string(),
        60..=3599 => format!("vor {} min", secs / 60),
        3600..=86_399 => format!("vor {} h", secs / 3600),
        86_400..=172_799 => "gestern".to_string(),
        _ => format!("vor {} Tagen", secs / 86_400),
    }
}

/// Wählbare Farben (Name in der Datei, Anzeigename).
pub const COLORS: &[(&str, &str)] = &[
    ("red", "Rot"),
    ("orange", "Orange"),
    ("yellow", "Gelb"),
    ("green", "Grün"),
    ("cyan", "Cyan"),
    ("blue", "Blau"),
    ("purple", "Lila"),
];

// --- Laufendes ssh erkennen -------------------------------------------------------

/// Ziel des ssh, das gerade im Vordergrund einer Shell läuft (auch selbst getippt).
pub fn foreground_target(shell_pid: u32) -> Option<String> {
    let stat = std::fs::read_to_string(format!("/proc/{shell_pid}/stat")).ok()?;
    // Feld 8 (tpgid) steht nach dem Programmnamen in Klammern
    let after = &stat[stat.rfind(')')? + 2..];
    let tpgid: i32 = after.split_whitespace().nth(5)?.parse().ok()?;
    if tpgid <= 0 {
        return None;
    }
    if tpgid as u32 != shell_pid {
        return ssh_destination(&cmdline(tpgid as u32)?);
    }
    // Ohne Job-Steuerung (z. B. die Hülle von Damast) läuft ssh als direktes Kind
    let children = std::fs::read_to_string(format!("/proc/{shell_pid}/task/{shell_pid}/children")).ok()?;
    children.split_whitespace().filter_map(|c| c.parse::<u32>().ok()).find_map(|pid| ssh_destination(&cmdline(pid)?))
}

fn cmdline(pid: u32) -> Option<Vec<String>> {
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect())
}

/// Befehl, mit dem Damast eine Verbindung öffnet: ssh in einer kleinen Hülle, damit
/// eine Fehlermeldung stehen bleibt, statt dass der Tab sofort zugeht.
pub fn connect_command(alias: &str) -> (String, Vec<String>) {
    let script = r#"ssh -- "$1"; code=$?
if [ $code -ne 0 ] && [ $code -ne 130 ]; then
  printf '\n\033[31m[Verbindung zu %s beendet mit Fehler %s. Enter schließt den Tab.]\033[0m\n' "$1" "$code"
  read -r _
fi"#;
    ("/bin/sh".to_string(), vec!["-c".to_string(), script.to_string(), "damast-ssh".to_string(), alias.to_string()])
}

/// Ziel aus einer ssh-Befehlszeile ("ssh -p 2222 max@pve01" -> "pve01").
pub fn ssh_destination(args: &[String]) -> Option<String> {
    let program = Path::new(args.first()?).file_name()?.to_str()?;
    if program != "ssh" {
        return None;
    }
    // Optionen mit Wert
    const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
    let mut iter = args[1..].iter();
    while let Some(arg) = iter.next() {
        if let Some(flags) = arg.strip_prefix('-') {
            if flags.is_empty() {
                continue;
            }
            // Wert direkt angehängt (-p2222) oder im nächsten Argument (-p 2222)
            let last = flags.chars().last().unwrap_or(' ');
            if WITH_VALUE.contains(last) && flags.len() == 1 {
                iter.next();
            }
            continue;
        }
        let dest = arg.strip_prefix("ssh://").unwrap_or(arg);
        let dest = dest.rsplit('@').next().unwrap_or(dest);
        let dest = dest.split(':').next().unwrap_or(dest);
        return Some(dest.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn destinations() {
        assert_eq!(ssh_destination(&args("ssh pve01")).as_deref(), Some("pve01"));
        assert_eq!(ssh_destination(&args("/usr/bin/ssh -p 2222 max@pve01 uptime")).as_deref(), Some("pve01"));
        assert_eq!(
            ssh_destination(&args("ssh -i ~/.ssh/id_rsa -o StrictHostKeyChecking=no root@10.0.0.5")).as_deref(),
            Some("10.0.0.5")
        );
        assert_eq!(ssh_destination(&args("ssh -tt pi")).as_deref(), Some("pi"));
        assert_eq!(ssh_destination(&args("bash")), None);
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*", "damast.conf"));
        assert!(wildcard_match("*.conf", "damast.conf"));
        assert!(!wildcard_match("*.conf", "damast.txt"));
    }

    #[test]
    fn parse_config() {
        let dir = std::env::temp_dir().join(format!("damast-ssh-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("config.d")).unwrap();
        std::fs::write(
            dir.join("config"),
            "Include config.d/*\nHost pve01 proxmox\n  HostName 192.168.1.10\n  User root\n  Port 2222\nHost *\n  ServerAliveInterval 30\n",
        )
        .unwrap();
        std::fs::write(dir.join("config.d/extra"), "Host pi\n    HostName pi.local\n").unwrap();
        let mut hosts = Vec::new();
        let mut visited = Vec::new();
        parse_file(&dir.join("config"), &dir, &dir.join("config.d/damast.conf"), &mut hosts, &mut visited, 0);
        let names: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, ["pi", "pve01", "proxmox"]);
        assert_eq!(hosts[1].address(), "root@192.168.1.10:2222");
        assert_eq!(hosts[2].hostname.as_deref(), Some("192.168.1.10"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
