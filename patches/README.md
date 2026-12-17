# Angepasste Abhängigkeiten

## iced_wgpu 0.14.0

Kopie von [iced_wgpu](https://github.com/iced-rs/iced) 0.14.0 (MIT-Lizenz, © Héctor Ramón und Mitwirkende)
mit einer Änderung in `src/window/compositor.rs`:

iced nimmt das erste Bildformat, das die Grafikkarte anbietet. Auf vielen Systemen ist das
`Rgb10a2Unorm` mit nur 2 Bit Alpha – dann gibt es nur 4 Stufen Durchsichtigkeit
(ab opacity ≈ 0.84 wirkt das Fenster deckend). Die Anpassung bevorzugt ein Format mit 8 Bit Alpha.

Mit `DAMAST_DEBUG=1` zeigt Damast beim Start die angebotenen und das gewählte Format.

Eingebunden über `[patch.crates-io]` in `Cargo.toml`. Kann entfallen, sobald iced das selbst berücksichtigt.

## iced_winit 0.14.1

Kopie von [iced_winit](https://github.com/iced-rs/iced) 0.14.1 (MIT-Lizenz, © Héctor Ramón und Mitwirkende)
mit einer Änderung in `src/lib.rs`:

Wenn das letzte Fenster geschlossen wird, verwirft iced den Compositor (Grafikteil) und baut ihn beim
nächsten Fenster neu auf. Unter Wayland/Vulkan zeichnete der neue Compositor keine Schrift mehr:
Das Drop-down war nach dem Wieder-Einblenden leer. Die Anpassung behält den Compositor.
