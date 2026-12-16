mod render;
mod settings;
mod sim;

use eframe::egui;
use settings::Settings;
use sim::Sim;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
enum Mode {
    Saver,
    Config,
    Preview,
    Shot { path: String, secs: f32 },
    Frames { dir: String, count: u32, interval: Duration, warmup: f32 },
}

struct App {
    mode: Mode,
    settings: Settings,
    sim: Sim,
    last: Instant,
    start: Instant,
    frames: u64,
    total_frames: u64,
    fps_last: Instant,
    fps_now: f32,
    shot_sent: bool,
    saved_status: Option<String>,
    // Frames-mode state
    gif_pending: bool,
    gif_count: u32,
    gif_next: Option<Instant>,
    /// Fullscreen placement stage for saver mode (0 = not yet placed, 1 = placed).
    settle_done: bool,
    ptr_base: Option<egui::Pos2>,
    #[cfg(windows)]
    hwnd: Option<isize>,
    saver_px: Option<[i32; 4]>,
    enforce_count: u32,
    fps_log: bool,
    fps_log_last: Instant,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mode: Mode,
        settings: Settings,
        saver_px: Option<[i32; 4]>,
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
        let sim = Sim::new(&settings);
        let now = Instant::now();
        App {
            mode,
            settings,
            sim,
            last: now,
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
            settle_done: false,
            ptr_base: None,
            #[cfg(windows)]
            hwnd,
            saver_px,
            enforce_count: 0,
            fps_log: std::env::var("MATRIXRAIN_FPS").is_ok(),
            fps_log_last: now,
        }
    }

    fn run_saver(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;

        // Grid columns follow the window aspect so glyph cells keep their shape when the window
        // spans several monitors. `columns` in the settings is defined for a 16:10 primary
        // monitor (2880x1800, matching the original preset's 218x112 grid).
        let rect = ui.max_rect();
        let aspect = rect.width() / rect.height().max(1.0);
        let cols_eff = ((self.settings.columns as f32) * (aspect / 1.6)).round().clamp(8.0, 1600.0) as u32;
        let mut eff = self.settings.clone();
        eff.columns = cols_eff;
        self.sim.update(dt, &eff);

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
            eprintln!(
                "fps={:.1} grid={}x{} body={} glow={} bloom={}",
                self.fps_now,
                self.sim.cols,
                self.sim.rows,
                self.sim.body.len(),
                self.sim.glow.len(),
                self.sim.bloom.len()
            );
        }

        let cb = render::PaintCb {
            body: std::mem::take(&mut self.sim.body),
            glow: std::mem::take(&mut self.sim.glow),
            bloom: std::mem::take(&mut self.sim.bloom),
            cols: cols_eff,
            rows: self.settings.rows,
        };
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, cb));

        if self.settings.show_fps {
            ui.painter().text(
                rect.left_top() + egui::vec2(12.0, 8.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0} fps", self.fps_now),
                egui::FontId::monospace(18.0),
                egui::Color32::from_rgb(180, 255, 190),
            );
        }

        let elapsed = now.duration_since(self.start).as_secs_f32();

        // The primary monitor is 175% DPI while the side monitors are 125%; when these mixed-DPI
        // monitors are spanned by one window, winit's WM_DPICHANGED handler shrinks the window
        // to a single monitor's work area. Re-assert the full physical virtual-desktop rect
        // until it sticks.
        #[cfg(windows)]
        if matches!(self.mode, Mode::Saver) && elapsed > 0.1 {
            enforce_rect(self.hwnd, self.saver_px, &mut self.enforce_count);
        }

        match self.mode.clone() {
            Mode::Saver | Mode::Preview => {
                ctx.set_cursor_icon(egui::CursorIcon::None);
                if elapsed > 1.0 {
                    let cur = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
                    if !self.settle_done {
                        // Baseline cursor position once the window is in place; ignore the
                        // synthetic mouse-move Windows sends when the window appears under it.
                        self.settle_done = true;
                        self.ptr_base = cur;
                    }
                    let mut exit = false;
                    ctx.input(|i| {
                        for e in &i.events {
                            match e {
                                egui::Event::Key { .. } | egui::Event::PointerButton { .. } => exit = true,
                                egui::Event::PointerMoved(_) => {
                                    if let (Some(b), Some(c)) = (self.ptr_base, cur) {
                                        if b.distance(c) > 4.0 {
                                            exit = true;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    });
                    if exit {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            Mode::Shot { path, secs } => {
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
                    let path = path.clone();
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
                if elapsed < warmup {
                    ctx.request_repaint();
                    return;
                }
                // Request the next frame capture when it is due.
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
            Mode::Config => {}
        }
        ctx.request_repaint();
    }

    fn run_config(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        egui::Window::new("Matrix Rain settings")
            .default_pos([30.0, 30.0])
            .default_width(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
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
                        .add(egui::Slider::new(&mut self.settings.glow_strength, 0.0..=1.5).text("Glow strength"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.glow_expand, 1.0..=2.0).text("Glow spread"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.bloom_strength, 0.0..=1.2).text("Wide bloom strength"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.settings.depth_strength, 0.0..=1.0).text("Depth layering"))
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
        args.mode = Mode::Preview;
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

/// Virtual desktop rect in physical pixels across every monitor, plus the system DPI scale.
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
fn desktop_rect_physical() -> (i32, i32, i32, i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

#[cfg(not(windows))]
fn desktop_rect_physical() -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1080)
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

fn main() {
    let args = parse_args();
    let settings = settings::load();
    let (vx, vy, vw, vh, _dpi_scale) = desktop_metrics();
    let (px, py, pw, ph) = desktop_rect_physical();
    let mut saver_px: Option<[i32; 4]> = None;
    eprintln!(
        "matrix-rain: virtual desktop points x={vx} y={vy} w={vw} h={vh} scale={_dpi_scale}"
    );

    let mut viewport = egui::ViewportBuilder::default();
    match &args.mode {
        Mode::Saver => {
            saver_px = Some([px, py, pw, ph]);
            viewport = viewport
                .with_inner_size([vw, vh])
                .with_position([vx, vy])
                .with_decorations(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_clamp_size_to_monitor_size(false)
                .with_active(true);
        }
        Mode::Preview => {
            viewport = viewport.with_inner_size([args.width, args.height]).with_decorations(false);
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
        Box::new(move |cc| Ok(Box::new(App::new(cc, mode, settings, saver_px)))),
    );
    if let Err(e) = result {
        eprintln!("matrix-rain: {e}");
        std::process::exit(1);
    }
}
