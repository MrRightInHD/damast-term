//! Command history for suggestions (autofill).
//!
//! Sources: the existing history of bash, zsh and fish plus Damast's own
//! history, which also remembers the folder. That way commands you already
//! used in exactly this folder are suggested first.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 50_000;

#[derive(Debug, Clone)]
struct Entry {
    command: String,
    dir: Option<String>,
}

#[derive(Debug, Default)]
pub struct History {
    /// Oldest first
    entries: Vec<Entry>,
    file: Option<PathBuf>,
}

impl History {
    pub fn load(state_dir: &Path) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let mut entries = Vec::new();
        let mut add = |command: &str, dir: Option<String>| {
            let command = command.trim();
            if !command.is_empty() && !command.contains('\n') && command.len() < 2000 {
                entries.push(Entry { command: command.to_string(), dir });
            }
        };

        // bash
        if let Ok(text) = std::fs::read_to_string(home.join(".bash_history")) {
            for line in text.lines().filter(|l| !l.starts_with('#')) {
                add(line, None);
            }
        }
        // zsh: ": 1700000000:0;command" or just "command"
        let zsh_file = std::env::var("HISTFILE").map(PathBuf::from).unwrap_or_else(|_| home.join(".zsh_history"));
        if let Ok(bytes) = std::fs::read(&zsh_file) {
            for line in String::from_utf8_lossy(&bytes).lines() {
                let command = match line.strip_prefix(": ") {
                    Some(rest) => rest.split_once(';').map(|(_, c)| c).unwrap_or(""),
                    None => line,
                };
                add(command, None);
            }
        }
        // fish: "- cmd: command"
        // fish keeps its history in ~/.local/share on macOS too
        let data = if cfg!(target_os = "macos") {
            dirs::home_dir().map(|h| h.join(".local/share")).unwrap_or_default()
        } else {
            dirs::data_dir().unwrap_or_default()
        };
        let fish_file = data.join("fish/fish_history");
        if let Ok(text) = std::fs::read_to_string(fish_file) {
            for line in text.lines() {
                if let Some(command) = line.strip_prefix("- cmd: ") {
                    add(&command.replace("\\\\", "\\"), None);
                }
            }
        }
        // Own history (newest entries, with folder): "folder<TAB>command"
        let file = state_dir.join("history");
        if let Ok(text) = std::fs::read_to_string(&file) {
            for line in text.lines() {
                match line.split_once('\t') {
                    Some((dir, command)) => add(command, (!dir.is_empty()).then(|| dir.to_string())),
                    None => add(line, None),
                }
            }
        }

        let mut history = Self { entries, file: Some(file) };
        history.compact();
        history
    }

    /// Remove duplicate commands (the newest stays) and limit the size.
    fn compact(&mut self) {
        let mut newest: HashMap<(String, Option<String>), usize> = HashMap::new();
        for (index, entry) in self.entries.iter().enumerate() {
            newest.insert((entry.command.clone(), entry.dir.clone()), index);
        }
        let mut index = 0;
        self.entries.retain(|entry| {
            let keep = newest.get(&(entry.command.clone(), entry.dir.clone())) == Some(&index);
            index += 1;
            keep
        });
        if self.entries.len() > MAX_ENTRIES {
            self.entries.drain(..self.entries.len() - MAX_ENTRIES);
        }
    }

    pub fn add(&mut self, command: &str, dir: Option<&Path>) {
        let command = command.trim();
        if command.is_empty() || command.contains('\n') || command.starts_with(' ') {
            return;
        }
        let dir = dir.map(|d| d.display().to_string());
        self.entries.retain(|e| !(e.command == command && e.dir == dir));
        self.entries.push(Entry { command: command.to_string(), dir: dir.clone() });
        if let Some(file) = &self.file
            && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file)
        {
            let _ = writeln!(f, "{}\t{}", dir.unwrap_or_default(), command);
        }
        if self.entries.len() > MAX_ENTRIES + 5_000 {
            self.compact();
        }
    }

    /// Suggestion for a started input: only the missing rest.
    /// Commands from the same folder take precedence.
    pub fn suggest(&self, typed: &str, dir: Option<&Path>) -> Option<String> {
        if typed.trim().is_empty() {
            return None;
        }
        let dir = dir.map(|d| d.display().to_string());
        let matches = |e: &&Entry| e.command.len() > typed.len() && e.command.starts_with(typed);
        let found = self
            .entries
            .iter()
            .rev()
            .filter(matches)
            .find(|e| dir.is_some() && e.dir == dir)
            .or_else(|| self.entries.iter().rev().find(matches))?;
        Some(found.command[typed.len()..].to_string())
    }
}

/// Only the next word of a suggestion (for Alt+Right).
pub fn next_word(suggestion: &str) -> &str {
    let mut seen_word = false;
    for (index, c) in suggestion.char_indices() {
        if c.is_whitespace() || c == '/' {
            if seen_word {
                // A slash still belongs to the word, a space does not
                return if c == '/' { &suggestion[..index + 1] } else { &suggestion[..index] };
            }
        } else {
            seen_word = true;
        }
    }
    suggestion
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestion_prefers_directory() {
        let mut h = History::default();
        h.entries.push(Entry { command: "git status".into(), dir: Some("/a".into()) });
        h.entries.push(Entry { command: "git stash".into(), dir: Some("/b".into()) });
        assert_eq!(h.suggest("git st", Some(Path::new("/a"))).as_deref(), Some("atus"));
        assert_eq!(h.suggest("git st", Some(Path::new("/c"))).as_deref(), Some("ash"));
        assert_eq!(h.suggest("", None), None);
    }

    #[test]
    fn words() {
        assert_eq!(next_word(" status --short"), " status");
        assert_eq!(next_word("Projekte/damast"), "Projekte/");
        assert_eq!(next_word("tus"), "tus");
    }
}
