//! `damast install` / `damast uninstall`: set up program, icon and menu entry for the
//! current user (into ~/.local, without root).

use std::path::{Path, PathBuf};

const ICON_SVG: &[u8] = include_bytes!("../assets/icon/damast.svg");
const ICONS: [(u32, &[u8]); 8] = [
    (16, include_bytes!("../assets/icon/damast-16.png")),
    (24, include_bytes!("../assets/icon/damast-24.png")),
    (32, include_bytes!("../assets/icon/damast-32.png")),
    (48, include_bytes!("../assets/icon/damast-48.png")),
    (64, include_bytes!("../assets/icon/damast-64.png")),
    (128, include_bytes!("../assets/icon/damast-128.png")),
    (256, include_bytes!("../assets/icon/damast-256.png")),
    (512, include_bytes!("../assets/icon/damast-512.png")),
];
/// For the window (X11) and the taskbar
pub const WINDOW_ICON: &[u8] = include_bytes!("../assets/icon/damast-256.png");

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn bin_path() -> PathBuf {
    home().join(".local/bin/damast")
}

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share"))
}

fn desktop_path() -> PathBuf {
    data_dir().join("applications/damast.desktop")
}

fn icon_paths() -> Vec<(PathBuf, &'static [u8])> {
    let hicolor = data_dir().join("icons/hicolor");
    let mut paths: Vec<(PathBuf, &[u8])> =
        ICONS.iter().map(|(size, data)| (hicolor.join(format!("{size}x{size}/apps/damast.png")), *data)).collect();
    paths.push((hicolor.join("scalable/apps/damast.svg"), ICON_SVG));
    paths
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Let the menu and icon caches reload (whatever of them is available).
fn refresh_menus() {
    for args in [
        &["update-desktop-database", &data_dir().join("applications").display().to_string()][..],
        &["gtk-update-icon-cache", "-f", "-t", &data_dir().join("icons/hicolor").display().to_string()][..],
        &["kbuildsycoca6"][..],
    ] {
        let _ = std::process::Command::new(args[0])
            .args(&args[1..])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

pub fn install() -> i32 {
    if std::env::var("CONTAINER_ID").is_ok_and(|c| !c.is_empty()) {
        eprintln!(
            "Hinweis: Du bist in einer Distrobox. Damast wird für die Box installiert und\n\
             startet dort auch die Shells. Für Bazzite selbst: außerhalb der Box ausführen."
        );
    }
    match run_install() {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(err) => {
            eprintln!("damast install: {err}");
            1
        }
    }
}

fn run_install() -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    // 1. Program into ~/.local/bin (unless it already runs from there)
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = bin_path();
    let same = std::fs::canonicalize(&exe).ok() == std::fs::canonicalize(&target).ok();
    if !same {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // Via a temporary file so that a running Damast is not disturbed
        let tmp = target.with_extension("new");
        std::fs::copy(&exe, &tmp).map_err(|e| trf!("Copy program: {e}", "Programm kopieren: {e}"))?;
        std::fs::rename(&tmp, &target).map_err(|e| trf!("Copy program: {e}", "Programm kopieren: {e}"))?;
    }
    done.push(trf!("✓ Program:    {}", "✓ Programm:   {}", target.display()));

    // 2. Icons
    for (path, data) in icon_paths() {
        write(&path, data)?;
    }
    done.push(format!("✓ Icon:       {}", data_dir().join("icons/hicolor/*/apps/damast.*").display()));

    // 3. Menu entry
    let bin = target.display().to_string();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Damast\nGenericName=Terminal\n\
         Comment=Terminal – the best of many in one\nComment[de]=Terminal – das Beste aus vielen in einem\nExec={bin}\nIcon=damast\nTerminal=false\n\
         Categories=System;TerminalEmulator;\nKeywords=terminal;shell;ssh;konsole;damast;\n\
         StartupWMClass=damast\nActions=dropdown;\n\n\
         [Desktop Action dropdown]\nName=Show/hide drop-down\nName[de]=Drop-down ein-/ausblenden\nExec={bin} --toggle\n"
    );
    write(&desktop_path(), entry.as_bytes())?;
    done.push(trf!("✓ Menu entry: {}", "✓ Startmenü:  {}", desktop_path().display()));

    refresh_menus();
    let in_path = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .any(|p| Path::new(p) == target.parent().unwrap_or(Path::new("")));
    if !in_path {
        done.push(trf!(
            "Note: {} is not in your PATH, you will still find Damast in the application menu.",
            "Hinweis: {} ist nicht im PATH, im Startmenü findest du Damast trotzdem.",
            home().join(".local/bin").display()
        ));
    }
    done.push(
        tr!(
            "Damast is now in the application menu (possibly after a few seconds).",
            "Damast ist jetzt im Startmenü (evtl. nach ein paar Sekunden)."
        )
        .into(),
    );
    Ok(done)
}

pub fn uninstall() -> i32 {
    let mut paths = vec![bin_path(), desktop_path()];
    paths.extend(icon_paths().into_iter().map(|(p, _)| p));
    for path in paths {
        if path.exists() {
            match std::fs::remove_file(&path) {
                Ok(()) => println!("{}", trf!("✓ removed: {}", "✓ entfernt: {}", path.display())),
                Err(err) => eprintln!("✗ {}: {err}", path.display()),
            }
        }
    }
    refresh_menus();
    println!(
        "{}",
        tr!("Your settings in ~/.config/damast are kept.", "Deine Einstellungen in ~/.config/damast bleiben erhalten.")
    );
    0
}
