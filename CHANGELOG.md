# Changelog

## 0.3.0 - 2026-12-15

- Per-monitor independent rain: one borderless always-on-top window per monitor, each with its
  own simulation, random stream and timers (no DWM scaling of a single huge mixed-DPI window;
  60 fps steady on a 3-monitor mixed-DPI setup where the spanning window managed 41-46).
- Control Panel preview: `/p <hwnd>` reparents the window into the preview box and follows its
  size; exits when the dialog closes.
- Optional events (off by default): `burst_interval` spawns localised flashes of fresh glyphs,
  `lightning_interval` triggers a brief whole-screen brightness pulse.
- Native packaging polish: application icon (generated from the atlas), Windows version
  resource (product name, description, company, version) via `build.rs`, GUI subsystem so
  Windows never flashes a console when launching the saver.
- Settings dialog: "Reset to defaults" now reports its status; new Events section.

## 0.2.0 - 2026-12-15

- More glow and depth at no measurable cost: brighter glow and bloom defaults, wide soft halo
  around each tracer head (one extra quad per head), near streams slightly oversized, far
  streams cooler/dimmer/softer/smaller/slower.

## 0.1.0 - 2026-12-15

- First public release.
- GPU-instanced Matrix rain renderer (wgpu + eframe): 55-glyph atlas with 3 mip levels,
  additive glow, wide bloom, per-character and fading-trail blur, depth layering.
- Print-in-place simulation: tracers print glyphs into grid cells that stay put and fade.
- Multi-monitor support: one borderless window spans the full virtual desktop, including
  mixed-DPI setups; grid columns scale with window aspect.
- Named JSON settings (`%APPDATA%\MatrixRain\settings.json`) and a small settings dialog.
- Screensaver modes: `/s`, `/c`, `/p`; install/uninstall scripts; release packaging.
