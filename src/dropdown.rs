//! Drop-down mode: a separate Damast instance that is shown and hidden with
//! `damast --toggle`. KDE assigns the key (Wayland does not allow programs global
//! keys), position and "always on top" come from a KWin window rule.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use futures::SinkExt;
use futures::channel::mpsc;

use crate::Message;

/// app_id of the drop-down window (the KWin rule looks for it)
pub const APP_ID: &str = "damast-dropdown";
const RULE_GROUP: &str = "damast-dropdown";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Normal,
    Dropdown,
}

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("damast-dropdown.sock")
}

/// Sends a command to a running drop-down instance. `false` if none is running.
pub fn send(command: &str) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut stream) => stream.write_all(format!("{command}\n").as_bytes()).is_ok(),
        Err(_) => false,
    }
}

/// Starts the drop-down instance in the background (detached from the caller).
pub fn spawn_instance(hidden: bool) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command.arg("--dropdown");
    if hidden {
        command.arg("--hidden");
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ())
}

/// Receives commands from `damast --toggle`.
pub fn listen() -> impl futures::Stream<Item = Message> {
    iced::stream::channel(16, async |mut output| {
        let (sender, mut receiver) = mpsc::unbounded::<String>();
        let path = socket_path();
        // Remove an old file from a crashed run (nobody answers on it any more)
        if UnixStream::connect(&path).is_err() {
            let _ = std::fs::remove_file(&path);
        }
        match UnixListener::bind(&path) {
            Ok(listener) => {
                std::thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let mut line = String::new();
                        if BufReader::new(stream).read_line(&mut line).is_ok()
                            && sender.unbounded_send(line.trim().to_string()).is_err()
                        {
                            break;
                        }
                    }
                });
            }
            Err(err) => eprintln!("damast: control socket {} not available: {err}", path.display()),
        }
        use futures::StreamExt;
        while let Some(command) = receiver.next().await {
            if output.send(Message::Remote(command)).await.is_err() {
                break;
            }
        }
    })
}

// --- Screen ---------------------------------------------------------------------

/// Primary screen in logical pixels: position and size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: f32,
    pub height: f32,
}

/// Asks KDE for the primary screen (Wayland does not tell a program).
pub fn primary_screen() -> Option<Screen> {
    let mut command = host_command(&["kscreen-doctor", "-o"]);
    command.stdout(Stdio::piped());
    let output = command.output().ok()?;
    parse_screens(&String::from_utf8_lossy(&output.stdout))
}

/// Reads the output of `kscreen-doctor -o`: the screen with "priority 1",
/// otherwise the first enabled one.
fn parse_screens(text: &str) -> Option<Screen> {
    // Remove color codes (in case kscreen-doctor prints some anyway)
    let mut clean = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            clean.push(c);
        }
    }
    let mut screens: Vec<(bool, bool, Screen)> = Vec::new();
    for block in clean.split("Output:").skip(1) {
        let mut primary = false;
        let mut enabled = false;
        let mut geometry = None;
        for line in block.lines().map(str::trim) {
            if line == "enabled" {
                enabled = true;
            } else if line == "priority 1" {
                primary = true;
            } else if let Some(rest) = line.strip_prefix("Geometry:") {
                // "0,1440 5120x1440"
                let mut parts = rest.split_whitespace();
                let (x, y) = parts.next()?.split_once(',')?;
                let (w, h) = parts.next()?.split_once('x')?;
                geometry = Some((x.parse().ok()?, y.parse().ok()?, w.parse::<f32>().ok()?, h.parse::<f32>().ok()?));
            }
        }
        if let Some((x, y, w, h)) = geometry {
            // Geometry is in logical pixels (scaling already applied)
            screens.push((primary, enabled, Screen { x, y, width: w, height: h }));
        }
    }
    screens
        .iter()
        .find(|(primary, enabled, _)| *primary && *enabled)
        .or_else(|| screens.iter().find(|(_, enabled, _)| *enabled))
        .map(|(_, _, screen)| *screen)
}

// --- KDE setup ------------------------------------------------------------------

/// Command KDE uses to start Damast. Inside a distrobox via distrobox-enter,
/// because the program was built there and needs its libraries.
fn launch_command(args: &str) -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "damast".into());
    match std::env::var("CONTAINER_ID") {
        Ok(container) if !container.is_empty() => {
            format!("distrobox-enter -n {container} -- {} {args}", quote(&exe))
        }
        _ => format!("{} {args}", quote(&exe)),
    }
}

fn quote(text: &str) -> String {
    if text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)) {
        text.to_string()
    } else {
        format!("\"{}\"", text.replace('"', "\\\""))
    }
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn desktop_file() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("applications/damast-dropdown.desktop")
}

fn autostart_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("autostart/damast-dropdown.desktop")
}

fn kwin_rules_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("kwinrulesrc")
}

/// Creates a backup, but only once (the first one is the state before Damast).
fn backup(path: &Path) {
    let backup = path.with_file_name(format!(
        "{}.damast-backup",
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    ));
    if path.exists() && !backup.exists() {
        let _ = std::fs::copy(path, backup);
    }
}

/// Launcher for the shortcut, KWin rule and reloading KWin.
/// `position`: top left corner, `size`: size of the drop-down (logical pixels).
pub fn setup_kde(position: (i32, i32), size: (u32, u32)) -> Result<String, String> {
    // 1. Launcher that can get a key in the KDE settings
    let desktop = desktop_file();
    let _ = std::fs::create_dir_all(desktop.parent().unwrap_or(Path::new(".")));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Damast Drop-down\nComment=Show or hide the drop-down terminal\n\
         Comment[de]=Drop-down-Terminal ein- und ausblenden\n\
         Exec={}\nIcon=damast\nTerminal=false\nCategories=System;TerminalEmulator;\n",
        launch_command("--toggle")
    );
    std::fs::write(&desktop, entry)
        .map_err(|e| trf!("Could not write the launcher: {e}", "Starter nicht geschrieben: {e}"))?;

    // 2. KWin rule: top, no border, always on top, not in the taskbar and Alt+Tab
    let rules = kwin_rules_file();
    backup(&rules);
    let text = std::fs::read_to_string(&rules).unwrap_or_default();
    let rule = [
        ("Description", "Damast Drop-down".to_string()),
        ("wmclass", APP_ID.to_string()),
        ("wmclassmatch", "1".into()),
        ("wmclasscomplete", "false".into()),
        ("types", "1".into()),
        ("position", format!("{},{}", position.0, position.1)),
        ("positionrule", "2".into()),
        ("size", format!("{},{}", size.0, size.1)),
        ("sizerule", "3".into()),
        ("noborder", "true".into()),
        ("noborderrule", "2".into()),
        ("above", "true".into()),
        ("aboverule", "2".into()),
        ("skiptaskbar", "true".into()),
        ("skiptaskbarrule", "2".into()),
        ("skippager", "true".into()),
        ("skippagerrule", "2".into()),
        ("skipswitcher", "true".into()),
        ("skipswitcherrule", "2".into()),
    ];
    std::fs::write(&rules, add_rule(&text, RULE_GROUP, &rule))
        .map_err(|e| trf!("Could not write the KWin rule: {e}", "KWin-Regel nicht geschrieben: {e}"))?;
    let reloaded = reload_kwin();

    // 3. Open the shortcut settings (the user assigns the key there)
    let opened = host_command(&["systemsettings", "kcm_keys"]).spawn().is_ok();

    let mut message = String::from(tr!(
        "KWin rule and launcher “Damast Drop-down” created.",
        "KWin-Regel und Starter „Damast Drop-down“ angelegt."
    ));
    if !reloaded {
        message.push_str(tr!(
            " KWin could not be reloaded: the rule applies after your next login.",
            " KWin konnte nicht neu geladen werden: Regel wirkt nach dem nächsten Anmelden."
        ));
    }
    if opened {
        message.push_str(tr!(
            " In Shortcuts: “Add New” → “Application” → “Damast Drop-down”, key e.g. F12.",
            " In den Kurzbefehlen: „Neu hinzufügen“ → „Anwendung“ → „Damast Drop-down“, Taste z. B. F12."
        ));
    } else {
        message.push_str(tr!(
            " Assign a key: System Settings → Keyboard → Shortcuts → “Add New” → “Application” → “Damast Drop-down”.",
            " Taste vergeben: Systemeinstellungen → Tastatur → Kurzbefehle → „Neu hinzufügen“ → „Anwendung“ → „Damast Drop-down“."
        ));
    }
    Ok(message)
}

/// Inserts a rule into kwinrulesrc (replaces an earlier Damast rule).
fn add_rule(text: &str, group: &str, entries: &[(&str, String)]) -> String {
    let sections = parse_ini(text);
    let mut out = String::new();
    let mut rule_names: Vec<String> = Vec::new();
    for (name, lines) in &sections {
        if name == "General" {
            for line in lines {
                if let Some(value) = line.strip_prefix("rules=") {
                    rule_names = value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                }
            }
        }
    }
    if !rule_names.iter().any(|r| r == group) {
        rule_names.push(group.to_string());
    }
    // Leave the header part without a group unchanged
    if let Some((_, lines)) = sections.iter().find(|(n, _)| n.is_empty()) {
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(&format!("[General]\ncount={}\nrules={}\n", rule_names.len(), rule_names.join(",")));
    for (name, lines) in &sections {
        if name.is_empty() || name == "General" || name == group {
            continue;
        }
        out.push_str(&format!("\n[{name}]\n"));
        for line in lines.iter().filter(|l| !l.trim().is_empty()) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(&format!("\n[{group}]\n"));
    for (key, value) in entries {
        out.push_str(&format!("{key}={value}\n"));
    }
    out
}

fn parse_ini(text: &str) -> Vec<(String, Vec<String>)> {
    let mut sections: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            sections.push((trimmed[1..trimmed.len() - 1].to_string(), Vec::new()));
        } else if let Some(last) = sections.last_mut() {
            last.1.push(line.to_string());
        }
    }
    sections
}

/// Run a command on the host itself (from inside a distrobox via distrobox-host-exec).
fn host_command(args: &[&str]) -> Command {
    let in_box = std::env::var("CONTAINER_ID").is_ok_and(|c| !c.is_empty());
    let mut command = if in_box {
        let mut c = Command::new("distrobox-host-exec");
        c.args(args);
        c
    } else {
        let mut c = Command::new(args[0]);
        c.args(&args[1..]);
        c
    };
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn reload_kwin() -> bool {
    let attempts: [&[&str]; 3] = [
        &["qdbus6", "org.kde.KWin", "/KWin", "reconfigure"],
        &["qdbus", "org.kde.KWin", "/KWin", "reconfigure"],
        &["dbus-send", "--session", "--type=method_call", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"],
    ];
    attempts.iter().any(|args| host_command(args).status().is_ok_and(|s| s.success()))
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

/// Toggles autostart at login. Returns the new state.
pub fn toggle_autostart() -> Result<bool, String> {
    let path = autostart_file();
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| trf!("Could not remove autostart: {e}", "Autostart nicht entfernt: {e}"))?;
        return Ok(false);
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Damast Drop-down\nComment=Keep the drop-down terminal ready in the background\n\
         Comment[de]=Drop-down-Terminal im Hintergrund bereithalten\n\
         Exec={}\nIcon=damast\nTerminal=false\nX-KDE-autostart-phase=2\n",
        launch_command("--dropdown --hidden")
    );
    std::fs::write(&path, entry)
        .map_err(|e| trf!("Could not create autostart: {e}", "Autostart nicht angelegt: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_primary_screen() {
        let text = "Output: 1 HDMI-A-1 b8c6\n        enabled\n        connected\n        priority 2\n        \
                    Geometry: 1299,0 2560x1440\n        Scale: 1\n\
                    Output: 2 DP-3 ccc0\n        enabled\n        connected\n        priority 1\n        \
                    Geometry: 0,1440 5120x1440\n        Scale: 1\n";
        assert_eq!(parse_screens(text), Some(Screen { x: 0, y: 1440, width: 5120.0, height: 1440.0 }));
        assert_eq!(parse_screens(""), None);
    }

    #[test]
    fn adds_rule_and_keeps_others() {
        let existing = "[General]\ncount=1\nrules=abc\n\n[abc]\nDescription=Andere\nwmclass=foo\n";
        let entries = [("Description", "Damast Drop-down".to_string()), ("above", "true".to_string())];
        let once = add_rule(existing, "damast-dropdown", &entries);
        assert!(once.contains("rules=abc,damast-dropdown"));
        assert!(once.contains("count=2"));
        assert!(once.contains("[abc]\nDescription=Andere"));
        // Setting up twice does not create a duplicate rule
        let twice = add_rule(&once, "damast-dropdown", &entries);
        assert_eq!(twice.matches("[damast-dropdown]").count(), 1);
        assert!(twice.contains("count=2"));
        // Empty file
        let fresh = add_rule("", "damast-dropdown", &entries);
        assert!(fresh.starts_with("[General]\ncount=1\nrules=damast-dropdown"));
    }
}
