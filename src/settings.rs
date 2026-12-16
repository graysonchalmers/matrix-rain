use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Tracer head speed in rows per second.
    pub speed: f32,
    /// Cell grid columns.
    pub columns: u32,
    /// Cell grid rows.
    pub rows: u32,
    /// Fraction of cells a tracer prints a glyph into (0.2..1.0).
    pub density: f32,
    /// Seconds between tracer releases per column (smaller = denser rain).
    pub column_interval: f32,
    /// Shortest trail length in rows (fade length of printed glyphs).
    pub len_min: u32,
    /// Longest trail length in rows.
    pub len_max: u32,
    /// Percentage of printed cells that keep changing glyph in place.
    pub rotator_percent: f32,
    /// +/- fraction of speed applied per tracer (0..0.8).
    pub speed_variability: f32,
    /// +/- fraction of brightness applied per tracer (0..0.5).
    pub brightness_variability: f32,
    /// Every Nth tracer is a dim "negative" tracer (0 disables).
    pub negative_every: u32,
    /// Body glyph colour (RGB 0..1).
    pub base_color: [f32; 3],
    /// Head / glow colour.
    pub accent_color: [f32; 3],
    /// Per-character blur (mip level offset, 0 = crisp).
    pub char_blur: f32,
    /// Extra blur applied to fading trail glyphs.
    pub trail_blur: f32,
    /// Additive glow strength (0 disables).
    pub glow_strength: f32,
    /// Glow quad expansion, 1.0..2.0 (2.0 = full atlas pad).
    pub glow_expand: f32,
    /// Wide soft bloom strength (0 disables the second glow pass).
    pub bloom_strength: f32,
    /// Depth layering: far tracers are dimmer, smaller, blurrier and slower (0 = flat).
    pub depth_strength: f32,
    /// Number of discrete depth planes glyphs sit on (1 = flat, 3-6 = layered).
    pub depth_layers: u32,
    /// Rows over which printed glyphs fade out at the bottom edge (0 = hard cut).
    pub fade_bottom: u32,
    /// Mean seconds between glyph burst events (0 disables).
    pub burst_interval: f32,
    /// Mean seconds between whole-screen lightning flashes (0 disables).
    pub lightning_interval: f32,
    /// Draw an fps counter in the corner.
    pub show_fps: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            speed: 7.0,
            columns: 218,
            rows: 112,
            density: 0.9,
            column_interval: 8.0,
            len_min: 16,
            len_max: 42,
            rotator_percent: 4.0,
            speed_variability: 0.25,
            brightness_variability: 0.25,
            negative_every: 8,
            base_color: [0.46, 0.86, 0.48],
            accent_color: [0.88, 1.0, 0.94],
            char_blur: 0.30,
            trail_blur: 0.78,
            glow_strength: 1.40,
            glow_expand: 1.88,
            bloom_strength: 0.95,
            depth_strength: 0.90,
            depth_layers: 5,
            fade_bottom: 6,
            burst_interval: 0.0,
            lightning_interval: 0.0,
            show_fps: false,
        }
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        self.speed = self.speed.clamp(0.5, 60.0);
        self.columns = self.columns.clamp(16, 400);
        self.rows = self.rows.clamp(8, 260);
        self.density = self.density.clamp(0.1, 1.0);
        self.column_interval = self.column_interval.clamp(0.2, 20.0);
        self.len_min = self.len_min.clamp(1, 250);
        self.len_max = self.len_max.clamp(self.len_min, 400);
        self.rotator_percent = self.rotator_percent.clamp(0.0, 100.0);
        self.speed_variability = self.speed_variability.clamp(0.0, 0.9);
        self.brightness_variability = self.brightness_variability.clamp(0.0, 0.8);
        self.char_blur = self.char_blur.clamp(0.0, 1.0);
        self.trail_blur = self.trail_blur.clamp(0.0, 1.0);
        self.glow_strength = self.glow_strength.clamp(0.0, 2.0);
        self.glow_expand = self.glow_expand.clamp(1.0, 2.0);
        self.bloom_strength = self.bloom_strength.clamp(0.0, 1.5);
        self.depth_strength = self.depth_strength.clamp(0.0, 1.0);
        self.depth_layers = self.depth_layers.clamp(1, 8);
        self.fade_bottom = self.fade_bottom.min(self.rows);
        self.burst_interval = self.burst_interval.clamp(0.0, 600.0);
        self.lightning_interval = self.lightning_interval.clamp(0.0, 600.0);
        for c in self.base_color.iter_mut().chain(self.accent_color.iter_mut()) {
            *c = c.clamp(0.0, 1.0);
        }
    }
}

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MatrixRain").join("settings.json")
}

pub fn load() -> Settings {
    let p = settings_path();
    let mut s = std::fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
        .unwrap_or_default();
    s.sanitize();
    s
}

pub fn save(s: &Settings) -> std::io::Result<PathBuf> {
    let p = settings_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&p, serde_json::to_string_pretty(s)?)?;
    Ok(p)
}
