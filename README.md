# MatrixRain

A fast, modern Matrix rain screensaver for Windows. One glyph atlas, instanced GPU quads, a
small JSON settings file and a tiny settings dialog.

![MatrixRain demo](docs/demo.gif)

![MatrixRain still](docs/screenshot.png)

## Why

The classic *Matrix Trilogy* screensaver (Tringi, freeware, 2019) looks great but runs at a
capped ~20 fps on legacy immediate-mode OpenGL, never frees its per-glyph textures (the
registry stats show ~238,000 peak texture objects and ~850 MB peak memory), stores its
settings as unnamed 728-byte registry blobs with 60+ knobs, and phones home. MatrixRain
keeps the look (mirrored katakana code, glowing tracer heads, fading trails, rotators,
negative streams) and rebuilds it from scratch:

- **fast**: 55-60 fps on a laptop GPU at a 218x112 grid; the original is capped at 20 fps
- **print-in-place rain**: the bright tracer moves down row by row and prints each glyph into
  a cell; the glyph stays put until it fades out or is overwritten
- **blur and glow**: per-character blur, fading-trail blur, additive glow and wide bloom
- **depth layering**: far streams are dimmer, smaller, softer and slower than near streams
- **all monitors**: one borderless window per monitor, each running its own simulation with
  its own random stream (independent rain on every screen, works with mixed-DPI setups)
- **native screensaver modes**: `/s` run, `/c` settings, `/p <hwnd>` embeds into the Windows
  Screen Saver preview box; installed to System32 with a proper icon and version resource
- **depth**: glyphs sit on 5 discrete depth planes (configurable 1 to 8); far planes are smaller,
  dimmer, blurrier, cooler and slower, near planes larger and crisper
- **glow & bloom**: adaptive glow pass plus a wide multi-mip bloom, with two soft halo quads per
  tracer head
- **optional events**: glyph bursts and lightning flashes (off by default)
- **sane settings**: named JSON at `%APPDATA%\MatrixRain\settings.json` plus a small dialog
- **no telemetry, no auto-update, no hardware probing**

No code or assets from the original screensaver are used.

## Version & build stamp

MatrixRain follows the house build-stamp standard
(`_agent-commons/reference/build-stamp-standard.md`). Every build is stamped from its commit:

```
v0.5.0 🦑 EMBER · 4a1c2f · 2026-09-06
```

- derived deterministically from the commit SHA (emoji from the first 8 hex digits, codeword from
  the next 8) and the commit date, with the version taken from `Cargo.toml`
- generated at build time by `build.rs` (embedded in the binary as `MATRIXRAIN_STAMP` and written
  to `build-stamp.json`); `python tools/build_stamp/build_stamp.py --print` prints the same stamp
- where to see it: the settings dialog title and header (`MatrixRain.scr /c`), the fps overlay in
  `/s` when `show_fps` is on, `MatrixRain.scr --version`, the startup log line, and the exe's
  Details tab (Product version / File version)
- rebuilds reuse an existing `build-stamp.json` when its commit is an ancestor of HEAD and its
  version matches `Cargo.toml`, so the stamp of a release stays fixed after the stamp file itself
  is committed

## Install

Requirements: Windows 10/11, a GPU with Vulkan/DX12 support (wgpu). The build is a single
self-contained `MatrixRain.scr` (no runtime to install).

### From a release zip

1. Unpack `MatrixRain.scr`, `install.ps1` and `uninstall.ps1`.
2. Right-click `install.ps1` -> *Run with PowerShell*, or:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The script copies `MatrixRain.scr` into `C:\Windows\System32` (elevating with UAC if needed)
so it appears in **Settings -> Personalization -> Lock screen -> Screen saver** as
"MatrixRain", sets it as the active screensaver (3 minute timeout, lock not required) and keeps
a copy of nothing else. `uninstall.ps1` removes the file and clears the registry values.

To pick a different timeout, pass `-TimeoutSec 300`.

### Manual install

Copy `MatrixRain.scr` to `C:\Windows\System32`, open Screen saver settings, select
"MatrixRain", choose your timeout, OK.

## Using it

| Invocation | Behaviour |
|---|---|
| Screen saver idle timeout | Fullscreen rain on every monitor. Any key or mouse button exits; moving the mouse more than a few pixels exits. |
| `MatrixRain.scr` (no args) or `/c` | Settings window: sliders for everything, Save writes the JSON file. |
| `MatrixRain.scr /s` | Run the saver now (one window per monitor). |
| `MatrixRain.scr /p <hwnd>` | Embeds into the Windows Screen Saver preview box (Windows passes the HWND). |

Settings live in `%APPDATA%\MatrixRain\settings.json`. Every key is optional; missing keys
fall back to defaults. Copy the file to share a preset.

| Key | Default | Meaning |
|---|---|---|
| `speed` | 7.0 | Tracer speed in rows per second |
| `columns` / `rows` | 218 / 112 | Grid density (columns defined for a 16:10 monitor; columns scale with window aspect) |
| `density` | 0.9 | Fraction of cells a tracer prints into |
| `column_interval` | 8.0 | Mean seconds between tracer releases per column |
| `len_min` / `len_max` | 16 / 42 | Trail length range in rows (fade time = length / speed) |
| `rotator_percent` | 4.0 | % of printed glyphs that keep mutating in place |
| `speed_variability` | 0.25 | +/- speed spread per tracer |
| `brightness_variability` | 0.25 | +/- brightness spread per tracer |
| `negative_every` | 8 | Every Nth tracer prints dim (0 = off) |
| `base_color` | [0.46, 0.86, 0.48] | Body glyph colour |
| `accent_color` | [0.88, 1.0, 0.94] | Head / glow colour |
| `char_blur` | 0.30 | Per-character blur (atlas mip offset, 0 = crisp) |
| `trail_blur` | 0.78 | Extra blur on fading trail glyphs |
| `glow_strength` | 1.40 | Additive glow strength |
| `glow_expand` | 1.88 | Glow spread (1.0-2.0) |
| `bloom_strength` | 0.95 | Wide soft bloom pass strength (heads also get a wide halo) |
| `depth_strength` | 0.90 | Depth layering (far streams dim/cool/small/soft/slow; near slightly oversized) |
| `fade_bottom` | 6 | Rows of bottom-edge fade |
| `burst_interval` | 0.0 | Mean seconds between glyph burst events (0 = off) |
| `lightning_interval` | 0.0 | Mean seconds between whole-screen lightning flashes (0 = off) |
| `show_fps` | false | Small fps counter in the corner |

## Build from source

```bash
cargo build --release
# target/release/matrix-rain.exe -> rename to MatrixRain.scr
```

Rust 1.80+ (edition 2021), MSVC toolchain on Windows. Dependencies: eframe/egui/egui-wgpu
(0.36), wgpu 30, serde, image, bytemuck, windows-sys.

`python tools/make_atlas.py assets/fonts/MPLUS1Code.ttf assets/atlas.png` rebuilds the glyph
atlas if you want a different glyph set (55 glyphs, 8x7 grid of 128 px tiles, 64 px glyph
centred with 32 px glow padding). `python tools/gen_icon.py assets/atlas.png assets/icon.ico
assets/icon.png` rebuilds the app icon; `build.rs` embeds the icon and version info into the
exe via `winresource` (needs the Windows SDK `rc.exe`, present with the MSVC toolchain).
`scripts/package.ps1` builds and zips a release.

### How it works

- `src/sim.rs`: cell-grid simulation. A tracer (bright head) moves down one row at a time and
  prints a glyph into each cell it enters. Printed glyphs stay in their cell and fade linearly
  in place (`decay = speed / trail_len`) until they vanish or are overwritten. Rotators mutate
  in place. Negative tracers print dim. Each tracer gets a random depth plane. The grid is
  warmed up headlessly before the first frame so the screen starts full.
- `src/render.rs`: one 1024x896 RGBA atlas (3 CPU-built mip levels, embedded in the binary).
  Instanced draw, 6 vertices per instance, one bind group per frame. Passes: additive tight
  glow, additive wide bloom, premultiplied-alpha body. Per-instance `spread` expands the quad
  around the cell centre (the 32 px atlas pad allows up to 2x without bleeding into neighbours)
  and `lod` selects the mip for blur. No per-glyph texture binds, nothing allocated per frame.
- `src/main.rs`: eframe/egui shell. `/s` puts the primary monitor in the root viewport and
  creates one borderless always-on-top immediate viewport per additional monitor, each with
  its own `Sim` (own seed, timers and clock). Every window's physical rect is re-asserted with
  Win32 `SetWindowPos` on mixed-DPI systems where winit's DPI-change handling would shrink it.
  Any key/button or real pointer movement on any monitor closes the whole saver. `/c` shows
  the settings window and `/p <hwnd>` reparents the window into the preview box via
  `SetParent` and follows its client size. `--shot`, `--frames` are dev capture modes;
  `MATRIXRAIN_FPS=1` logs fps and `MATRIXRAIN_LOG=<file>` redirects diagnostics to a file
  (the release build is a GUI-subsystem binary).

## Credits and licences

- Code: MIT (see `LICENSE`).
- Glyph atlas: rendered from **M PLUS 1 Code** (Copyright 2021 The M+ FONTS Project Authors),
  licensed under the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`). The font file is
  included only so the atlas can be rebuilt.
- Inspired by Tringi's *The Matrix Trilogy Screensaver*. Not affiliated with or endorsed by
  it, the Matrix film rights holders, or any related party. No assets from the original
  screensaver are included.
