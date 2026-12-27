# Damast

[![CI](https://github.com/MrRightInHD/damast-term/actions/workflows/ci.yml/badge.svg)](https://github.com/MrRightInHD/damast-term/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/MrRightInHD/damast-term)](https://github.com/MrRightInHD/damast-term/releases/latest)
![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS-informational)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

A terminal that combines the best of many terminals in one.

Like Damascus steel, forged from many layers into a single blade: Damast brings together ideas
people love from other terminals – command blocks, suggestions and AI help like Warp, inline images
like kitty and iTerm2, splits and synchronized input like tmux, triggers like iTerm2 (hooks),
an SSH manager, and a Guake-style drop-down – in one fast, native application.

Written in Rust, built on [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal)
for terminal emulation and [`iced`](https://iced.rs) for the GPU-accelerated user interface.

> **Public beta (v0.15).** Linux (x86_64) and macOS (Intel and Apple Silicon). Used daily on Bazzite
> (KDE Plasma, Wayland), tested on macOS 26. A few things are Linux-only, see [Platform differences](#platform-differences).
> Found a bug? Command palette (Ctrl+Shift+P, on macOS ⇧⌘P) → "Report a bug", or [open an issue](https://github.com/MrRightInHD/damast-term/issues/new/choose).

![Damast: command blocks, splits, suggestions](docs/screenshots/main.png)

## Installing

### Linux

Download the latest release and install it for your user (`~/.local`, no root needed):

```bash
curl -LO https://github.com/MrRightInHD/damast-term/releases/latest/download/damast-linux-x86_64.tar.gz
tar -xzf damast-linux-x86_64.tar.gz
cd damast-linux-x86_64
./damast install
```

This copies the program to `~/.local/bin` and adds the icon and a start menu entry. Damast is now
in your start menu. Settings live in `~/.config/damast/config.toml` (Ctrl+Shift+P → "Open settings").

Works on current distributions with glibc 2.35 or newer: Fedora, Bazzite, Silverblue/Kinoite,
Ubuntu 22.04+, Debian 12+, Arch and others. On immutable systems (Bazzite, Silverblue) install
directly on the host, no Distrobox needed.

To check the download: get `damast-linux-x86_64.tar.gz.sha256` from the
[release page](https://github.com/MrRightInHD/damast-term/releases/latest) and run
`sha256sum -c damast-linux-x86_64.tar.gz.sha256`.

To make Damast the terminal KDE opens (desktop menu "Open terminal", Dolphin's "Open terminal
here"): System Settings → Default Applications → Terminal emulator → Damast. Already running
programs like Plasma and Dolphin pick it up after a restart or a new login.

### macOS

macOS 10.15 or newer, Intel and Apple Silicon. In the Terminal app:

```bash
curl -LO https://github.com/MrRightInHD/damast-term/releases/latest/download/damast-macos.zip
unzip -q damast-macos.zip
Damast.app/Contents/MacOS/damast install
```

This puts `Damast.app` into `~/Applications` (start it from there, Spotlight or Launchpad) and links
`damast` into `~/.local/bin` for the command line (`damast show`, `damast --help`). Settings live in
`~/.config/damast/config.toml` like on Linux (⇧⌘P → "Open settings").

The app is not signed by Apple (that needs a paid developer account). Downloaded with `curl` as
above, macOS doesn't complain. Downloaded with a browser, macOS blocks the first start: open
System Settings → Privacy & Security and click "Open Anyway", or run
`xattr -dr com.apple.quarantine ~/Applications/Damast.app` once.

### Update

Close Damast, then run the same commands again. Your settings stay.
The installed version is shown in the command palette → "About Damast".

### Uninstall

```bash
damast uninstall
```

Removes the program, icon and start menu entry (macOS: `Damast.app` and the `damast` link).
Your settings in `~/.config/damast` stay.

### Build from source

You need Rust, git and a C compiler. No other development packages are required.

Fedora:

```bash
sudo dnf install gcc git
```

Ubuntu / Debian:

```bash
sudo apt install build-essential git curl
```

Arch:

```bash
sudo pacman -S --needed base-devel git
```

Bazzite, Silverblue, Kinoite and other immutable systems: build inside a Distrobox and keep the
host clean. Create the box once, then run all following commands except `damast install` in it:

```bash
distrobox create -n rust-dev -i registry.fedoraproject.org/fedora-toolbox:latest
distrobox enter rust-dev
sudo dnf install gcc git
```

macOS: install the Xcode command line tools (`xcode-select --install`), nothing else.

Then install Rust (all systems, see [rustup.rs](https://rustup.rs)), build and install:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env
git clone https://github.com/MrRightInHD/damast-term.git
cd damast-term
cargo build --release
./target/release/damast install     # on immutable systems: run this on the host
```

### Optional

- Local AI help: see [AI assistance](#ai-assistance) for setting up Ollama.
- Drop-down terminal on KDE (Linux): see [Drop-down mode](#drop-down-mode).

## Features

- Tabs: rename by double click, reorder by dragging, close with middle click
- Splits side by side and stacked, nested, resizable by dragging the divider
- The active pane is always obvious: accent frame, other panes dimmed
- Sync input: type into all panes of a tab at once
- New tabs and panes open in the current directory
- 29 built-in themes with live preview picker and favorites, custom themes from files
- Configuration file with live reload, transparency and background blur
- Shell integration for bash, zsh and fish (loaded automatically, your rc files stay untouched)
- Command blocks: success/failure stripe, exit code and duration, jump between commands,
  copy a command's output with one shortcut
- Syntax highlighting while typing and history suggestions (directory-aware)
- Five prompt styles including a Powerline prompt, with git branch and exit status
- Desktop notification when a long-running command finishes in the background
- SSH manager (Ctrl+Shift+H): hosts from `~/.ssh/config`, search, groups, favorites, colors,
  connect in a new tab or side by side. Hosts added in Damast go to `~/.ssh/config.d/damast.conf`
  (included from `~/.ssh/config`, a backup is made first), so plain `ssh name` works everywhere.
- SSH sessions are marked: SSH badge and colored line on the tab, colored pane frame and a small
  `SSH · host` sign, also when you type `ssh` yourself
- No passwords or key contents are ever stored, only the path to a key (`IdentityFile`)
- Command palette (Ctrl+Shift+P): every action with its shortcut, themes, prompt styles,
  tabs and SSH hosts in one fuzzy-searchable list
- Search (Ctrl+Shift+F) through the whole scrollback: all matches highlighted, counter,
  case sensitivity, regular expressions, or only within the output of the selected command
- Background tabs show what happened: new output, a finished (✓) or failed (✗) command,
  a bell or a notification from a program (OSC 9 / OSC 777). Desktop notifications
  (via `notify-send`) when Damast is not in front or the tab is hidden.
- Session restore: tabs, splits, directories, tab names, sync and SSH connections come back
  on the next start. Screen contents are deliberately not saved (they often contain secrets).
- Runs your default shell in a GPU-rendered window (Wayland and X11)
- Full colors: 16, 256 and true color, bold, italic, underline, strikethrough
- Ligatures, wide characters (CJK), emoji, gap-free block elements
- Scrollback (10,000 lines) with mouse wheel and Shift+PageUp/PageDown
- Mouse selection (double click = word, triple click = line), primary selection
- Copy/paste, bracketed paste, mouse reporting for TUI apps (vim, htop, btop ...)
- Zoom with Ctrl+Shift+Plus/Minus/0 or Ctrl+mouse wheel

- Drop-down mode (like Yakuake/Guake): a separate instance that slides in at the top of the
  screen with one key and keeps running in the background while hidden

- Images in the terminal: Kitty graphics protocol, Sixel and iTerm2 inline images
  (works with `chafa`, `timg`, `img2sixel`, `yazi`, `fastfetch` …, also over SSH),
  animated GIFs, images scroll with the text. `damast show picture.png` shows an image directly.

- Hooks ("when X happens, do Y") in `~/.config/damast/hooks.toml`: on SSH connect, finished command,
  matching output, directory change, or before running a command (confirmation for dangerous
  commands). Actions: run a command, type text, desktop notification, push (Pushover, Gotify, ntfy,
  webhook), highlight lines, color the tab.
- AI assistance (Ollama locally, Claude, OpenAI): explain a failed command, summarize output,
  turn a description into a command. The AI never runs anything, only what you select is sent,
  secrets are masked, API keys live in KWallet / Secret Service.

<table>
  <tr>
    <td><img src="docs/screenshots/palette.png" alt="Command palette"></td>
    <td><img src="docs/screenshots/ssh.png" alt="SSH manager"></td>
  </tr>
  <tr>
    <td align="center">Command palette (Ctrl+Shift+P)</td>
    <td align="center">SSH manager (Ctrl+Shift+H)</td>
  </tr>
</table>

## Keyboard shortcuts

On macOS Damast uses ⌘ like other Mac terminals. Ctrl stays free for the shell (Ctrl+C), and
Option types characters (@ { [ | on many keyboards) instead of sending Alt sequences.

| Action | Linux | macOS |
|---|---|---|
| New tab | Ctrl+Shift+T | ⌘T |
| Close pane (last pane closes the tab) | Ctrl+Shift+W | ⌘W |
| Previous / next tab | Ctrl+PageUp / Ctrl+PageDown | ⌃⇧Tab / ⌃Tab |
| Go to tab 1–9 | Alt+1 … Alt+9 | ⌘1 … ⌘9 |
| Split side by side | Ctrl+Shift+D | ⌘D |
| Split stacked | Ctrl+Shift+E | ⇧⌘D |
| Move between panes | Alt+Arrow keys | ⌥⌘+Arrow keys |
| Sync input to all panes of the tab | Ctrl+Shift+S | ⇧⌘S |
| Command palette (themes via "Choose theme") | Ctrl+Shift+P | ⇧⌘P |
| Search (Enter = up, Shift+Enter = down, Esc closes) | Ctrl+Shift+F | ⌘F |
| SSH manager | Ctrl+Shift+H | ⇧⌘H |
| … in the SSH manager: side by side / new host / edit | Ctrl+Enter / Ctrl+N / Ctrl+E | ⌘↩ / ⌘N / ⌘E |
| Copy / paste (copies a selected block's output if no text is selected) | Ctrl+Shift+C / Ctrl+Shift+V | ⌘C / ⌘V |
| Copy the selected block's command | Ctrl+Shift+Alt+C | ⌥⌘C |
| Select previous / next command | Ctrl+Shift+Up / Down | ⇧⌘↑ / ⇧⌘↓ |
| Bigger / smaller / default font size | Ctrl+Shift+Plus / Minus / 0 | ⌘+ / ⌘- / ⌘0 |
| Zoom with the mouse wheel | Ctrl+wheel | ⌘+wheel |
| AI: explain the selection, the selected or the last command | Ctrl+Shift+A | ⇧⌘A |
| AI: `# description` → suggest a command (not run) | Ctrl+Enter | ⌘↩ |
| Paste | Shift+Insert, middle click (selection) | – |

The same on both systems:

| Shortcut | Action |
|---|---|
| Click in the left margin | Select a command block |
| Right arrow / End | Accept the suggestion |
| Alt+Right / Ctrl+Right (macOS: ⌥→) | Accept the next word of the suggestion (without a suggestion: normal function) |
| Shift+PageUp / Shift+PageDown | Scroll one page |
| Shift+Home / Shift+End | Scroll to top / bottom |
| Shift + mouse | Select text even if an app uses the mouse |

## Platform differences

Damast is one program for both systems. Where something is missing on macOS, the menu entry is
simply not there:

| Feature | macOS |
|---|---|
| Drop-down terminal | Not yet. On Linux KDE provides the global key and the window placement; on macOS Damast would need its own global hotkey |
| "Open terminal here" | Not yet from Finder (works with `damast --workdir DIR`) |
| Default terminal of the desktop | A KDE setting, macOS has no such choice |
| AI keys | In the macOS Keychain instead of KWallet / Secret Service |
| Local AI with Ollama | Works; on Intel Macs only on the processor, so answers take longer |
| App signed by Apple | No (no paid developer account): first start needs one confirmation, see [Installing](#macos) |

## Configuration

On first start Damast creates `~/.config/damast/config.toml` with commented defaults.
Changes apply immediately when the file is saved.

| Key | Default | Description |
|---|---|---|
| `language` | `"auto"` | `auto` (system language), `en` or `de` – also in the palette, applies immediately |
| `theme` | `"damast"` | Color theme (choose with Ctrl+Shift+P) |
| `font_family` | `"JetBrains Mono"` | Any installed monospace font |
| `font_size` | `14` | Font size |
| `line_height` | `1.36` | Line height as a factor of the font size |
| `padding` | `8` | Space between window border and text |
| `scrollback` | `10000` | Lines kept in history |
| `cursor_style` | `"block"` | `block`, `beam` or `underline` |
| `cursor_blink` | `false` | Blinking cursor |
| `shell` | `""` | Shell to start, empty = your default shell |
| `opacity` | `1.0` | Background opacity (0.0–1.0, text stays opaque) |
| `blur` | `false` | Blur behind the window (needs restart; currently no effect on KDE Plasma Wayland, see Known limitations) |
| `shell_integration` | `true` | Load the shell integration (bash, zsh, fish) |
| `prompt` | `"none"` | `none`, `damast`, `minimal`, `arrow`, `classic`, `twoline` |
| `highlight` | `true` | Highlight the command line while typing |
| `autosuggest` | `true` | Suggestions from history |
| `notify_after` | `10` | Notify when a command ran longer than this (seconds, 0 = off) |
| `restore_session` | `true` | Restore tabs, splits, directories and SSH connections on start |
| `confirm_close` | `"running"` | Ask before closing the window: `"running"` (only if something still runs), `"always"`, `"never"` |
| `dropdown_height` | `0.45` | Drop-down height as a share of the screen (0.1–1.0) |
| `dropdown_width` | `1.0` | Drop-down width as a share of the screen (0.2–1.0) |
| `dropdown_hide_on_blur` | `false` | Hide the drop-down when another window is clicked |
| `image_memory_mb` | `256` | Memory for images per pane (MB), oldest images are dropped first |
| `ai_provider` … | | See [AI assistance](#ai-assistance) |

Custom themes go into `~/.config/damast/themes/<name>.toml` (see `example.toml.txt` there).

## Hooks

Hooks live in `~/.config/damast/hooks.toml` (palette: "Hooks bearbeiten"). The file is created with
commented, disabled examples and is only readable by you (`chmod 600`). Changes apply immediately.

| `on` | When | Conditions |
|---|---|---|
| `ssh` | SSH connection established | `host` (wildcards), `group` |
| `finished` | Command finished (shell integration) | `command` (regex), `exit` (`error`/`ok`/`any`), `min_seconds` |
| `output` | Output line matches | `pattern` (regex, case-insensitive) |
| `cd` | Changed into a directory | `dir` (wildcards, `~`) |
| `before` | Enter on a typed command | `command` (regex), `host`, `group` |

Every hook can have `except` (regex): if it matches the command, line, host or directory, the hook
does not fire, e.g. `except = '^(ssh|htop|nano|less)\b'` for long-running interactive programs.

Actions: `run` (shell command with `DAMAST_*` variables), `type` (text typed into the terminal, after
login for SSH), `notify`, `push` (`pushover`, `gotify`, `ntfy`, `webhook`), `highlight`, `tab_color`,
`confirm` (for `before`: Y runs, N/Enter/Esc cancels). Placeholders: `{command} {exit} {duration}
{host} {group} {dir} {line}`. Push tokens can come from a file (`token_file`) or a variable (`token_env`).

```toml
[[hook]]
name = "Careful on production servers"
on = "before"
group = "Production"
command = '(^|\s)(rm\s+-rf|reboot|shutdown)'
```

## Images

![fastfetch with an image logo in Damast](docs/screenshots/images.png)

Programs can show images in Damast using the Kitty graphics protocol, Sixel or the iTerm2
inline image format. Damast answers the usual detection queries, so most tools pick a protocol
on their own. Images are part of the text: they scroll with it and disappear with `clear`.

```
damast show picture.png                # PNG, JPEG, GIF (animated), WebP, BMP
damast show photo.jpg --width=60       # 60 columns wide (also 400px or 50%)
chafa -f kitty picture.png             # or -f sixels
```

`damast show` works in every Damast shell, even if Damast is not in your PATH.
Images use at most `image_memory_mb` (default 256 MB) per pane; the oldest ones are dropped first.
Not supported yet: Kitty animation frames and Unicode placeholders (used by some tools inside tmux).

## AI assistance

![The AI explains a failed command](docs/screenshots/ai.png)

| What | How |
|---|---|
| Explain a failed command | Click `✗ … · explain` next to it, or Ctrl+Shift+A (macOS: ⇧⌘A) |
| Explain / summarize text | Select it, then Ctrl+Shift+A / ⇧⌘A (without a selection: selected or last command) |
| Command from a description | Type `# show the biggest folders here`, then Ctrl+Enter (macOS: ⌘↩) |

Settings in `config.toml`:

```toml
ai_provider = "ollama"      # ollama (local, free), claude, openai or off
ai_model = ""               # empty = provider default
ai_url = ""                 # e.g. "http://192.168.1.20:11434" for Ollama on another machine
ai_blocked_groups = ["Production"]   # never send anything from SSH sessions in these groups
ai_preview = "first"        # show what is sent: first (once per provider), always, never
ai_max_lines = 200          # at most this many lines of output
```

Ollama on Linux with an AMD GPU (rootless Podman, starts with your session) –
`~/.config/containers/systemd/ollama.container`:

```ini
[Container]
Image=docker.io/ollama/ollama:rocm
ContainerName=ollama
AddDevice=/dev/kfd
AddDevice=/dev/dri
GroupAdd=keep-groups
SecurityLabelType=container_runtime_t
# only for RDNA2 cards below the RX 6800, e.g. RX 6700/6750 XT
Environment=HSA_OVERRIDE_GFX_VERSION=10.3.0
Volume=ollama:/root/.ollama
PublishPort=127.0.0.1:11434:11434

[Service]
Restart=always
TimeoutStartSec=900

[Install]
WantedBy=default.target
```

Then `systemctl --user daemon-reload && systemctl --user start ollama` and
`podman exec -it ollama ollama pull qwen2.5-coder:7b`.

Ollama on macOS: install the app from [ollama.com](https://ollama.com) (or `brew install ollama`), then
`ollama pull qwen2.5-coder:3b` and set `ai_model = "qwen2.5-coder:3b"`. Apple Silicon uses the GPU;
on Intel Macs Ollama runs on the processor, where the smaller model answers noticeably faster.

Privacy rules:

- Only what you pick is sent (selection, one command block, or your description) – never the whole
  scrollback, never automatically.
- Passwords, tokens, private keys, `user:pass@` in URLs and similar are replaced with `[SECRET]` first.
- The AI cannot execute anything. A suggested command only lands in your prompt; you press Enter.
- API keys are stored in the system keyring – KWallet / Secret Service on Linux, the Keychain on
  macOS (asked for on first use, or via the palette:
  "AI: set API key"). `OPENAI_API_KEY` or `ANTHROPIC_API_KEY` take precedence if set.
  Ollama needs no key. Note: a Claude or ChatGPT chat subscription does not include API access.

## Drop-down mode

Linux with KDE Plasma only (see [Platform differences](#platform-differences)).

`damast --toggle` shows or hides the drop-down terminal and starts it if needed.
It is a separate instance with its own tabs and its own saved session.

On Wayland an application may neither grab a global key nor place its own window,
so KDE does both:

1. Open the command palette (Ctrl+Shift+P) and run **"Set up drop-down in KDE"**.
   This creates a launcher "Damast Drop-down" (runs `damast --toggle`) and a KWin window rule
   (top of the screen, no border, always on top, not in the taskbar or Alt+Tab).
   `~/.config/kwinrulesrc` is backed up to `kwinrulesrc.damast-backup` first.
2. In System Settings → Keyboard → Shortcuts: "Add New" → "Application" → "Damast Drop-down",
   then assign a key, e.g. F12.
3. Optional: **"Start drop-down at login"** in the palette, so it is ready right after login.

Size and behavior: `dropdown_height`, `dropdown_width`, `dropdown_hide_on_blur` in the config.
If you change the size, run the setup again so the window rule matches.
The drop-down opens on the primary screen (as reported by `kscreen-doctor`).
Inside a Distrobox the launcher uses `distrobox-enter`, so KDE can start the binary built in the box.
The launcher points to the binary you ran the setup from: for daily use, run the setup from a
release build (`cargo build --release`, then `target/release/damast`).

## Development

Requires Rust (stable) and a C compiler (see [Build from source](#build-from-source)).

```bash
cargo run            # start a development build
cargo test           # run the tests
DAMAST_DEBUG=1 cargo run   # with diagnostic output on stderr
```

Every push is checked on Linux and macOS (`.github/workflows/ci.yml`). Releases: push a tag like
`v0.15.0` and GitHub Actions builds the Linux download and the macOS app and creates the release page
(`.github/workflows/release.yml`), only when both builds succeed. The version in `Cargo.toml` must
match the tag.

For screenshots, `scripts/screenshot-demo.sh` starts Damast in a clean demo environment
(`~/damast-demo`: demo SSH hosts, a demo project, no personal data).

## Known limitations

- **Background blur (`blur = true`) has no effect on current KDE Plasma (Wayland).**
  Recent KWin versions only offer the standardized `ext-background-effect-v1` protocol for
  blur. The windowing library used by iced (winit 0.30) only knows the older
  `org_kde_kwin_blur` protocol, and on X11 winit does not support blur at all. Transparency
  (`opacity`) works. Blur will be enabled once iced/winit support the new protocol, or Damast
  requests it directly via `ext_background_effect_manager_v1`.

### PuTTY keys (.ppk)

OpenSSH cannot use PuTTY keys directly. Convert them once (the key stays on your disk):

```
puttygen key.ppk -O private-openssh -o ~/.ssh/key
chmod 600 ~/.ssh/key
```

## Roadmap

- [x] **v0.14** – Public beta for Linux
- [x] **v0.15** – macOS (you are here)
- [ ] **Later** – Windows

Ideas for later (no promises):
- Choose the monitor for the drop-down terminal
- SVG images in `damast show`
- macOS: drop-down terminal with a global hotkey, "Open terminal here" from Finder

Missing something? [Open a feature request](https://github.com/MrRightInHD/damast-term/issues/new?template=feature_request.yml).
Release history: [CHANGELOG.md](CHANGELOG.md).

## License

Damast is licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Unless you explicitly state otherwise, any contribution you submit for inclusion
in Damast shall be dual licensed as above, without any additional terms or conditions.

## Credits

Damast is built on [iced](https://iced.rs) (MIT) and
[alacritty_terminal](https://crates.io/crates/alacritty_terminal) (Apache-2.0), plus the other
open source crates listed in `Cargo.lock`. The patched copies of `iced_wgpu` and `iced_winit` in
`patches/` keep their MIT license. In Damast: command palette → "About Damast".

Bundled font: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono),
licensed under the SIL Open Font License 1.1 (see `assets/fonts/OFL.txt`).
