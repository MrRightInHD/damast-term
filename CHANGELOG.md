# Changelog

Versioning: MAJOR.FEATURE.FIX (new feature = middle number, bug fix = last number).

## Known limitations

- Blur has no effect on current KDE Plasma (Wayland): KWin only offers
  ext-background-effect-v1, iced/winit only know the older org_kde_kwin_blur.
  Will be added once the libraries support it.

## 0.15.0

macOS support (tested on an Intel MacBook, macOS 26):

- Builds and runs on macOS. `damast install` creates `Damast.app` in `~/Applications` (with icon)
  and links `damast` into `~/.local/bin` for the command line
- Mac shortcuts with ⌘ instead of Ctrl+Shift (⌘T, ⌘W, ⌘D, ⇧⌘D, ⌘C, ⌘V, ⌘F, ⇧⌘P, ⌘1…9,
  ⌃Tab, ⌥⌘arrows, ⌘↩). Ctrl stays for the shell, Option types characters (@ { [ | on
  German keyboards) instead of sending Alt sequences
- Starts the shell as a login shell (zsh by default), so PATH from /etc/zprofile and Homebrew
  is there; sets LANG from the macOS region when started from Finder
- AI keys in the macOS Keychain, notifications via Notification Center, links and files open
  with `open`
- Settings in `~/.config/damast` like on Linux
- The drop-down terminal needs KDE and is not offered on macOS for now
- zsh (all systems): the first prompt already has Damast's marks and style (before, it only
  started with the second prompt). While a Damast prompt style is active, a theme's right
  prompt (oh-my-zsh etc.) is kept aside, so it doesn't mix in and the "✓ 0 ms" badge has room
- macOS download on the release page: `damast-macos.zip` with one `Damast.app` for Intel and
  Apple Silicon. Every push is now checked on Linux and macOS; a release is only published when
  both builds succeed
- Close warning shows the program name even for programs of root, e.g. `sudo` (before: "?")
- README: install for macOS, shortcuts for both systems, platform differences
- Linux: process information (folder, running programs, ssh detection) moved into one module,
  behavior unchanged

## 0.14.1

- "Open terminal here" (Dolphin, Shift+F4) and other launchers that start Damast in a folder:
  Damast opens one tab in that folder instead of restoring the last session. Such a window
  doesn't overwrite the saved session either. Also works with `damast --workdir DIR`
  (or `--working-directory`, `-d`) and when you start `damast` from a shell in a folder

## 0.14.0

First public beta for Linux.

- Prebuilt download for Linux x86_64 on the release page, built automatically by GitHub Actions
  (glibc 2.35 or newer). Install with `./damast install`, no Rust needed
- Every push is checked automatically: formatting, lints, tests and a build
- Command palette → "Report a bug" opens the bug report form on GitHub with version,
  distribution, desktop and shell filled in. Nothing is sent until you submit the form
- Issue forms for bugs and feature requests, private reporting for security problems (SECURITY.md)
- Prompts show "~" for the home folder again on systems where /home links to /var/home
  (Bazzite, Silverblue). Before, styles like "arrow" showed the user name instead
- README: download first, building from source below, new roadmap

## 0.13.1

Fixes from the second test round:

- Emoji were empty on Fedora/Bazzite: "Noto Color Emoji" comes there only in the COLRv1 format,
  which the renderer can't draw. Damast now checks the installed emoji fonts and falls back to
  one it can draw (Twemoji or the monochrome Noto Emoji)
- The active tab stands out like in Konsole: own background and a stronger line on top
- Dragging a tab: it hangs on the mouse and the other tabs make room once it covers half of them
- Renaming a tab: a click next to the field takes the new name (before, only Enter did)
- SSH tabs whose connection failed keep the host name and show a red ✗ (before: "Shell")
- SSH manager: the PuTTY note is one line now, the puttygen commands open on a click
- hooks.toml: `enable` is accepted as well as `enabled`
- With DAMAST_DEBUG=1 the log shows recognized shortcuts and what a paste got from the clipboard

## 0.13.0

Stabilization, findings from the test plan:

- Tab bar: all tabs share one width and get narrower with many tabs; below a minimum width the
  bar scrolls sideways and keeps the active tab in view. "+" is always visible. The mouse wheel
  over the tab bar switches tabs
- Dragging tabs no longer jumps back and forth between tabs of different widths
- Splits have a minimum size (24 columns, 5 lines). Tiny panes garbled the prompt and made it look
  as if typing went nowhere; instead a note says there is no room for another split
- Closing the window asks first when something still runs (e.g. "Something is still running in
  2 panes: ssh pve-01, htop"). New setting `confirm_close = "running"` (default), `"always"` or
  `"never"`; older configs get the section added
- SSH: a dim "Connecting to … " line right away and a 10 s connect timeout, so a wrong address
  no longer shows an empty tab for minutes. The error line after a failed connection is now in
  the selected language
- SSH manager: PuTTY keys (.ppk) are no longer offered in the key list (ssh can't use them),
  a note shows the puttygen command to convert them
- Hooks with `dir`: work on systems where /home is a link to /var/home (Bazzite, Silverblue).
  Folders are now shown as /home/… there, as the shell does
- `damast show --help` follows the language setting

## 0.12.0

- License: MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE), author MrRightInHD
- "About Damast" in the command palette: version, license, author, link to GitHub (opens the
  browser) and the main building blocks with their licenses
- `damast --help` shows license and repository
- README: license section, credits for iced and alacritty_terminal, status and roadmap updated

## 0.11.3

- README: screenshots (main window, AI, palette, SSH manager, images)
- Fix: when missing sections were appended to an older config.toml, keys the file already had
  were added a second time ("duplicate key")
- `scripts/screenshot-demo.sh`: clean demo environment for screenshots (own home folder with demo
  SSH hosts, demo project and history – nothing of your own is shown or changed)
- `DAMAST_PROMPT_HOST` replaces user@host in the prompt styles, `DAMAST_WINDOW_SIZE` sets the size
  of a new window (both used by the demo script)
- The demo script starts everything in English (LC_ALL=C.UTF-8), also git and ls output
- The demo script uses the real path of the demo folder, so new panes show "~" instead of
  /var/home/<user>/… on Bazzite and Silverblue

## 0.11.2

- Examples use a "Production" group instead of customers (hooks template, AI blocked groups,
  SSH window placeholder, README)
- README: new step-by-step installation for Fedora, Ubuntu/Debian, Arch and immutable systems
  (Bazzite, Silverblue) with update and uninstall; only Rust, git and a C compiler are needed
- README: English palette names in the drop-down section, "Y runs" for hook confirmations
- README: installation moved to the top, "Building" became "Development"

## 0.11.1

- Palette, theme picker and SSH window: the scrollbar now sits next to the list instead of
  covering the shortcut chips on the right
- README: the introduction now names which ideas come from which terminal

## 0.11.0

- English user interface, German as an option: `language = "auto"` (default) follows the system
  language (German if LANG starts with "de", English otherwise), `"en"` and `"de"` force a language.
  Also switchable in the palette ("Language: English" / "Sprache: Deutsch"), applies immediately.
- Translated: palette, SSH window, search, theme picker, AI bar, hook confirmations and messages,
  notifications, error messages, `damast --help`, `damast install`, keyboard shortcut labels
  (Ctrl/Strg), menu and launcher entries (with German translations for KDE)
- New config.toml and hooks.toml are created in the chosen language. Existing files stay as they are;
  missing sections are appended in the chosen language.
- AI answers in the UI language. The instructions to the model are now always English (small local
  models follow them better). Hidden secrets show up as [SECRET] or [GEHEIM].
- Code comments, shell integration scripts, README, CHANGELOG and patch notes are now English
- Debug output (DAMAST_DEBUG) is English, except for the hook line, which follows the UI language

## 0.10.2

- Removed GitHub Models: the service was shut down on 2026-07-30 (it only answered "OK").
  If ai_provider = "github" is still set, a clear notice appears.
- The default provider is now Ollama (local, free, no key)
- README: setting up Ollama with an AMD GPU via Podman

## 0.10.1

- GitHub Models: the answer was "not readable" because GitHub sends only the bare text for the
  Accept header application/vnd.github+json. Now application/json, and plain text answers are
  understood as well.
- Unreadable answers show status, type and the start of the answer

## 0.10.0

- AI help with GitHub Models (default), OpenAI, Claude and Ollama (local or on the network)
  - Ctrl+Shift+A: explain the selection or explain/summarize the selected or last command,
    pressing it again closes the bar
  - Failed commands show "✗ … · explain", a click explains the error
  - "# description" + Ctrl+Enter: suggested command, Enter puts it into the input line
    (it is never run). Without "#", Ctrl+Enter is a normal Enter.
  - Answers in a bar at the bottom (copy, Esc closes, the Esc does not reach the shell)
- Privacy: only what you select is sent, at most ai_max_lines lines; passwords, tokens,
  private keys, credentials in URLs etc. are replaced first; ai_blocked_groups blocks SSH groups;
  preview on the first send per provider (ai_preview)
- API keys in KWallet / Secret Service (entered in the bar or via the palette, plus
  "delete API key"), alternatively GITHUB_TOKEN / OPENAI_API_KEY / ANTHROPIC_API_KEY.
  A rejected key makes Damast ask again.
- Unknown model with GitHub Models: the error message lists available models
- New settings ai_provider, ai_model, ai_url, ai_blocked_groups, ai_preview, ai_max_lines
  (added to existing config.toml files)

## 0.9.2

- Hooks: new condition `except` (exceptions), e.g. so that "command finished" does not fire when
  ssh, htop, nano, less etc. end
- A tab color from a hook now also applies to the frame and the "SSH · host" sign (before only the tab line)
- README: status and roadmap updated

## 0.9.1

- Icon "from the forge": Damascus steel with a glowing >_ (SVG and PNG 16–512 in assets/icon)
- `damast install` sets up program (~/.local/bin), icon and menu entry,
  `damast uninstall` removes them again. Menu entry with the action "show/hide drop-down".
- Window icon set, drop-down launcher and autostart use the Damast icon

## 0.9.0

- Hooks in ~/.config/damast/hooks.toml ("when X, then Y"), changes apply immediately, errors show a
  notice below the tabs. Created on first start with commented, disabled examples.
- Triggers: SSH connection (host, group), command finished (command, exit code, minimum duration),
  text in the output (only real output, not prompt and input), folder change, before running
- Actions: run a command (with DAMAST_* variables), type text (with SSH only after the login,
  never into a password prompt), desktop notification, push, highlight lines, color the tab, confirmation
- Push services: Pushover, Gotify, ntfy, webhook (the JSON fits Discord, Home Assistant and others).
  Tokens directly, from a file or an environment variable; hooks.toml is set to chmod 600.
- Confirmation before dangerous commands: Y runs it, N/Enter/Esc cancels (Enter deliberately means "no")
- Palette: "Edit hooks"

## 0.8.0

- Images in the terminal: Kitty graphics protocol (direct, file, temporary file; PNG and raw data,
  zlib-compressed, in chunks), Sixel and iTerm2 inline images (also in parts). Works with
  chafa, timg, img2sixel, yazi, fastfetch etc., also over SSH.
- Images sit in the text, scroll with it and disappear with clear. Animated GIFs play.
- Damast answers Kitty queries and reports Sixel in the device attributes, so that programs
  detect image support
- `damast show IMAGE` shows PNG, JPEG, GIF, WebP and BMP (--width/--height in cells, px or %).
  Available in every Damast shell, even if Damast is not in PATH.
- Memory limit for images per pane: image_memory_mb (default 256), the oldest images are dropped first
- Large sequences are collected piece by piece, normal text output stays as fast as before

## 0.7.2

- The drop-down was empty after being shown again (no text): when the last window closed, iced
  dropped its graphics part and rebuilt it, without text on Wayland/Vulkan. Damast now keeps it
  (patched copy of iced_winit in patches/).
- Drop-down on the primary screen: size and position come from KDE (kscreen-doctor), because a
  window on Wayland does not learn its screen. Before, 1920 × 1080 at position 0,0 was assumed –
  with several screens the drop-down ended up too small in a corner.

## 0.7.1

- Drop-down: `--toggle` always hides an open drop-down. Before, Damast tried to bring it to the front
  when it had no focus; KWin refuses that on Wayland, and the drop-down then stayed put.
- DAMAST_DEBUG=1 logs window events, screen size, cell size and terminal size
  (for debugging, e.g. with several screens)

## 0.7.0

- Drop-down mode: `damast --dropdown` starts a separate instance with its own tabs and session,
  `damast --toggle` shows and hides it (and starts it if needed). While hidden, the shells keep
  running. A second `--dropdown` does not start a second instance.
- Size via dropdown_height / dropdown_width (share of the screen), optionally hide when clicking
  elsewhere (dropdown_hide_on_blur)
- Palette: "Set up drop-down in KDE" creates a launcher and a KWin rule (top, no border, always on top,
  not in the taskbar/Alt+Tab; kwinrulesrc is backed up first) and opens the shortcut settings.
  "Start drop-down at login" toggles autostart. Inside a distrobox it starts via distrobox-enter.
- Palette in the normal window: "Open drop-down", in the drop-down: "Quit drop-down"
- Palette, theme picker and SSH window adapt to small windows (list or form scrolls)
- Notice bar below the tabs (e.g. after the setup), a click closes it
- `damast --help`

## 0.6.0

- Command palette (Ctrl+Shift+P): all actions with shortcuts, themes (via "Choose theme"),
  prompt styles, tabs and SSH hosts in one list with fuzzy search ("nt" finds "New tab").
  The theme picker no longer has its own shortcut.
- Search (Ctrl+Shift+F) in the whole scrollback of the active pane: all matches highlighted, counter,
  Enter up, Shift+Enter down, switches for case sensitivity, regular expressions
  and "selected command only". Selected text becomes the search text, text and switches are kept.
- Notices on background tabs: dot for new output, ✓/✗ when a command finished,
  orange dot for a bell or a program notification (OSC 9 / OSC 777).
  Desktop notification when Damast is not in the foreground or the tab is hidden (at most every 3 s per pane),
  and the taskbar entry flashes.
- Restore session (restore_session, default on): tabs, splits, folders, tab names, sync
  and SSH connections come back on the next start. ssh typed by hand is run again in a shell.
  The screen content is not saved.
- Ctrl+Shift+↑/↓ now always selects the previous/next command, even if everything fits on one
  screen (before, nothing happened then), and only scrolls if needed
- Older config files get missing sections appended automatically

## 0.5.2

- Transparency in fine steps: on many systems iced chose a surface format with only 2 bits of alpha
  (4 steps). From opacity ≈ 0.84 the window was completely opaque, below that it jumped.
  Damast now prefers a format with 8-bit alpha (patched copy of iced_wgpu in patches/).
- opacity now goes down to 0.0 (before silently at least 0.2)
- DAMAST_DEBUG=1 shows the offered and the chosen surface format at startup

## 0.5.1

- Mouse pointer in the SSH window and the theme picker: normal arrow instead of the text cursor
  (the terminal's text cursor below showed through). Hand over entries, stars and color dots,
  text cursor only in the search field and input fields.
- Entries under the mouse are subtly highlighted (the selection stays where it is;
  so in the theme picker the theme does not change just by hovering)

## 0.5.0

- SSH window (Ctrl+Shift+H): all hosts from ~/.ssh/config (with Include, patterns like web-* are skipped),
  search, groups, favorites, color per host, "last connected"
- Connect with Enter in a new tab, Ctrl+Enter side by side; if the connection fails,
  the message stays until Enter is pressed
- Create, edit, delete hosts (Ctrl+N / Ctrl+E): they go into ~/.ssh/config.d/damast.conf,
  which is included in ~/.ssh/config (backup config.damast-backup first).
  Hosts from your own config are read-only, group/color/favorite still work.
- Key selectable from ~/.ssh; only the path is stored (IdentityFile), never passwords
  or key contents. PuTTY keys (.ppk) are shown with a hint about puttygen.
- SSH sessions are recognized even if ssh is typed by hand: the tab is named like the host,
  SSH badge and color line on the tab, frame in the host color, small "SSH · host" sign
- Tab/Shift+Tab jumps from field to field in the form

## 0.4.2

- Number pad: digits arrive again (before, the key was evaluated without the NumLock state,
  8 became e.g. arrow up; only 5 worked)

## 0.4.1

- Multi-line prompts (e.g. twoline): highlighting and suggestions work now.
  The last prompt line gets its own mark, because the shell only redraws that line while typing.
- Alt+Right accepts the next word of the suggestion (before it always switched panes).
  Without a suggestion Alt+Right switches to the right pane as usual.
- Ctrl+Right also accepts the next word when a suggestion is shown

## 0.4.0

- Shell integration for bash, zsh and fish: loaded automatically at start,
  your own .bashrc/.zshrc/config.fish stays unchanged (can be switched off with shell_integration)
- Command blocks: stripe on the left, green/red by success, badge with exit code and duration,
  thin line between commands
- Ctrl+Shift+↑/↓ jumps to the previous/next command and selects it
- A click in the left margin selects a block; Ctrl+Shift+C then copies the output,
  Ctrl+Shift+Alt+C the command
- Highlighting while typing: command green (exists) or red (unknown), options, strings,
  variables, operators, comments; existing paths underlined. Knows aliases and functions.
- Suggestions from history (gray after the cursor): Right or End accepts everything,
  Alt+Right the next word. Sources: bash/zsh/fish history plus Damast's own history with
  folder (commands from the current folder take precedence)
- Five prompt styles for bash and zsh: damast (powerline), minimal, arrow, classic, twoline;
  with git branch and exit code, switch without restart via "prompt" in the config
- Powerline arrows and half circles are drawn by Damast and fill the full line height
- Notification when a long command finished and Damast is not in the foreground
- Older config.toml files are extended with the new settings automatically
- fish keeps its own suggestions and highlighting, Damast adds the blocks

## 0.3.3

- The terminal area is now really as transparent as set in the config
  (there was still a second color layer below the terminal, the fix from 0.3.1 had not reached it)

## 0.3.2

- Tab bar more opaque with transparency, damast --version

## 0.3.1

- Even transparency: tab bar and terminal are equally transparent (before, two color layers lay on
  top of each other behind the terminal, so the tab bar looked more transparent)

## 0.3.0

- Config file ~/.config/damast/config.toml, created with comments on first start
- Config changes apply immediately on save, without restart (except blur)
- Configurable: theme, font, font size, line height, padding, scrollback, cursor shape,
  cursor blinking, shell, opacity (transparency), blur behind the window (KDE)
- Errors in the config are shown as a short line with the line number, old values stay active
- 29 built-in themes, including Matrix, Cyberpunk, Neon, Pikachu, Gold, Silver, Bronze,
  Catppuccin, Dracula, Nord, Gruvbox, Tokyo Night, Rosé Pine, Solarized and light variants
- Custom themes as files in ~/.config/damast/themes/ (an example is included)
- Theme picker (Ctrl+Shift+P): live preview while browsing, search, favorites with a star at the top,
  Enter applies and saves, Esc restores the previous theme
- Tab bar, frames and dividers adapt to every theme
- Ctrl+Shift+0 resets the font size to the value from the config

## 0.2.0

- Tabs: bar at the top with an accent line on the active tab, + for a new tab, × and middle click to close
- Rename tabs by double-click (empty name = automatic title again), move them with the mouse
- Splits side by side (Ctrl+Shift+D) and stacked (Ctrl+Shift+E), nested as you like
- Divider (4 px) movable with the mouse, lights up on hover
- Active pane clearly visible: accent frame, other panes dimmed with an outlined cursor
- Sync (Ctrl+Shift+S): input goes to all panes of the tab, orange frames and a SYNC badge on the tab
- New tabs and panes start in the folder of the active pane
- Shortcuts: Ctrl+Shift+T/W, Ctrl+PgUp/PgDn, Alt+1-9, Alt+arrow keys
- When a shell exits, only its pane closes; the last pane closes the tab
- The window title shows the active tab

## 0.1.0

- First terminal window: starts the default shell, GPU-rendered (Wayland and X11)
- Colors: 16, 256 and truecolor; bold, italic, underline, strikethrough, dim, inverse
- Built-in font JetBrains Mono with ligatures; wide characters and emoji
- Block characters (bars, shades, quadrants) are drawn by Damast without gaps
- 10,000 lines of scrollback, mouse wheel, Shift+PgUp/PgDn, subtle scroll indicator
- Select with the mouse (double click = word, triple click = line), middle click pastes
- Copy/paste with Ctrl+Shift+C/V, bracketed paste
- Mouse support for programs like vim, htop, btop
- Zoom with Ctrl+Shift+Plus/Minus/0 and Ctrl+mouse wheel
- Window title from the program, cleaned of picture characters
- The window closes when the shell exits
