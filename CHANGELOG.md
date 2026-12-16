# Changelog

## 0.1.0 - 2026-12-15

- First public release.
- GPU-instanced Matrix rain renderer (wgpu + eframe): 55-glyph atlas with 3 mip levels,
  additive glow, wide bloom, per-character and fading-trail blur, depth layering.
- Print-in-place simulation: tracers print glyphs into grid cells that stay put and fade.
- Multi-monitor support: one borderless window spans the full virtual desktop, including
  mixed-DPI setups; grid columns scale with window aspect.
- Named JSON settings (`%APPDATA%\MatrixRain\settings.json`) and a small settings dialog.
- Screensaver modes: `/s`, `/c`, `/p`; install/uninstall scripts; release packaging.
