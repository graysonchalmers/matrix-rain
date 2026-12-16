#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod render;
mod settings;
mod sim;

use eframe::egui;
use settings::Settings;
use sim::Sim;
use std::time::{Duration, Instant};

/// House build stamp: `v<version> <emoji> <CODEWORD> · <shortSha> · <date>` (see build.rs and
/// `_agent-commons/reference/build-stamp-standard.md`). Baked in at build time.
const STAMP: &str = env!("MATRIXRAIN_STAMP");

/// Diagnostic logging: stderr, or a file when `MATRIXRAIN_LOG` names one (the release build is a
/// GUI-subsystem binary, so a console-less launch has no stderr).
fn log_line(msg: &str) {
    if let Ok(path) = std::env::var("MATRIXRAIN_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            use std::io::Write;
            let _ = writeln!(f, "{msg}");
        }
    } else {
        eprintln!("{msg}");
    }
}

#[derive(Clone, Debug)]
enum Mode {
    Saver,
    Config,
    Preview { parent: Option<isize> },
    Shot { path: String, secs: f32 },
    Frames { dir: String, count: u32, interval: Duration, warmup: f32 },
}

/// One monitor's physical-pixel rect on the virtual desktop.
#[derive(Clone, Copy, Debug, Default)]
struct Mon {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    primary: bool,
}

/// Per-window simulation and input state. In `/s` mode there is one per monitor: each monitor
/// runs its own simulation, random stream and timers (independent clocks).
struct MonState {
    sim: Sim,
    last: Instant,
    ptr_base: Option<egui::Pos2>,
    /// Physical screen cursor position when the saver settled (Windows: real GetCursorPos).
    cursor_base: Option<(i32, i32)>,
    settle_done: bool,
    #[cfg(windows)]
    hwnd: Option<isize>,
    enforce_count: u32,
    /// True once the DWM accent border / rounded corners have been switched off for this window.
    dwm_done: bool,
}

struct App {
    mode: Mode,
    settings: Settings,
    mons: Vec<Mon>,
    states: Vec<MonState>,
    system_scale: f32,
    start: Instant,
    frames: u64,
    total_frames: u64,
    fps_last: Instant,
    fps_now: f32,
    shot_sent: bool,
    saved_status: Option<String>,
    gif_pending: bool,
    gif_count: u32,
    gif_next: Option<Instant>,
    #[cfg(windows)]
    hwnd: Option<isize>,
    #[cfg(windows)]
    preview_embedded: bool,
    fps_log: bool,
    fps_log_last: Instant,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mode: Mode,
        settings: Settings,
        mons: Vec<Mon>,
        system_scale: f32,
    ) -> Self {
        #[cfg(windows)]
        let hwnd: Option<isize> = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            cc.window_handle().ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
        };
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            let res = render::create_resources(&rs.device, &rs.queue, rs.target_format);
            rs.renderer.write().callback_resources.insert(res);
        }
        let now = Instant::now();
        let is_saver = matches!(&mode, Mode::Saver);
        let state_count = if is_saver { mons.len().max(1) } else { 1 };
        let mut states = Vec::with_capacity(state_count);
        for i in 0..state_count {
            let sim = Sim::new_seeded(&settings, i as u64 + 1);
            states.push(MonState {
                sim,
                last: now,
                ptr_base: None,
                cursor_base: None,
                settle_done: false,
                #[cfg(windows)]
                hwnd: if i == 0 { hwnd } else { None },
                enforce_count: 0,
                dwm_done: false,
            });
        }
        #[cfg(windows)]
        let preview_parent = match &mode {
            Mode::Preview { parent } => *parent,
            _ => None,
        };
        // In the Control Panel preview the parent dialog can close (and destroy our child window)
        // without us getting another frame: watch the parent and exit with it.
        #[cfg(windows)]
        if let Some(p) = preview_parent {
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(120));
                if !is_window_alive(p) {
                    std::process::exit(0);
                }
            });
        }
        App {
            mode,
            settings,
            mons,
            states,
            system_scale,
            start: now,
            frames: 0,
            total_frames: 0,
            fps_last: now,
            fps_now: 0.0,
            shot_sent: false,
            saved_status: None,
            gif_pending: false,
            gif_count: 0,
            gif_next: None,
            #[cfg(windows)]
            hwnd,
            #[cfg(windows)]
            preview_embedded: false,
            fps_log: std::env::var("MATRIXRAIN_FPS").is_ok(),
            fps_log_last: now,
        }
    }

    /// Simulation grid for this window: columns follow the window aspect for the saver, while
    /// the Control Panel preview box gets a fixed cell size so glyphs stay legible when tiny.
    fn effective_settings(&self, idx: usize, rect: egui::Rect, ppp: f32) -> Settings {
        let mut eff = self.settings.clone();
        match &self.mode {
            Mode::Preview { .. } => {
                let wpx = rect.width() * ppp;
                let hpx = rect.height() * ppp;
                eff.columns = ((wpx / 8.0).round() as i32).clamp(12, 400) as u32;
                eff.rows = ((hpx / 8.0).round() as i32).clamp(8, 260) as u32;
                eff.fade_bottom = eff.fade_bottom.min(eff.rows / 4);
            }
            _ => {
                // Columns are defined for a 16:10 reference window (2880x1800 primary, matching
                // the original 218x112 preset); scale them so glyph cells keep their shape.
                let aspect = rect.width() / rect.height().max(1.0);
                eff.columns = ((self.settings.columns as f32) * (aspect / 1.6))
                    .round()
                    .clamp(8.0, 1600.0) as u32;
                let _ = idx;
            }
        }
        eff.sanitize();
        eff
    }

    /// Advance and paint one monitor's simulation into `ui` (the current viewport).
    fn draw_monitor(&mut self, ui: &mut egui::Ui, idx: usize) {
        let now = Instant::now();
        let rect = ui.max_rect();
        let ppp = ui.ctx().pixels_per_point();
        let eff = self.effective_settings(idx, rect, ppp);

        {
            let st = &mut self.states[idx];
            let dt = now.duration_since(st.last).as_secs_f32();
            st.last = now;
            st.sim.update(dt, &eff);
        }

        if idx == 0 {
            self.frames += 1;
            self.total_frames += 1;
            let fps_elapsed = now.duration_since(self.fps_last).as_secs_f32();
            if fps_elapsed >= 0.5 {
                self.fps_now = self.frames as f32 / fps_elapsed;
                self.frames = 0;
                self.fps_last = now;
            }
            if self.fps_log && now.duration_since(self.fps_log_last).as_secs_f32() >= 1.5 {
                self.fps_log_last = now;
                let sim = &self.states[0].sim;
                log_line(&format!(
                    "fps={:.1} grid={}x{} body={} glow={} bloom={} sims={}",
                    self.fps_now,
                    sim.cols,
                    sim.rows,
                    sim.body.len(),
                    sim.glow.len(),
                    sim.bloom.len(),
                    self.states.len()
                ));
            }
        }

        // Take this monitor's instance lists into the paint callback.
        let (cb, cols, rows) = {
            let st = &mut self.states[idx];
            (
                render::PaintCb {
                    body: std::mem::take(&mut st.sim.body),
                    glow: std::mem::take(&mut st.sim.glow),
                    bloom: std::mem::take(&mut st.sim.bloom),
                    cols: st.sim.cols,
                    rows: st.sim.rows,
                },
                st.sim.cols,
                st.sim.rows,
            )
        };
        let _ = (cols, rows);
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, cb));

        if idx == 0 && self.settings.show_fps {
            ui.painter().text(
                rect.left_top() + egui::vec2(12.0, 8.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0} fps", self.fps_now),
                egui::FontId::monospace(18.0),
                egui::Color32::from_rgb(180, 255, 190),
            );
            ui.painter().text(
                rect.left_top() + egui::vec2(12.0, 30.0),
                egui::Align2::LEFT_TOP,
                STAMP,
                egui::FontId::monospace(14.0),
                egui::Color32::from_rgb(120, 190, 130),
            );
        }

        // Saver input handling for this viewport.
        if matches!(&self.mode, Mode::Saver) {
            let ctx = ui.ctx().clone();
            ctx.set_cursor_icon(egui::CursorIcon::None);
            let elapsed = now.duration_since(self.start).as_secs_f32();
            if elapsed > 1.0 {
                let cur = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
                let st = &mut self.states[idx];
                if !st.settle_done {
                    st.settle_done = true;
                    st.ptr_base = cur;
                    #[cfg(windows)]
                    {
                        st.cursor_base = cursor_pos();
                    }
                }
                let mut exit = false;
                let mut why = String::new();
                ctx.input(|i| {
                    for e in &i.events {
                        match e {
                            // Key presses and clicks end the saver; pointer *movement* is checked
                            // against the real OS cursor below (winit emits synthetic moves when
                            // the saver windows are created / restyled).
                            egui::Event::Key { .. } | egui::Event::PointerButton { .. } => {
                                exit = true;
                                why = format!("{e:?}");
                            }
                            _ => {}
                        }
                    }
                });
                #[cfg(windows)]
                if !exit {
                    if let (Some(b), Some(c)) = (st.cursor_base, cursor_pos()) {
                        let dx = (c.0 - b.0) as f32;
                        let dy = (c.1 - b.1) as f32;
                        if (dx * dx + dy * dy).sqrt() > 4.0 {
                            exit = true;
                            why = format!("cursor {b:?} -> {c:?}");
                        }
                    }
                }
                #[cfg(not(windows))]
                if !exit {
                    if let (Some(b), Some(c)) = (st.ptr_base, cur) {
                        if b.distance(c) > 4.0 {
                            exit = true;
                            why = format!("pointer move {b:?} -> {c:?}");
                        }
                    }
                }
                if exit {
                    log_line(&format!("exit viewport={idx} elapsed={elapsed:.2} why={why}"));
                    // Any input on any monitor ends the whole saver.
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            }
        }
    }

    #[cfg(windows)]
    fn enforce_monitor_rect(&mut self, idx: usize, title: Option<&str>) {
        let m = self.mons[idx];
        if idx > 0 && self.states[idx].hwnd.is_none() {
            if let Some(t) = title {
                self.states[idx].hwnd = find_window_by_title(t);
            }
        }
        let hwnd = self.states[idx].hwnd;
        strip_dwm_chrome(hwnd, &mut self.states[idx].dwm_done);
        // Windows 11's DWM reserves a 1 px top inset even on a borderless WS_POPUP window
        // (ClientToScreen(0,0) lands at rect.top + 1), which left a 1 px uncovered line along the
        // top of each monitor. Place the window 1 px higher and 1 px taller so the client area
        // covers the monitor edge to edge.
        let target = [m.x, m.y - 1, m.w, m.h + 1];
        enforce_rect(hwnd, Some(target), &mut self.states[idx].enforce_count);
    }

    fn run_saver(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let now = Instant::now();
        let is_saver_multi = matches!(&self.mode, Mode::Saver) && self.mons.len() > 1;

        // Root monitor (index 0).
        self.draw_monitor(ui, 0);
        #[cfg(windows)]
        if matches!(&self.mode, Mode::Saver) {
            let elapsed = now.duration_since(self.start).as_secs_f32();
            if elapsed > 0.1 {
                self.enforce_monitor_rect(0, None);
            }
        }

        // Every other monitor gets its own always-on-top window and its own simulation.
        if is_saver_multi {
            let n = self.mons.len();
            let scale = self.system_scale.max(0.25);
            for idx in 1..n {
                let m = self.mons[idx];
                let title = format!("Matrix Rain Monitor {idx}");
                let builder = egui::ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_position([m.x as f32 / scale, m.y as f32 / scale])
                    .with_inner_size([m.w as f32 / scale, m.h as f32 / scale])
                    .with_decorations(false)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_clamp_size_to_monitor_size(false)
                    .with_active(false);
                let vp_id = egui::ViewportId::from_hash_of(("matrix_rain_monitor", idx));
                let ctx2 = ctx.clone();
                ctx2.show_viewport_immediate(vp_id, builder, |vui, _class| {
                    self.draw_monitor(vui, idx);
                    #[cfg(windows)]
                    {
                        let elapsed = Instant::now().duration_since(self.start).as_secs_f32();
                        if elapsed > 0.1 {
                            self.enforce_monitor_rect(idx, Some(&title));
                        }
                    }
                });
            }
        }

        // Control Panel preview embedding: reparent into the caller's window and follow its size.
        #[cfg(windows)]
        if let Mode::Preview { parent } = self.mode {
            if let Some(p) = parent {
                if let Some(h) = self.hwnd {
                    if !self.preview_embedded {
                        embed_preview(h, p);
                        self.preview_embedded = true;
                    }
                    if !fit_preview(h, p) {
                        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                    }
                }
            }
        }

        match self.mode.clone() {
            Mode::Shot { path, secs } => {
                let elapsed = now.duration_since(self.start).as_secs_f32();
                if !self.shot_sent && elapsed >= secs {
                    self.shot_sent = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                }
                let shot: Option<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(image) = shot {
                    let w = image.width() as u32;
                    let h = image.height() as u32;
                    let mut bytes = Vec::with_capacity(w as usize * h as usize * 4);
                    for px in &image.pixels {
                        bytes.extend_from_slice(&px.to_array());
                    }
                    match image::save_buffer(&path, &bytes, w, h, image::ExtendedColorType::Rgba8) {
                        Ok(_) => println!("SHOT_OK {path} {w}x{h}"),
                        Err(e) => println!("SHOT_ERR {e}"),
                    }
                    println!(
                        "STATS grid={}x{} avg_fps={:.1} frames={} blur={:.2} glow={:.2}",
                        self.settings.columns,
                        self.settings.rows,
                        self.total_frames as f32 / elapsed.max(0.001),
                        self.total_frames,
                        self.settings.char_blur,
                        self.settings.glow_strength
                    );
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Mode::Frames { dir, count, interval, warmup } => {
                let elapsed = now.duration_since(self.start).as_secs_f32();
                if elapsed < warmup {
                    ctx.request_repaint();
                    return;
                }
                if !self.gif_pending && self.gif_count < count {
                    let due = match self.gif_next {
                        Some(t) => now >= t,
                        None => true,
                    };
                    if due {
                        self.gif_pending = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                    }
                }
                let shot: Option<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(image) = shot {
                    let idx = self.gif_count;
                    let w = image.width() as u32;
                    let h = image.height() as u32;
                    let mut bytes = Vec::with_capacity(w as usize * h as usize * 4);
                    for px in &image.pixels {
                        bytes.extend_from_slice(&px.to_array());
                    }
                    let path = format!("{dir}/frame_{idx:04}.png");
                    match image::save_buffer(&path, &bytes, w, h, image::ExtendedColorType::Rgba8) {
                        Ok(_) => {}
                        Err(e) => println!("FRAME_ERR {e}"),
                    }
                    self.gif_count += 1;
                    self.gif_pending = false;
                    self.gif_next = Some(Instant::now() + interval);
                    if self.gif_count >= count {
                        println!("FRAMES_OK {dir} count={count} size={w}x{h}");
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn run_config(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        egui::Window::new(format!("Matrix Rain settings · v{}", env!("CARGO_PKG_VERSION")))
            .default_pos([30.0, 30.0])
            .default_width(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(egui::RichText::new(format!("MatrixRain {STAMP}")).strong());
                    ui.separator();
                    ui.heading("Grid & speed");
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.speed, 1.0..=40.0).text("Speed (rows/s)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.columns, 20..=320).text("Columns"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.rows, 12..=220).text("Rows"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.column_interval, 0.2..=30.0).text("Release interval per column (s)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.density, 0.15..=1.0).text("Print density"))
                        .changed();

                    ui.separator();
                    ui.heading("Tracers & trails");
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.len_min, 4..=120).text("Shortest trail (rows)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.len_max, 8..=250).text("Longest trail (rows)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.rotator_percent, 0.0..=30.0).text("Rotating glyphs (%)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.speed_variability, 0.0..=0.8).text("Speed variance"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.brightness_variability, 0.0..=0.5).text("Brightness variance"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.negative_every, 0..=16).text("Negative tracer every N (0 = off)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.fade_bottom, 0..=24).text("Fade rows at bottom"))
                        .changed();

                    ui.separator();
                    ui.heading("Blur & glow");
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.char_blur, 0.0..=1.0).text("Character blur"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.trail_blur, 0.0..=1.0).text("Fading trail blur"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.glow_strength, 0.0..=2.0).text("Glow strength"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.glow_expand, 1.0..=2.0).text("Glow spread"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.bloom_strength, 0.0..=1.5).text("Wide bloom strength"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.depth_strength, 0.0..=1.0).text("Depth layering"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.depth_layers, 1..=8).text("Depth levels (planes)"))
                        .changed();

                    ui.separator();
                    ui.heading("Events (off by default)");
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.burst_interval, 0.0..=120.0).text("Glyph burst every N s (0 = off)"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.lightning_interval, 0.0..=120.0).text("Lightning flash every N s (0 = off)"))
                        .changed();

                    ui.separator();
                    ui.heading("Colours & overlay");
                    ui.horizontal(|ui| {
                        ui.label("Base colour");
                        changed |= ui.color_edit_button_rgb(&mut self.settings.base_color).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Head / glow colour");
                        changed |= ui.color_edit_button_rgb(&mut self.settings.accent_color).changed();
                    });
                    changed |= ui.checkbox(&mut self.settings.show_fps, "Show fps counter").changed();

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            self.settings.sanitize();
                            match settings::save(&self.settings) {
                                Ok(p) => self.saved_status = Some(format!("Saved {}", p.display())),
                                Err(e) => self.saved_status = Some(format!("Save failed: {e}")),
                            }
                        }
                        if ui.button("Reset to defaults").clicked() {
                            let show_fps = self.settings.show_fps;
                            self.settings = Settings::default();
                            self.settings.show_fps = show_fps;
                            self.saved_status = Some("Reset to defaults (press Save to keep)".into());
                            changed = true;
                        }
                        if ui.button("Reload from file").clicked() {
                            self.settings = settings::load();
                            changed = true;
                        }
                    });
                    if let Some(st) = &self.saved_status {
                        ui.label(st);
                    }
                    ui.label(format!("File: {}", settings::settings_path().display()));
                    ui.label(egui::RichText::new(format!("Build: {STAMP}")).weak().small());
                });
            });
        if changed {
            self.settings.sanitize();
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.mode {
            Mode::Config => self.run_config(&ctx),
            _ => self.run_saver(&ctx, ui),
        }
    }
}

struct Args {
    mode: Mode,
    width: f32,
    height: f32,
}

/// Parse the parent HWND out of `/p 1234`, `/p:1234`, `/p1234` or `/c:1234`.
fn parse_hwnd_arg(first: &str, raw: &[String]) -> Option<isize> {
    let rest = first
        .get(2..)
        .map(|s| s.trim_start_matches([':', ' ']))
        .unwrap_or("");
    let text = if rest.is_empty() {
        raw.get(1).map(|s| s.as_str()).unwrap_or("").trim_start_matches(':')
    } else {
        rest
    };
    text.trim().parse::<isize>().ok().filter(|h| *h != 0)
}

fn parse_args() -> Args {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut args = Args {
        mode: Mode::Config,
        width: 1600.0,
        height: 900.0,
    };
    let lower: Vec<String> = raw.iter().map(|a| a.to_ascii_lowercase()).collect();

    let first = lower.first().map(|s| s.as_str()).unwrap_or("");
    if first.starts_with("/s") || first == "--saver" || first == "-s" {
        args.mode = Mode::Saver;
    } else if first.starts_with("/p") || first == "--preview" || first == "-p" {
        let parent = if first == "--preview" || first == "-p" {
            raw.get(1).and_then(|s| s.parse::<isize>().ok()).filter(|h| *h != 0)
        } else {
            parse_hwnd_arg(first, &raw)
        };
        args.mode = Mode::Preview { parent };
    } else if first.starts_with("/c") || first == "--config" || first == "-c" {
        args.mode = Mode::Config;
    } else if first == "--shot" && raw.len() >= 2 {
        args.mode = Mode::Shot { path: raw[1].clone(), secs: 3.0 };
    } else if first == "--frames" && raw.len() >= 2 {
        args.mode = Mode::Frames {
            dir: raw[1].clone(),
            count: 24,
            interval: Duration::from_millis(80),
            warmup: 1.0,
        };
    }

    let mut i = 0;
    while i < raw.len() {
        match lower[i].as_str() {
            "--w" if i + 1 < raw.len() => {
                args.width = raw[i + 1].parse().unwrap_or(args.width);
                i += 1;
            }
            "--h" if i + 1 < raw.len() => {
                args.height = raw[i + 1].parse().unwrap_or(args.height);
                i += 1;
            }
            "--secs" if i + 1 < raw.len() => {
                let secs: f32 = raw[i + 1].parse().unwrap_or(3.0);
                match &mut args.mode {
                    Mode::Shot { secs: s, .. } => *s = secs,
                    Mode::Frames { warmup, .. } => *warmup = secs,
                    _ => {}
                }
                i += 1;
            }
            "--count" if i + 1 < raw.len() => {
                if let Mode::Frames { count, .. } = &mut args.mode {
                    *count = raw[i + 1].parse().unwrap_or(*count);
                }
                i += 1;
            }
            "--interval-ms" if i + 1 < raw.len() => {
                if let Mode::Frames { interval, .. } = &mut args.mode {
                    *interval = Duration::from_millis(raw[i + 1].parse().unwrap_or(80));
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    args
}

/// Virtual desktop rect in points across every monitor, plus the system DPI scale.
#[cfg(windows)]
fn desktop_metrics() -> (f32, f32, f32, f32, f32) {
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem() as f32;
        let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32;
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32;
        (x / scale, y / scale, w / scale, h / scale, scale)
    }
}

#[cfg(not(windows))]
fn desktop_metrics() -> (f32, f32, f32, f32, f32) {
    (0.0, 0.0, 1920.0, 1080.0, 1.0)
}

/// Virtual desktop rect in physical pixels (all monitors).
#[cfg(windows)]
fn desktop_rect_physical() -> [i32; 4] {
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        [
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ]
    }
}

#[cfg(not(windows))]
fn desktop_rect_physical() -> [i32; 4] {
    [0, 0, 1920, 1080]
}

/// Every monitor's physical-pixel rect, primary first, then left to right.
#[cfg(windows)]
fn enumerate_monitors() -> Vec<Mon> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MONITORINFO};
    const MONITORINFOF_PRIMARY: u32 = 1;
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    unsafe extern "system" fn collect(
        hmon: *mut core::ffi::c_void,
        _hdc: *mut core::ffi::c_void,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let list = &mut *(data as *mut Vec<Mon>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            dwFlags: 0,
        };
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            list.push(Mon {
                x: mi.rcMonitor.left,
                y: mi.rcMonitor.top,
                w: mi.rcMonitor.right - mi.rcMonitor.left,
                h: mi.rcMonitor.bottom - mi.rcMonitor.top,
                primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        1
    }

    let mut list: Vec<Mon> = Vec::new();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let cb: unsafe extern "system" fn(*mut core::ffi::c_void, *mut core::ffi::c_void, *mut RECT, LPARAM) -> i32 =
            collect;
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(cb), &mut list as *mut _ as LPARAM);
    }
    if list.is_empty() {
        let [x, y, w, h] = desktop_rect_physical();
        list.push(Mon { x, y, w, h, primary: true });
    }
    list.sort_by_key(|m| (!m.primary, m.x, m.y));
    list
}

#[cfg(not(windows))]
fn enumerate_monitors() -> Vec<Mon> {
    vec![Mon { x: 0, y: 0, w: 1920, h: 1080, primary: true }]
}

/// Make a saver window a plain borderless WS_POPUP and switch off the Windows 11 DWM accent
/// border / rounded corners. eframe's root window is created with WS_CAPTION/WS_BORDER styles,
/// which leaves a 1 px DWM border line (blue when the accent colour is on, grey otherwise) along
/// the top of the primary monitor; winit can also re-apply its cached style, so the style check
/// runs every frame and re-strips when needed.
#[cfg(windows)]
fn strip_dwm_chrome(hwnd: Option<isize>, done: &mut bool) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    let Some(h) = hwnd else {
        return;
    };
    let h = h as *mut core::ffi::c_void;
    let strip = (WS_BORDER | WS_DLGFRAME | WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX
        | WS_MAXIMIZEBOX | WS_SYSMENU) as isize;
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        if style & strip != 0 || style & WS_POPUP as isize == 0 {
            SetWindowLongPtrW(h, GWL_STYLE, (style & !strip) | WS_POPUP as isize);
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        if !*done {
            // DWMWA_BORDER_COLOR = 34, DWMWA_COLOR_NONE = 0xFFFFFFFE
            let border: u32 = 0xFFFF_FFFE;
            let hr_border = DwmSetWindowAttribute(
                h,
                34,
                &border as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_DONOTROUND = 1
            let corner: u32 = 1;
            let hr_corner = DwmSetWindowAttribute(
                h,
                33,
                &corner as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            // DWMWA_NCRENDERING_POLICY = 2, DWMNCRP_DISABLED = 1
            let nc: u32 = 1;
            let hr_nc = DwmSetWindowAttribute(
                h,
                2,
                &nc as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            log_line(&format!(
                "dwm strip hwnd={h:?} hr=({hr_border:#x},{hr_corner:#x},{hr_nc:#x}) style={style:#x} ex={ex:#x}"
            ));
            *done = true;
        }
    }
}

#[cfg(windows)]
fn enforce_rect(hwnd: Option<isize>, target: Option<[i32; 4]>, count: &mut u32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    if *count >= 200 {
        return;
    }
    let (Some(h), Some([x, y, w, hh])) = (hwnd, target) else {
        return;
    };
    let h = h as *mut core::ffi::c_void;
    unsafe {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(h, &mut r) == 0 {
            return;
        }
        if r.left != x || r.top != y || r.right != x + w || r.bottom != y + hh {
            SetWindowPos(h, HWND_TOPMOST, x, y, w, hh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            *count += 1;
        }
    }
}

#[cfg(windows)]
fn find_window_by_title(title: &str) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let mut wide: Vec<u16> = title.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide.as_ptr());
        if h.is_null() {
            None
        } else {
            Some(h as isize)
        }
    }
}

/// Turn the winit window into a child of the Control Panel preview box.
#[cfg(windows)]
fn embed_preview(hwnd: isize, parent: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongPtrW, SetParent, SetWindowLongPtrW, SetWindowPos, GWL_STYLE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WS_CAPTION, WS_CHILD,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    use windows_sys::Win32::Foundation::RECT;
    let h = hwnd as *mut core::ffi::c_void;
    let p = parent as *mut core::ffi::c_void;
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let strip = (WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU)
            as isize;
        let new_style = (style & !strip) | WS_CHILD as isize;
        SetWindowLongPtrW(h, GWL_STYLE, new_style);
        SetParent(h, p);
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(p, &mut rc) != 0 {
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                (rc.right - rc.left).max(1),
                (rc.bottom - rc.top).max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
}

#[cfg(windows)]
fn cursor_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut p) } != 0 {
        Some((p.x, p.y))
    } else {
        None
    }
}

#[cfg(windows)]
fn is_window_alive(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
    unsafe { IsWindow(hwnd as *mut core::ffi::c_void) != 0 }
}

/// Keep the preview child filling its parent; returns false once the parent window is gone.
#[cfg(windows)]
fn fit_preview(hwnd: isize, parent: isize) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    };
    let h = hwnd as *mut core::ffi::c_void;
    let p = parent as *mut core::ffi::c_void;
    unsafe {
        if IsWindow(p) == 0 {
            return false;
        }
        let mut pr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut cr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(p, &mut pr) == 0 || GetClientRect(h, &mut cr) == 0 {
            return true;
        }
        let (pw, ph) = (pr.right - pr.left, pr.bottom - pr.top);
        let (cw, ch) = (cr.right - cr.left, cr.bottom - cr.top);
        if pw != cw || ph != ch {
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                pw.max(1),
                ph.max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        true
    }
}

fn main() {
    // Release builds use the Windows GUI subsystem (no console flash when Windows launches the
    // saver). Attach to the parent console when started from a shell so stdout/stderr still work.
    #[cfg(windows)]
    unsafe {
        let _ = windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }

    if std::env::args().skip(1).any(|a| matches!(a.as_str(), "--version" | "-V" | "/version")) {
        println!("MatrixRain {STAMP}");
        return;
    }

    let args = parse_args();
    let settings = settings::load();
    let (vx, vy, vw, vh, dpi_scale) = desktop_metrics();
    let monitors = enumerate_monitors();
    let root_mon = monitors[0];
    log_line(&format!("matrix-rain {STAMP}"));
    log_line(&format!(
        "matrix-rain: virtual desktop points x={vx} y={vy} w={vw} h={vh} scale={dpi_scale} monitors={:?}",
        monitors
    ));

    let mut viewport = egui::ViewportBuilder::default();
    match &args.mode {
        Mode::Saver => {
            let scale = dpi_scale.max(0.25);
            viewport = viewport
                .with_title("Matrix Rain")
                .with_inner_size([root_mon.w as f32 / scale, root_mon.h as f32 / scale])
                .with_position([root_mon.x as f32 / scale, root_mon.y as f32 / scale])
                .with_decorations(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_clamp_size_to_monitor_size(false)
                .with_active(true);
        }
        Mode::Preview { .. } => {
            viewport = viewport
                .with_title("Matrix Rain Preview")
                .with_inner_size([200.0, 150.0])
                .with_decorations(false)
                .with_taskbar(false)
                .with_resizable(false);
        }
        Mode::Shot { .. } => {
            viewport = viewport
                .with_inner_size([args.width, args.height])
                .with_decorations(false)
                .with_clamp_size_to_monitor_size(false);
        }
        Mode::Frames { .. } => {
            viewport = viewport
                .with_inner_size([args.width, args.height])
                .with_decorations(false)
                .with_clamp_size_to_monitor_size(false);
        }
        Mode::Config => {
            viewport = viewport.with_inner_size([560.0, 860.0]);
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let mode = args.mode.clone();
    let result = eframe::run_native(
        "Matrix Rain",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, mode, settings, monitors, dpi_scale)))),
    );
    if let Err(e) = result {
        log_line(&format!("matrix-rain: {e}"));
        std::process::exit(1);
    }
}
