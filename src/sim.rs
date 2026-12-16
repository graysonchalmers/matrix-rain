use crate::settings::Settings;
use bytemuck::{Pod, Zeroable};

pub const GLYPH_COUNT: u32 = 55;
const EMPTY: u8 = 255;
const NO_HEAD: u16 = 0xffff;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Instance {
    pub pos: [f32; 2],
    pub glyph: u32,
    pub rgb: [f32; 3],
    pub alpha: f32,
    /// Quad expansion around the cell centre (1.0 = glyph fills the cell).
    pub spread: f32,
    /// Atlas mip level to sample (higher = blurrier).
    pub lod: f32,
}

#[derive(Clone, Copy)]
struct Cell {
    ch: u8,
    intensity: f32,
    /// Intensity lost per second (1.0 / trail_seconds).
    decay: f32,
    bright: f32,
    /// Depth plane of the tracer that printed this glyph (0 = far, 1 = near).
    depth: f32,
    /// Tracer id that currently owns this cell as its head, or NO_HEAD.
    head: u16,
    negative: bool,
    rotator: bool,
    next_change: f32,
    /// Event flash overlay (0..1): tinted toward the accent colour and pushed into glow/bloom.
    burst: f32,
}

impl Cell {
    const EMPTY: Cell = Cell {
        ch: EMPTY,
        intensity: 0.0,
        decay: 0.0,
        bright: 1.0,
        depth: 1.0,
        head: NO_HEAD,
        negative: false,
        rotator: false,
        next_change: 0.0,
        burst: 0.0,
    };
}

struct Tracer {
    id: u16,
    col: u32,
    /// Float row coordinate of the head.
    head: f32,
    /// Last integer row the head has passed (may be negative while entering).
    last_row: i32,
    speed: f32,
    trail_len: f32,
    negative: bool,
    bright: f32,
    depth: f32,
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn glyph(&mut self) -> u8 {
        (self.next_u64() % GLYPH_COUNT as u64) as u8
    }
}

pub struct Sim {
    cells: Vec<Cell>,
    tracers: Vec<Tracer>,
    col_timers: Vec<f32>,
    rng: Rng,
    tracer_counter: u64,
    splash_timer: f32,
    burst_timer: f32,
    lightning_timer: f32,
    /// Whole-screen lightning flash strength, decays to 0.
    flash: f32,
    pub time: f32,
    pub cols: u32,
    pub rows: u32,
    pub body: Vec<Instance>,
    pub glow: Vec<Instance>,
    pub bloom: Vec<Instance>,
}

impl Sim {
    /// Create a sim with its own random stream; `salt` keeps per-monitor sims independent.
    pub fn new_seeded(s: &Settings, salt: u64) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678)
            ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let burst_timer = if s.burst_interval > 0.001 {
            (s.burst_interval * 0.4) * (0.3 + (seed & 0xffff) as f32 / 65536.0)
        } else {
            0.0
        };
        let lightning_timer = if s.lightning_interval > 0.001 {
            (s.lightning_interval * 0.4) * (0.3 + ((seed >> 16) & 0xffff) as f32 / 65536.0)
        } else {
            0.0
        };
        let mut sim = Sim {
            cells: Vec::new(),
            tracers: Vec::new(),
            col_timers: Vec::new(),
            rng: Rng::new(seed),
            tracer_counter: 0,
            splash_timer: 3.0,
            burst_timer,
            lightning_timer,
            flash: 0.0,
            time: 0.0,
            cols: 0,
            rows: s.rows,
            body: Vec::new(),
            glow: Vec::new(),
            bloom: Vec::new(),
        };
        sim.resize(s);
        sim.build_instances(s);
        sim
    }

    pub fn resize(&mut self, s: &Settings) {
        if self.cols != s.columns || self.rows != s.rows {
            self.cols = s.columns;
            self.rows = s.rows;
            self.cells = vec![Cell::EMPTY; self.cols as usize * self.rows as usize];
            self.tracers.clear();
            self.col_timers = vec![0.0; self.cols as usize];
            for t in self.col_timers.iter_mut() {
                *t = self.rng.f32() * s.column_interval * 1.5;
            }
            let cap = self.cells.len();
            self.body.reserve(cap);
            self.glow.reserve(cap);
            self.bloom.reserve(cap);
            // Build a fully developed screen before the next frame is shown: long enough for
            // tracers to cross the whole grid and for their trails to form.
            let warm_secs = (s.rows as f32 / s.speed.max(0.5)) + (s.len_max as f32 / s.speed.max(0.5)) + 1.0;
            let steps = ((warm_secs * 90.0) as usize).min(2400);
            let dt = 1.0 / 90.0;
            for _ in 0..steps {
                self.step(dt, s, true);
            }
        }
    }

    fn next_tracer_id(&mut self) -> u16 {
        // Keep ids well below NO_HEAD (0xffff).
        self.tracer_counter = (self.tracer_counter + 1) % 60000;
        (self.tracer_counter as u16) + 1
    }

    fn spawn_tracer(&mut self, col: u32, head: f32, s: &Settings) {
        let negative = s.negative_every > 0 && (self.tracer_counter % s.negative_every as u64) == 0;
        let r = self.rng.f32();
        let trail_len = s.len_min as f32 + (s.len_max - s.len_min) as f32 * r.powf(1.15);
        // Tracers belong to one of `depth_layers` discrete planes (far .. near) with a little
        // jitter inside the plane so layered glyphs don't share an identical look.
        let layers = s.depth_layers.clamp(1, 8);
        let plane = (self.rng.f32() * layers as f32).floor() as u32;
        let plane = plane.min(layers - 1);
        let jitter = (self.rng.f32() - 0.5) * 0.24;
        let depth = ((plane as f32 + 0.5 + jitter) / layers as f32).clamp(0.0, 1.0);
        // Far planes drift slower (parallax), near planes faster.
        let depth_speed = if s.depth_strength > 0.001 {
            0.42 + 0.58 * depth
        } else {
            1.0
        };
        let speed = s.speed
            * depth_speed
            * (1.0 + (self.rng.f32() * 2.0 - 1.0) * s.speed_variability);
        let bright = 1.0 + (self.rng.f32() * 2.0 - 1.0) * s.brightness_variability;
        let id = self.next_tracer_id();
        self.tracers.push(Tracer {
            id,
            col,
            head,
            last_row: head.floor() as i32,
            speed: speed.max(0.4),
            trail_len: trail_len.max(2.0),
            negative,
            bright: bright.clamp(0.2, 1.5),
            depth,
        });
    }

    pub fn update(&mut self, dt: f32, s: &Settings) {
        let dt = dt.clamp(0.0, 0.1);
        if s.columns != self.cols || s.rows != self.rows {
            self.resize(s);
        }
        self.step(dt, s, true);
        self.build_instances(s);
    }

    fn step(&mut self, dt: f32, s: &Settings, spawn: bool) {
        self.time += dt;

        if spawn {
            // Per-column release timers.
            let per_col_max = 2usize;
            for col in 0..self.cols {
                self.col_timers[col as usize] -= dt;
                if self.col_timers[col as usize] <= 0.0 {
                    self.col_timers[col as usize] = s.column_interval * (0.5 + self.rng.f32() * 1.4);
                    let active = self.tracers.iter().filter(|t| t.col == col).count();
                    if active < per_col_max {
                        let head = -1.0 - self.rng.f32() * 1.5;
                        self.spawn_tracer(col, head, s);
                    }
                }
            }
            // Occasional splash: several columns release at once.
            self.splash_timer -= dt;
            if self.splash_timer <= 0.0 {
                self.splash_timer = 7.0 + self.rng.f32() * 12.0;
                let k = 3 + (self.rng.next_u64() % 6) as u32;
                for _ in 0..k {
                    let col = (self.rng.next_u64() % self.cols as u64) as u32;
                    let active = self.tracers.iter().filter(|t| t.col == col).count();
                    if active < per_col_max {
                        let head = -1.0 - self.rng.f32() * 1.5;
                        self.spawn_tracer(col, head, s);
                    }
                }
            }
        }

        // Optional events: glyph bursts and lightning flashes (off by default).
        if spawn {
            if s.burst_interval > 0.001 {
                self.burst_timer -= dt;
                if self.burst_timer <= 0.0 {
                    self.burst_timer = (s.burst_interval * (0.6 + self.rng.f32() * 0.8)).max(0.5);
                    self.spawn_burst(s);
                }
            }
            if s.lightning_interval > 0.001 {
                self.lightning_timer -= dt;
                if self.lightning_timer <= 0.0 {
                    self.lightning_timer = (s.lightning_interval * (0.6 + self.rng.f32() * 0.8)).max(0.5);
                    self.flash = 1.0;
                }
            }
        }
        if self.flash > 0.0 {
            self.flash = (self.flash - dt * 3.6).max(0.0);
        }

        // Fade printed glyphs in place and rotate rotator glyphs.
        let time = self.time;
        let gcount = GLYPH_COUNT as u64;
        let rng = &mut self.rng;
        for c in self.cells.iter_mut() {
            if c.ch != EMPTY {
                if c.intensity > 0.0 {
                    c.intensity -= c.decay * dt;
                    if c.intensity <= 0.0 {
                        c.intensity = 0.0;
                        c.ch = EMPTY;
                        c.head = NO_HEAD;
                        c.rotator = false;
                        continue;
                    }
                    if c.rotator && time >= c.next_change {
                        c.ch = (rng.next_u64() % gcount) as u8;
                        c.next_change = time + 0.05 + rng.f32() * 0.35;
                    }
                    if c.burst > 0.0 {
                        c.burst = (c.burst - dt * 2.6).max(0.0);
                    }
                }
            }
        }

        // Advance heads; each new row the head enters gets a freshly printed glyph.
        let cols = self.cols as usize;
        let rows = self.rows as i32;
        let mut tracers = std::mem::take(&mut self.tracers);
        for t in tracers.iter_mut() {
            t.head += t.speed * dt;
            let new_row = t.head.floor() as i32;
            while t.last_row < new_row {
                // Hand off the old head cell (it stays put and keeps fading).
                let prev = t.last_row;
                if prev >= 0 && prev < rows {
                    let i = prev as usize * cols + t.col as usize;
                    if self.cells[i].head == t.id {
                        self.cells[i].head = NO_HEAD;
                    }
                }
                t.last_row += 1;
                let r = t.last_row;
                if r >= 0 && r < rows {
                    let i = r as usize * cols + t.col as usize;
                    if self.rng.f32() < s.density || r == 0 {
                        let ch = self.rng.glyph();
                        let rotator = self.rng.f32() < s.rotator_percent / 100.0;
                        let decay = t.speed / t.trail_len;
                        self.cells[i] = Cell {
                            ch,
                            intensity: 1.0,
                            decay,
                            bright: t.bright,
                            depth: t.depth,
                            head: t.id,
                            negative: t.negative,
                            rotator,
                            next_change: self.time + self.rng.f32() * 0.4,
                            burst: 0.0,
                        };
                    }
                }
            }
        }
        tracers.retain(|t| t.last_row < rows);
        self.tracers = tracers;
    }

    /// A localised patch of freshly printed, bright glyphs that flashes and fades (burst event).
    fn spawn_burst(&mut self, _s: &Settings) {
        let cols = self.cols as i32;
        let rows = self.rows as i32;
        if cols < 4 || rows < 4 {
            return;
        }
        let cx = (self.rng.f32() * cols as f32).floor() as i32;
        let cy = (self.rng.f32() * rows as f32).floor() as i32;
        let rx = 3.0 + self.rng.f32() * 5.0;
        let ry = 4.0 + self.rng.f32() * 8.0;
        let x0 = (cx - rx as i32).max(0);
        let x1 = (cx + rx as i32).min(cols - 1);
        let y0 = (cy - ry as i32).max(0);
        let y1 = (cy + ry as i32).min(rows - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = (x - cx) as f32 / rx;
                let dy = (y - cy) as f32 / ry;
                let d2 = dx * dx + dy * dy;
                if d2 <= 1.0 {
                    let falloff = 1.0 - 0.65 * d2;
                    let i = y as usize * cols as usize + x as usize;
                    let ch = self.rng.glyph();
                    let rotator = self.rng.f32() < 0.25;
                    let decay = 1.6 + self.rng.f32() * 0.8;
                    let bright = 1.15 + 0.25 * falloff;
                    let depth = 0.85 + 0.15 * falloff;
                    let next_change = self.time + self.rng.f32() * 0.25;
                    self.cells[i] = Cell {
                        ch,
                        intensity: 0.75 + 0.25 * falloff,
                        decay,
                        bright,
                        depth,
                        head: NO_HEAD,
                        negative: false,
                        rotator,
                        next_change,
                        burst: falloff.min(1.0),
                    };
                }
            }
        }
    }

    fn build_instances(&mut self, s: &Settings) {
        self.body.clear();
        self.glow.clear();
        self.bloom.clear();
        let cols = self.cols as usize;
        let rows = self.rows as i32;
        let fb = s.fade_bottom as i32;
        let base = s.base_color;
        let accent = s.accent_color;
        let glow_on = s.glow_strength > 0.001;
        let bloom_on = s.bloom_strength > 0.001;
        let glow_spread = s.glow_expand.clamp(1.0, 1.95);
        let bloom_spread = s.glow_expand.clamp(1.0, 1.97);
        let fl = self.flash.clamp(0.0, 1.0);
        let flash_k = fl * 0.25;

        for (i, c) in self.cells.iter().enumerate() {
            if c.ch == EMPTY || c.intensity <= 0.02 {
                continue;
            }
            let row = (i / cols) as i32;
            let col = (i % cols) as u32;
            let is_head = c.head != NO_HEAD;
            let ds = s.depth_strength;
            let d = if ds > 0.001 { c.depth } else { 1.0 };
            let far = (1.0 - d) * ds;
            // Depth cues: far planes are dimmer, smaller, blurrier and cooler; near planes are
            // fuller, crisper and slightly oversized (spread > 1 overlaps neighbouring cells so
            // the near planes visibly sit in front of the others).
            let depth_dim = 1.0 - 0.55 * far;
            let depth_size = 1.20 - 0.58 * far;
            let depth_blur = 0.90 * far;
            let mut inten = c.intensity.min(1.0);
            if fb > 0 {
                let from_bottom = (rows - 1 - row) as f32;
                if from_bottom < fb as f32 {
                    inten *= (from_bottom + 0.5) / fb as f32;
                    if inten <= 0.02 {
                        continue;
                    }
                }
            }
            let body_a = inten.powf(0.85);
            let mut rgb = if is_head {
                accent
            } else if c.negative {
                [base[0] * c.bright * 0.5, base[1] * c.bright * 0.5, base[2] * c.bright * 0.5]
            } else {
                [base[0] * c.bright, base[1] * c.bright, base[2] * c.bright]
            };
            // Far planes drift cooler (less red, a little more blue) like atmospheric haze.
            if !is_head && far > 0.0 {
                rgb[0] *= 1.0 - 0.46 * far;
                rgb[1] *= 1.0 - 0.10 * far;
                rgb[2] *= 1.0 + 0.38 * far;
            }
            // Burst cells glow in the accent colour; a lightning flash lifts colours toward white.
            let burst = c.burst.clamp(0.0, 1.0);
            if burst > 0.001 {
                let k = (burst * 0.9).min(1.0);
                for ch in 0..3 {
                    rgb[ch] += (accent[ch] - rgb[ch]) * k;
                }
            }
            if flash_k > 0.0 {
                for ch in rgb.iter_mut() {
                    *ch += (1.0 - *ch) * flash_k;
                }
            }
            let lod = (s.char_blur + depth_blur + (1.0 - inten).powi(2) * s.trail_blur).clamp(0.0, 2.6);
            let body_dim = if is_head { 1.0 - 0.35 * far } else { depth_dim };

            self.body.push(Instance {
                pos: [col as f32, row as f32],
                glyph: c.ch as u32,
                rgb,
                alpha: (body_a * body_dim + fl * 0.18).clamp(0.0, 1.0),
                spread: depth_size,
                lod,
            });

            if glow_on && (is_head || inten > 0.15 || burst > 0.05) {
                let g = if is_head {
                    1.0
                } else {
                    inten * inten * inten
                };
                // Near planes carry a stronger, wider halo; far planes a faint soft one.
                let depth_glow = 0.28 + 1.0 * d;
                let ga = (g * s.glow_strength * depth_glow * (1.0 + fl * 1.2)
                    + burst * s.glow_strength * 0.9)
                    .clamp(0.0, 1.6);
                if ga > 0.03 {
                    self.glow.push(Instance {
                        pos: [col as f32, row as f32],
                        glyph: c.ch as u32,
                        rgb,
                        alpha: ga,
                        spread: glow_spread * (0.72 + 0.28 * d),
                        lod: (s.char_blur + depth_blur + 1.00).clamp(0.0, 2.8),
                    });
                }
            }
            if bloom_on && (is_head || inten > 0.42 || burst > 0.05) {
                let b = if is_head { 1.0 } else { inten * inten };
                let depth_bloom = 0.25 + 0.95 * d;
                let ba = (b * s.bloom_strength * depth_bloom * (1.0 + fl * 0.8)
                    + burst * s.bloom_strength * 0.8)
                    .clamp(0.0, 1.6);
                if ba > 0.03 {
                    self.bloom.push(Instance {
                        pos: [col as f32, row as f32],
                        glyph: c.ch as u32,
                        rgb,
                        alpha: ba,
                        spread: bloom_spread * (0.72 + 0.28 * d),
                        lod: (s.char_blur + depth_blur + 1.80).clamp(0.0, 3.4),
                    });
                }
                if is_head {
                    // Two extra soft halo quads per tracer head only (never per glyph), so the
                    // fill cost stays negligible: a mid halo and a very wide atmospheric one.
                    let dk = 0.55 + 0.45 * d;
                    self.bloom.push(Instance {
                        pos: [col as f32, row as f32],
                        glyph: c.ch as u32,
                        rgb: accent,
                        alpha: (s.bloom_strength * 0.95 * dk).clamp(0.0, 1.8),
                        spread: (s.glow_expand * 1.45).clamp(1.0, 3.0),
                        lod: (s.char_blur + 2.70).clamp(0.0, 3.2),
                    });
                    self.bloom.push(Instance {
                        pos: [col as f32, row as f32],
                        glyph: c.ch as u32,
                        rgb: accent,
                        alpha: (s.bloom_strength * 0.70 * dk).clamp(0.0, 1.6),
                        spread: 3.60,
                        lod: 4.20,
                    });
                }
            }
        }
    }
}
