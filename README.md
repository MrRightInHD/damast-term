# Damast

A terminal that combines the best of many terminals in one.

Like Damascus steel, forged from many layers into a single blade: Damast takes the features
people love in kitty, WezTerm, Warp, iTerm2, Konsole, tmux, Guake and others and brings them
together in one fast, native application.

Written in Rust, built on [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal)
for terminal emulation and [`iced`](https://iced.rs) for the GPU-accelerated user interface.

> Status: early development (v0.3). Linux first, other platforms later.

## Features

- Tabs: rename by double click, reorder by dragging, close with middle click
- Splits side by side and stacked, nested, resizable by dragging the divider
- The active pane is always obvious: accent frame, other panes dimmed
- Sync input: type into all panes of a tab at once
- New tabs and panes open in the current directory
- 29 built-in themes with live preview picker and favorites, custom themes from files
- Configuration file with live reload, transparency and background blur
- Runs your default shell in a GPU-rendered window (Wayland and X11)
- Full colors: 16, 256 and true color, bold, italic, underline, strikethrough
- Ligatures, wide characters (CJK), emoji, gap-free block elements
- Scrollback (10,000 lines) with mouse wheel and Shift+PageUp/PageDown
- Mouse selection (double click = word, triple click = line), primary selection
- Copy/paste, bracketed paste, mouse reporting for TUI apps (vim, htop, btop ...)
- Zoom with Ctrl+Shift+Plus/Minus/0 or Ctrl+mouse wheel

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| Ctrl+Shift+T | New tab |
| Ctrl+Shift+W | Close pane (last pane closes the tab) |
| Ctrl+PageUp / Ctrl+PageDown | Previous / next tab |
| Alt+1 … Alt+9 | Go to tab 1–9 |
| Ctrl+Shift+D | Split side by side |
| Ctrl+Shift+E | Split stacked |
| Alt+Arrow keys | Move between panes |
| Ctrl+Shift+S | Sync input to all panes of the tab |
| Ctrl+Shift+P | Theme picker |
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste |
| Shift+Insert | Paste |
| Middle click | Paste selection |
| Shift+PageUp / Shift+PageDown | Scroll one page |
| Shift+Home / Shift+End | Scroll to top / bottom |
| Ctrl+Shift+Plus / Minus / 0 | Bigger / smaller / default font size |
| Shift + mouse | Select text even if an app uses the mouse |

## Configuration

On first start Damast creates `~/.config/damast/config.toml` with commented defaults.
Changes apply immediately when the file is saved.

| Key | Default | Description |
|---|---|---|
| `theme` | `"damast"` | Color theme (choose with Ctrl+Shift+P) |
| `font_family` | `"JetBrains Mono"` | Any installed monospace font |
| `font_size` | `14` | Font size |
| `line_height` | `1.36` | Line height as a factor of the font size |
| `padding` | `8` | Space between window border and text |
| `scrollback` | `10000` | Lines kept in history |
| `cursor_style` | `"block"` | `block`, `beam` or `underline` |
| `cursor_blink` | `false` | Blinking cursor |
| `shell` | `""` | Shell to start, empty = your default shell |
| `opacity` | `1.0` | Background opacity (0.2–1.0) |
| `blur` | `false` | Blur behind the window (KDE, needs restart) |

Custom themes go into `~/.config/damast/themes/<name>.toml` (see `beispiel.toml.txt` there).

## Building

Requires Rust (stable) and on Linux the development files for fontconfig, freetype,
xkbcommon and wayland.

```bash
cargo run            # start in development mode
cargo build --release
```

## Roadmap

- v0.4 Shell integration: command blocks, prompt styles (bash, zsh, fish)
- v0.5 SSH manager based on `~/.ssh/config`
- v0.6 Command palette, search, notifications, session restore
- v0.7 Drop-down mode

## Credits

Bundled font: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono),
licensed under the SIL Open Font License 1.1 (see `assets/fonts/OFL.txt`).
