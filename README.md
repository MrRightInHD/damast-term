# Damast

A terminal that combines the best of many terminals in one.

Like Damascus steel, forged from many layers into a single blade: Damast takes the features
people love in kitty, WezTerm, Warp, iTerm2, Konsole, tmux, Guake and others and brings them
together in one fast, native application.

Written in Rust, built on [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal)
for terminal emulation and [`iced`](https://iced.rs) for the GPU-accelerated user interface.

> Status: early development (v0.1). Linux first, other platforms later.

## Features (v0.1)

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
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste |
| Shift+Insert | Paste |
| Middle click | Paste selection |
| Shift+PageUp / Shift+PageDown | Scroll one page |
| Shift+Home / Shift+End | Scroll to top / bottom |
| Ctrl+Shift+Plus / Minus / 0 | Bigger / smaller / default font size |
| Shift + mouse | Select text even if an app uses the mouse |

## Building

Requires Rust (stable) and on Linux the development files for fontconfig, freetype,
xkbcommon and wayland.

```bash
cargo run            # start in development mode
cargo build --release
```

## Roadmap

- v0.2 Tabs and resizable splits
- v0.3 Themes, configuration file, favorites
- v0.4 Shell integration: command blocks, prompt styles (bash, zsh, fish)
- v0.5 SSH manager based on `~/.ssh/config`
- v0.6 Command palette, search, notifications, session restore
- v0.7 Drop-down mode

## Credits

Bundled font: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono),
licensed under the SIL Open Font License 1.1 (see `assets/fonts/OFL.txt`).
