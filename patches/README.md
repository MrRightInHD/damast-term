# Patched dependencies

## iced_wgpu 0.14.0

Copy of [iced_wgpu](https://github.com/iced-rs/iced) 0.14.0 (MIT license, © Héctor Ramón and contributors)
with one change in `src/window/compositor.rs`:

iced takes the first surface format the graphics card offers. On many systems that is
`Rgb10a2Unorm` with only 2 bits of alpha – which gives just 4 levels of transparency
(from opacity ≈ 0.84 the window looks opaque). The change prefers a format with 8-bit alpha.

With `DAMAST_DEBUG=1` Damast prints the offered formats and the chosen one at startup.

Included via `[patch.crates-io]` in `Cargo.toml`. Can be dropped once iced handles this itself.

## iced_winit 0.14.1

Copy of [iced_winit](https://github.com/iced-rs/iced) 0.14.1 (MIT license, © Héctor Ramón and contributors)
with one change in `src/lib.rs`:

When the last window closes, iced drops the compositor (graphics part) and builds it again for the
next window. On Wayland/Vulkan the new compositor no longer drew any text: the drop-down was empty
after being shown again. The change keeps the compositor.
