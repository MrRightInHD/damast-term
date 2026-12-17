//! Sitzung merken und beim Start wiederherstellen: Tabs, Aufteilung, Ordner, Namen,
//! Sync und SSH-Verbindungen. Der Bildschirminhalt wird bewusst nicht gespeichert
//! (dort stehen oft Passwörter, Tokens oder Kundendaten).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub active: usize,
    pub tabs: Vec<TabState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sync: bool,
    /// Nummer des fokussierten Bereichs (in der Reihenfolge von `layout`)
    #[serde(default)]
    pub focus: usize,
    pub layout: Node,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Node {
    Split {
        /// "vertical" = nebeneinander, "horizontal" = untereinander
        vertical: bool,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
    Pane(PaneState),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PaneState {
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// Ziel einer laufenden SSH-Verbindung
    #[serde(default)]
    pub ssh: Option<String>,
    /// Über das SSH-Fenster geöffnet (Bereich besteht nur aus der Verbindung).
    /// Sonst wurde ssh in einer Shell getippt.
    #[serde(default)]
    pub ssh_managed: bool,
}

#[cfg(test)]
impl Node {
    /// Bereiche in fester Reihenfolge (links/oben zuerst).
    pub fn panes(&self) -> Vec<&PaneState> {
        match self {
            Node::Pane(pane) => vec![pane],
            Node::Split { a, b, .. } => {
                let mut panes = a.panes();
                panes.extend(b.panes());
                panes
            }
        }
    }
}

pub fn path(state_dir: &Path, file: &str) -> PathBuf {
    state_dir.join(file)
}

pub fn load(state_dir: &Path, file: &str) -> Option<Session> {
    let text = std::fs::read_to_string(path(state_dir, file)).ok()?;
    let session: Session = serde_json::from_str(&text).ok()?;
    (!session.tabs.is_empty()).then_some(session)
}

/// Schreibt die Sitzung, wenn sie sich geändert hat. Gibt den geschriebenen Text zurück.
pub fn save(state_dir: &Path, file: &str, session: &Session, last: &str) -> Option<String> {
    let text = serde_json::to_string_pretty(session).ok()?;
    if text == last {
        return None;
    }
    let _ = std::fs::create_dir_all(state_dir);
    // Erst in eine Hilfsdatei, dann umbenennen: nie eine halbe Datei
    let tmp = state_dir.join(format!("{file}.tmp"));
    std::fs::write(&tmp, &text).ok()?;
    std::fs::rename(&tmp, path(state_dir, file)).ok()?;
    Some(text)
}

#[cfg(test)]
pub fn remove(state_dir: &Path, file: &str) {
    let _ = std::fs::remove_file(path(state_dir, file));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let session = Session {
            active: 1,
            tabs: vec![
                TabState {
                    name: Some("Server".into()),
                    sync: true,
                    focus: 1,
                    layout: Node::Split {
                        vertical: true,
                        ratio: 0.4,
                        a: Box::new(Node::Pane(PaneState { cwd: Some("/tmp".into()), ..Default::default() })),
                        b: Box::new(Node::Pane(PaneState {
                            ssh: Some("nas".into()),
                            ssh_managed: true,
                            ..Default::default()
                        })),
                    },
                },
                TabState { name: None, sync: false, focus: 0, layout: Node::Pane(PaneState::default()) },
            ],
        };
        let dir = std::env::temp_dir().join(format!("damast-session-test-{}", std::process::id()));
        let written = save(&dir, "s.json", &session, "").expect("geschrieben");
        assert!(save(&dir, "s.json", &session, &written).is_none(), "unverändert wird nicht neu geschrieben");
        assert_eq!(load(&dir, "s.json"), Some(session.clone()));
        assert_eq!(session.tabs[0].layout.panes().len(), 2);
        remove(&dir, "s.json");
        assert_eq!(load(&dir, "s.json"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
