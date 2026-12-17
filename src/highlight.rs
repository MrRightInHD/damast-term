//! Einfärben der Eingabezeile beim Tippen.
//!
//! Ein einfacher Lexer zerlegt die Eingabe in Befehl, Optionen, Texte,
//! Operatoren, Variablen und Pfade. Ob ein Befehl existiert, wird gegen
//! Shell-Befehle, Aliase/Funktionen der Shell und die Programme im PATH geprüft.

use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Plain,
    Command,
    UnknownCommand,
    Option,
    String,
    Operator,
    Variable,
    Comment,
    /// Pfad, den es gibt (wird unterstrichen)
    Path,
}

/// Eingebaute Befehle und Schlüsselwörter von bash/zsh.
const BUILTINS: &[&str] = &[
    "alias",
    "bg",
    "bind",
    "break",
    "builtin",
    "case",
    "cd",
    "command",
    "compgen",
    "complete",
    "continue",
    "declare",
    "dirs",
    "disown",
    "do",
    "done",
    "echo",
    "elif",
    "else",
    "enable",
    "esac",
    "eval",
    "exec",
    "exit",
    "export",
    "false",
    "fc",
    "fg",
    "fi",
    "for",
    "function",
    "getopts",
    "hash",
    "help",
    "history",
    "if",
    "in",
    "jobs",
    "kill",
    "let",
    "local",
    "logout",
    "popd",
    "printf",
    "pushd",
    "pwd",
    "read",
    "readonly",
    "return",
    "select",
    "set",
    "shift",
    "shopt",
    "source",
    "suspend",
    "test",
    "then",
    "time",
    "times",
    "trap",
    "true",
    "type",
    "typeset",
    "ulimit",
    "umask",
    "unalias",
    "unset",
    "until",
    "wait",
    "while",
    ".",
    ":",
    "[",
    "[[",
    "{",
    "}",
    "!",
    "autoload",
    "bindkey",
    "print",
    "setopt",
    "unsetopt",
    "whence",
    "where",
    "which",
    "zle",
    "noglob",
    "functions",
    "emulate",
    "zmodload",
];

/// Danach folgt wieder ein Befehl (z. B. "sudo apt").
const PREFIXES: &[&str] = &[
    "sudo", "doas", "time", "nohup", "exec", "env", "nice", "watch", "xargs", "command", "builtin", "then", "do",
    "else", "if", "while", "until", "!",
];

/// Programme im PATH, zwischengespeichert pro PATH-Wert.
static EXECUTABLES: Mutex<Option<(String, HashSet<String>)>> = Mutex::new(None);

fn executables_contain(path_var: &str, name: &str) -> bool {
    let mut cache = EXECUTABLES.lock().unwrap();
    if cache.as_ref().map(|(p, _)| p.as_str()) != Some(path_var) {
        let mut names = HashSet::new();
        for dir in path_var.split(':').filter(|d| !d.is_empty()) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    if let Some(name) = entry.file_name().to_str() {
                        names.insert(name.to_string());
                    }
                }
            }
        }
        *cache = Some((path_var.to_string(), names));
    }
    cache.as_ref().is_some_and(|(_, names)| names.contains(name))
}

/// Leert den Zwischenspeicher (z. B. nachdem ein Programm installiert wurde).
pub fn refresh_executables() {
    *EXECUTABLES.lock().unwrap() = None;
}

pub struct Context<'a> {
    pub names: &'a HashSet<String>,
    pub path: &'a str,
    pub cwd: Option<PathBuf>,
}

impl Context<'_> {
    fn resolve(&self, word: &str) -> Option<PathBuf> {
        let expanded = if let Some(rest) = word.strip_prefix("~/") {
            dirs::home_dir()?.join(rest)
        } else if word == "~" {
            dirs::home_dir()?
        } else {
            PathBuf::from(word)
        };
        if expanded.is_absolute() { Some(expanded) } else { self.cwd.as_ref().map(|c| c.join(expanded)) }
    }

    fn command_exists(&self, word: &str) -> bool {
        if word.contains('/') {
            return self
                .resolve(word)
                .and_then(|p| std::fs::metadata(p).ok())
                .is_some_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        }
        BUILTINS.contains(&word) || self.names.contains(word) || executables_contain(self.path, word)
    }

    fn path_exists(&self, word: &str) -> bool {
        // Einzelne Zeichen (z. B. "x") nicht als Pfad werten, außer "~" und "."
        let looks_like_path = word.contains('/') || word.starts_with('~') || word.starts_with('.');
        if !looks_like_path && word.chars().count() < 2 {
            return false;
        }
        self.resolve(word).is_some_and(|p| Path::new(&p).exists())
    }
}

/// Einstufung für jedes Zeichen der Eingabe.
pub fn classify(text: &[char], ctx: &Context) -> Vec<Class> {
    let mut classes = vec![Class::Plain; text.len()];
    let mut i = 0;
    let mut expect_command = true;
    let mut after_redirect = false;

    while i < text.len() {
        let c = text[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // Kommentar bis zum Ende
        if c == '#' && (i == 0 || text[i - 1].is_whitespace()) {
            classes[i..].fill(Class::Comment);
            break;
        }
        // Operatoren
        if matches!(c, '|' | '&' | ';' | '<' | '>' | '(' | ')') {
            let start = i;
            while i < text.len() && matches!(text[i], '|' | '&' | ';' | '<' | '>' | '(' | ')') {
                i += 1;
            }
            classes[start..i].fill(Class::Operator);
            let op: String = text[start..i].iter().collect();
            if op.contains('>') || op.contains('<') {
                after_redirect = true;
            } else {
                expect_command = true;
            }
            continue;
        }

        // Ein Wort (mit Anführungszeichen und Variablen darin)
        let start = i;
        let mut word = String::new();
        while i < text.len() && !text[i].is_whitespace() && !matches!(text[i], '|' | '&' | ';' | '<' | '>' | '(' | ')')
        {
            match text[i] {
                quote @ ('\'' | '"') => {
                    let q_start = i;
                    i += 1;
                    while i < text.len() && text[i] != quote {
                        if quote == '"' && text[i] == '\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    i = (i + 1).min(text.len());
                    classes[q_start..i].fill(Class::String);
                    word.extend(&text[q_start..i]);
                }
                '$' => {
                    let v_start = i;
                    i += 1;
                    if i < text.len() && text[i] == '{' {
                        while i < text.len() && text[i] != '}' {
                            i += 1;
                        }
                        i = (i + 1).min(text.len());
                    } else {
                        while i < text.len() && (text[i].is_alphanumeric() || text[i] == '_') {
                            i += 1;
                        }
                    }
                    classes[v_start..i].fill(Class::Variable);
                    word.extend(&text[v_start..i]);
                }
                '\\' => {
                    word.push(text[i]);
                    i += 1;
                    if i < text.len() {
                        word.push(text[i]);
                        i += 1;
                    }
                }
                other => {
                    word.push(other);
                    i += 1;
                }
            }
        }
        let plain = (start..i).filter(|&k| classes[k] == Class::Plain).collect::<Vec<_>>();
        let set = |classes: &mut Vec<Class>, class: Class| {
            for &k in &plain {
                classes[k] = class;
            }
        };

        if after_redirect {
            after_redirect = false;
            if ctx.path_exists(&word) {
                set(&mut classes, Class::Path);
            }
            continue;
        }
        if expect_command {
            // Zuweisung vor dem Befehl: VAR=wert befehl
            if let Some(eq) = word.find('=')
                && eq > 0
                && word[..eq].chars().all(|c| c.is_alphanumeric() || c == '_')
            {
                let end = (start + word[..eq].chars().count()).min(i);
                classes[start..end].fill(Class::Variable);
                continue;
            }
            let exists = ctx.command_exists(&word);
            set(&mut classes, if exists { Class::Command } else { Class::UnknownCommand });
            expect_command = PREFIXES.contains(&word.as_str());
            continue;
        }
        if word.starts_with('-') {
            set(&mut classes, Class::Option);
        } else if ctx.path_exists(&word) {
            set(&mut classes, Class::Path);
        }
    }
    classes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(input: &str) -> Vec<Class> {
        let names: HashSet<String> = ["ll".to_string()].into_iter().collect();
        let ctx = Context { names: &names, path: "/usr/bin:/bin", cwd: Some(PathBuf::from("/")) };
        classify(&input.chars().collect::<Vec<_>>(), &ctx)
    }

    #[test]
    fn basics() {
        let c = run("ls -la /etc | grepxyz \"text\" $HOME # kommentar");
        assert_eq!(c[0], Class::Command);
        assert_eq!(c[3], Class::Option);
        assert_eq!(c[7], Class::Path);
        assert_eq!(c[12], Class::Operator);
        assert_eq!(c[14], Class::UnknownCommand);
        assert_eq!(c[22], Class::String);
        assert_eq!(c[29], Class::Variable);
        assert_eq!(*c.last().unwrap(), Class::Comment);
    }

    #[test]
    fn aliases_and_prefixes() {
        let c = run("sudo ll");
        assert_eq!(c[0], Class::Command);
        assert_eq!(c[5], Class::Command);
        let c = run("FOO=1 cd");
        assert_eq!(c[0], Class::Variable);
        assert_eq!(c[6], Class::Command);
    }
}
