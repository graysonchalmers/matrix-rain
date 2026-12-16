# Changelog

## v0.5.0 🐢 ANGER · 88a372 · 2026-12-15

- House build stamp (build-stamp standard): every build is stamped
  `v<version> <emoji> <CODEWORD> · <shortSha> · <date>`, derived deterministically from the commit
  SHA, date and `Cargo.toml` version. `build.rs` embeds it as `MATRIXRAIN_STAMP` and writes
  `build-stamp.json`; `tools/build_stamp/build_stamp.py` is the vendored generator (parity-checked
  against the standard's vectors).
- Version visible in the product: settings dialog title, header line and footer
  (`Matrix Rain settings · v0.5.0` + `MatrixRain v0.5.0 ...`), the `/s` fps overlay (stamp under
  the fps line), `MatrixRain.scr --version`, the startup log line, and the exe's Details tab
  (File version is now the real Cargo version instead of hardcoded 0.3.0.0; Product version is
  the stamp).
- Fix the thin blue/coloured outline around the primary monitor in `/s`: eframe's root window
  kept WS_CAPTION/WS_BORDER styles, leaving a 1 px DWM border line along the top edge, and
  Windows 11's DWM reserves a 1 px top inset even on a WS_POPUP window. Saver windows are now
  re-styled to plain borderless WS_POPUP every frame (winit can re-apply its cached style), DWM
  border/corner rendering is disabled, and each window is placed 1 px higher and 1 px taller so
  the client area covers its monitor edge to edge.
- Pointer-move exit now compares the real OS cursor position (GetCursorPos) against the settle
  position, so synthetic mouse-move messages emitted while saver windows are created or restyled
  no longer end the saver instantly.

## 0.4.0 - 2026-12-15

- Discrete depth planes: new `depth_layers` setting (default 5, 1 to 8). Every tracer belongs to
  one plane with a little jitter inside it; plane controls size, brightness, blur, colour
  temperature and speed (far planes smaller, dimmer, blurrier, cooler, slower). `depth_strength`
  default raised to 0.90 and the cues strengthened.
- Deeper glow/bloom: the glyph atlas now builds 6 mips instead of 3, so soft glyph blobs at high
  LOD are actually blurry instead of tiny; glow pass, bloom pass and the two per-head halo quads
  sample those deep mips and expand wider (halo quads up to 3.6 cells).
- Richer defaults: `char_blur` 0.30, `trail_blur` 0.78, `glow_strength` 1.40, `glow_expand` 1.88,
  `bloom_strength` 0.95. Glow/bloom thresholds lowered so trailing glyphs glow softly too.
- Settings dialog: new "Depth levels (planes)" slider; glow/bloom sliders widened to the real
  ranges (glow up to 2.0, bloom up to 1.5).
- Frame rate unchanged: steady 60 fps on the 3-monitor mixed-DPI setup with 3 independent sims.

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
