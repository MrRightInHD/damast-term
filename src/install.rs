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
            "{}",
            tr!(
                "Note: you are inside a Distrobox. Damast gets installed for the box and starts\n\
                 its shells there. For the host system run this outside the box.",
                "Hinweis: Du bist in einer Distrobox. Damast wird für die Box installiert und\n\
                 startet dort auch die Shells. Für das Hauptsystem: außerhalb der Box ausführen."
            )
        );
    }
    let result = if cfg!(target_os = "macos") { mac::install() } else { run_install() };
    match result {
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

/// `damast make-app DIR`: builds Damast.app from this program into DIR (for the macOS release)
pub fn make_app(dir: &str) -> i32 {
    let result =
        std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| mac::write_app(Path::new(dir), &exe));
    match result {
        Ok(app) => {
            println!("{}", app.display());
            0
        }
        Err(err) => {
            eprintln!("damast make-app: {err}");
            1
        }
    }
}

pub fn uninstall() -> i32 {
    if cfg!(target_os = "macos") {
        return mac::uninstall();
    }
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

/// macOS: Damast.app in ~/Applications (with icon), plus `damast` in ~/.local/bin for the
/// command line. Compiled everywhere so that the Linux build checks it too.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac {
    use super::{ICONS, bin_path, home, write};
    use std::path::PathBuf;

    fn app_dir() -> PathBuf {
        home().join("Applications/Damast.app")
    }

    fn app_binary() -> PathBuf {
        app_dir().join("Contents/MacOS/damast")
    }

    /// .icns made from the PNG icons (the format allows PNG data inside)
    fn icns() -> Vec<u8> {
        // Type codes: ic07 128, ic08 256, ic09 512, ic12 32@2x, ic13 128@2x, ic14 256@2x
        let entries: [(&[u8; 4], u32); 6] =
            [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512)];
        let mut body = Vec::new();
        for (code, size) in entries {
            if let Some((_, png)) = ICONS.iter().find(|(s, _)| *s == size) {
                body.extend_from_slice(code);
                body.extend_from_slice(&((png.len() + 8) as u32).to_be_bytes());
                body.extend_from_slice(png);
            }
        }
        let mut file = b"icns".to_vec();
        file.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn info_plist() -> String {
        let version = env!("CARGO_PKG_VERSION");
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Damast</string>
  <key>CFBundleDisplayName</key><string>Damast</string>
  <key>CFBundleIdentifier</key><string>io.github.mrrightinhd.damast</string>
  <key>CFBundleExecutable</key><string>damast</string>
  <key>CFBundleIconFile</key><string>damast.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#
        )
    }

    /// Writes Damast.app (program, Info.plist, icon) into `parent`. Used by `damast install`
    /// and by the release build (`damast make-app DIR`).
    pub fn write_app(parent: &std::path::Path, exe: &std::path::Path) -> Result<PathBuf, String> {
        let app = parent.join("Damast.app");
        let target = app.join("Contents/MacOS/damast");
        let same = std::fs::canonicalize(exe).ok() == std::fs::canonicalize(&target).ok();
        if !same {
            std::fs::create_dir_all(target.parent().unwrap_or(&app)).map_err(|e| e.to_string())?;
            let tmp = target.with_extension("new");
            std::fs::copy(exe, &tmp).map_err(|e| trf!("Copy program: {e}", "Programm kopieren: {e}"))?;
            std::fs::rename(&tmp, &target).map_err(|e| trf!("Copy program: {e}", "Programm kopieren: {e}"))?;
        }
        write(&app.join("Contents/Info.plist"), info_plist().as_bytes())?;
        write(&app.join("Contents/Resources/damast.icns"), &icns())?;
        Ok(app)
    }

    pub fn install() -> Result<Vec<String>, String> {
        let mut done = Vec::new();
        // 1. Program into the app (unless it already runs from there)
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let app = write_app(&home().join("Applications"), &exe)?;
        let target = app_binary();
        done.push(trf!("✓ App:        {}", "✓ App:        {}", app.display()));

        // 2. `damast` for the command line (damast show, damast --help)
        let link = bin_path();
        if let Some(parent) = link.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&target, &link).map_err(|e| format!("{}: {e}", link.display()))?;
        done.push(trf!("✓ Command:    {}", "✓ Befehl:     {}", link.display()));

        // 3. Ad-hoc signature (macOS tool, no Apple account needed): apps on Apple Silicon
        // must be signed, and the copied program no longer matches the app it came from
        let _ = std::process::Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-", &app.display().to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        // 4. Let Finder and Spotlight notice the app and its icon
        let _ = std::process::Command::new(
            "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
        )
        .args(["-f", &app.display().to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
        let _ = std::process::Command::new("touch").arg(&app).status();

        done.push(
            tr!(
                "Damast is now in ~/Applications: start it from there, from Spotlight or Launchpad.",
                "Damast liegt jetzt in ~/Applications (Programme im Benutzerordner): Start von dort, über Spotlight oder Launchpad."
            )
            .into(),
        );
        Ok(done)
    }

    pub fn uninstall() -> i32 {
        let link = bin_path();
        if std::fs::symlink_metadata(&link).is_ok() {
            match std::fs::remove_file(&link) {
                Ok(()) => println!("{}", trf!("✓ removed: {}", "✓ entfernt: {}", link.display())),
                Err(err) => eprintln!("✗ {}: {err}", link.display()),
            }
        }
        let app = app_dir();
        if app.exists() {
            match std::fs::remove_dir_all(&app) {
                Ok(()) => println!("{}", trf!("✓ removed: {}", "✓ entfernt: {}", app.display())),
                Err(err) => eprintln!("✗ {}: {err}", app.display()),
            }
        }
        println!(
            "{}",
            tr!(
                "Your settings in ~/.config/damast are kept.",
                "Deine Einstellungen in ~/.config/damast bleiben erhalten."
            )
        );
        0
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn icns_header() {
            let data = super::icns();
            assert_eq!(&data[..4], b"icns");
            assert_eq!(u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize, data.len());
            assert_eq!(&data[8..12], b"ic07");
        }
    }
}
