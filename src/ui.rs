mod loader;
mod palette;
#[cfg(windows)]
mod settings;
mod style;
mod textures;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use eframe::{
    egui::{self, *},
    egui_wgpu,
};
use glam::Vec2 as Motion;

use crate::appearance::ThemeMonitor;
use crate::render::{DisplayMode, Frame as ViewFrame, Renderer, Upload, ViewportCallback};
use loader::{ImageRequest, Loader, Report, Request};
use model_preview::{
    camera::{Camera, View},
    i18n::{Language, text},
    import,
    model::{Bounds, Model, Pose},
    playback::Playback,
};
use palette::Palette;
use style::{Icon, glyph};

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "tga", "dds", "webp", "bmp", "tif", "tiff", "ktx2",
];

struct Active {
    id: u64,
    model: Model,
    name: String,
    format: String,
    triangles: usize,
    textures: usize,
    parse_ms: u128,
    started: Instant,
    paint_time: Arc<AtomicU64>,
    sampled: Option<(usize, f32)>,
}

pub struct App {
    theme: ThemeMonitor,
    palette: Palette,
    capture_theme: Option<Theme>,
    device: egui_wgpu::RenderState,
    upload: Upload,
    loader: Loader,
    #[cfg(windows)]
    settings: settings::SettingsPanel,
    serial: u64,
    active: Option<Active>,
    pose: Pose,
    playback: Playback,
    camera: Camera,
    mode: DisplayMode,
    grid: bool,
    auto_fit: bool,
    aspect: f32,
    notice: Option<(bool, String)>,
    loading: bool,
    missing_open: bool,
    image_busy: Option<(u64, usize)>,
    capture: Option<PathBuf>,
    capture_relinks: VecDeque<PathBuf>,
    capture_sent: bool,
    start_at: f32,
    process_started: Instant,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Vec<PathBuf>,
        capture: Option<PathBuf>,
        start_at: f32,
        process_started: Instant,
    ) -> Result<Self> {
        style::install(&cc.egui_ctx);
        let mut theme = ThemeMonitor::new(&cc.egui_ctx);
        let capture_theme = capture.as_ref().and_then(|_| {
            match std::env::var("MODEL_PREVIEW_CAPTURE_THEME").as_deref() {
                Ok("light") => Some(Theme::Light),
                Ok("dark") => Some(Theme::Dark),
                _ => None,
            }
        });
        let mut appearance = theme.appearance(&cc.egui_ctx);
        appearance.mode = capture_theme.unwrap_or(appearance.mode);
        let palette = Palette::new(appearance);
        style::apply_appearance(&cc.egui_ctx, &palette);
        let device = cc.wgpu_render_state.clone().context(text().gpu_error)?;
        let (renderer, upload) = Renderer::new(&device);
        device.renderer.write().callback_resources.insert(renderer);
        let loader = Loader::start(upload.clone(), cc.egui_ctx.clone())?;
        #[cfg(windows)]
        let settings = settings::SettingsPanel::new(
            &loader.cache,
            capture.is_some()
                && std::env::var("MODEL_PREVIEW_CAPTURE_PANEL").as_deref() == Ok("settings"),
        );
        let capture_mode = if capture.is_some()
            && std::env::var("MODEL_PREVIEW_CAPTURE_MODE").as_deref() == Ok("overlay")
        {
            DisplayMode::Overlay
        } else {
            DisplayMode::Material
        };
        let capture_relinks = capture
            .as_ref()
            .and_then(|_| std::env::var_os("MODEL_PREVIEW_CAPTURE_RELINK"))
            .map(|paths| {
                std::env::split_paths(&paths)
                    .filter(|path| !path.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut app = Self {
            theme,
            palette,
            capture_theme,
            device,
            upload,
            loader,
            #[cfg(windows)]
            settings,
            serial: 0,
            active: None,
            pose: Pose::default(),
            playback: Playback::default(),
            camera: Camera::default(),
            mode: capture_mode,
            grid: true,
            auto_fit: true,
            aspect: 1.6,
            notice: None,
            loading: false,
            missing_open: false,
            image_busy: None,
            capture,
            capture_relinks,
            capture_sent: false,
            start_at,
            process_started,
        };
        if !paths.is_empty() {
            app.open(paths);
        }
        Ok(app)
    }

    fn refresh_appearance(&mut self, ctx: &Context) {
        let mut appearance = self.theme.appearance(ctx);
        appearance.mode = self.capture_theme.unwrap_or(appearance.mode);
        if appearance != self.palette.appearance {
            self.palette = Palette::new(appearance);
            style::apply_appearance(ctx, &self.palette);
        }
    }

    fn open(&mut self, paths: Vec<PathBuf>) {
        let Some(path) = paths.iter().find(|path| import::is_model(path)).cloned() else {
            self.notice = Some((
                true,
                format!("{}   {}", text().supported, import::FORMAT_LIST),
            ));
            return;
        };
        self.serial = self.serial.wrapping_add(1);
        self.loading = true;
        self.notice = Some((false, format!("{} {}…", text().read, file_name(&path))));
        let request = Request {
            id: self.serial,
            path,
            companions: paths,
            started: Instant::now(),
        };
        if !self.loader.open(request) {
            self.loading = false;
            self.notice = Some((true, text().worker.into()));
        }
    }

    fn dialog(&mut self) {
        let extensions = import::MODEL_EXTENSIONS
            .iter()
            .copied()
            .chain(["mtl", "bin"])
            .chain(IMAGE_EXTENSIONS.iter().copied())
            .collect::<Vec<_>>();
        let dialog = rfd::FileDialog::new()
            .add_filter(text().files, &extensions)
            .add_filter(import::FORMAT_LIST, import::MODEL_EXTENSIONS);
        if let Some(files) = dialog.pick_files() {
            self.open(files);
        }
    }

    fn incoming(&mut self) {
        while let Some(report) = self.loader.next() {
            let (request, result) = match report {
                Report::Model(request, result) => (request, result),
                Report::Image(request, result) => {
                    self.image_loaded(request, result);
                    continue;
                }
            };
            if request.id != self.serial {
                continue;
            }
            self.loading = false;
            let name = file_name(&request.path);
            match result {
                Ok(opened) => {
                    let format = format_label(
                        &request
                            .path
                            .extension()
                            .unwrap_or_default()
                            .to_string_lossy(),
                    );
                    self.notice = opened.model.warnings.first().map(|first| {
                        let more = opened.model.warnings.len() - 1;
                        (
                            false,
                            if more == 0 {
                                first.clone()
                            } else {
                                format!("{first}  (+{more} {})", text().more)
                            },
                        )
                    });
                    let active = Active {
                        id: request.id,
                        model: opened.model,
                        name,
                        format,
                        triangles: opened.triangles,
                        textures: opened.textures,
                        parse_ms: opened.parse_ms,
                        started: request.started,
                        paint_time: Arc::new(AtomicU64::new(0)),
                        sampled: None,
                    };
                    self.active = Some(active);
                    self.missing_open = false;
                    self.playback.select(0);
                    self.playback.seek(self.start_at, self.duration());
                    self.start_at = 0.0;
                    self.device
                        .renderer
                        .write()
                        .callback_resources
                        .get_mut::<Renderer>()
                        .unwrap()
                        .model = Some(opened.gpu);
                    self.fit();
                }
                Err(error) => {
                    let message = format!("{} {name}\n{}", text().open_error, model_error(&error));
                    if let Some(path) = &self.capture {
                        let _ = std::fs::write(
                            path.with_extension("error.txt"),
                            format!("{message}\n{error:#}"),
                        );
                    }
                    self.notice = Some((true, message));
                }
            }
        }
    }

    fn duration(&self) -> f32 {
        self.active
            .as_ref()
            .and_then(|active| active.model.clips.get(self.playback.clip))
            .map_or(0.0, |clip| clip.duration)
    }

    fn bounds(&self) -> Option<Bounds> {
        self.active.as_ref().map(|active| active.model.bounds)
    }

    fn fit(&mut self) {
        self.camera.fit(self.bounds(), self.aspect);
        self.auto_fit = true;
    }

    fn view(&mut self, view: View) {
        self.camera.set_view(view, self.bounds(), self.aspect);
        self.auto_fit = true;
    }

    fn update_pose(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        let state = (self.playback.clip, self.playback.time);
        if active.sampled == Some(state) {
            return;
        }
        active.sampled = Some(state);
        active.model.sample(Some(state.0), state.1, &mut self.pose);
        if let Some(gpu) = &mut self
            .device
            .renderer
            .write()
            .callback_resources
            .get_mut::<Renderer>()
            .unwrap()
            .model
        {
            gpu.update_pose(&active.model, &self.pose, &self.device.queue);
        }
    }

    fn keyboard(&mut self, ctx: &Context) {
        #[cfg(windows)]
        {
            if self.settings.open {
                return;
            }
            if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Comma)) {
                self.settings.open(&self.loader.cache);
                return;
            }
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::O)) {
            self.dialog();
        }
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        if pressed(Key::Num1) {
            self.mode = DisplayMode::Material;
        }
        if pressed(Key::Num2) {
            self.mode = DisplayMode::Solid;
        }
        if pressed(Key::Num3) {
            self.mode = DisplayMode::Wire;
        }
        if pressed(Key::Num4) {
            self.mode = DisplayMode::Overlay;
        }
        if pressed(Key::F) {
            self.fit();
        }
        if pressed(Key::G) {
            self.grid = !self.grid;
        }
        if pressed(Key::Home) {
            self.view(View::Perspective);
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space)) {
            self.playback.toggle(self.duration());
        }
    }

    fn toolbar(&mut self, ctx: &Context) {
        TopBottomPanel::top("header")
            .exact_height(58.0)
            .frame(style::panel(&self.palette, 14, 0))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let middley = rect.center().y;
                let open =
                    Rect::from_min_size(pos2(rect.left(), middley - 18.0), vec2(130.0, 36.0));
                if self
                    .palette
                    .button_at(ui, "open", open, Some(Icon::Open), text().open, false, true)
                    .on_hover_text(text().open_tip)
                    .clicked()
                {
                    self.dialog();
                }

                let mut available_right = rect.right();
                #[cfg(windows)]
                {
                    let gear = Rect::from_min_size(
                        pos2(available_right - 36.0, middley - 18.0),
                        Vec2::splat(36.0),
                    );
                    if self
                        .palette
                        .button_at(
                            ui,
                            "settings",
                            gear,
                            Some(Icon::Settings),
                            "",
                            self.settings.open,
                            true,
                        )
                        .on_hover_text(text().settings_tip)
                        .clicked()
                    {
                        self.settings.open(&self.loader.cache);
                    }
                    available_right = gear.left() - 9.0;
                }
                if let Some(active) = &self.active {
                    let missing = active.model.missing_textures.len();
                    if missing > 0 {
                        let repair = Rect::from_min_size(
                            Pos2::new(available_right - 132.0, middley - 18.0),
                            vec2(132.0, 36.0),
                        );
                        if self
                            .palette
                            .button_at(
                                ui,
                                "missing-textures",
                                repair,
                                None,
                                &format!("{} ({missing})", text().relink),
                                self.missing_open,
                                !self.loading,
                            )
                            .clicked()
                        {
                            self.missing_open = !self.missing_open;
                        }
                        available_right = repair.left() - 8.0;
                    }
                    let name_width = ui
                        .painter()
                        .layout_no_wrap(
                            active.name.clone(),
                            FontId::proportional(14.0),
                            self.palette.text,
                        )
                        .size()
                        .x;
                    let available_left = open.right() + 8.0;
                    let width = (name_width + 62.0)
                        .min((available_right - available_left).clamp(0.0, 460.0));
                    let mut center = rect.center();
                    center.x = center
                        .x
                        .max(available_left + width / 2.0)
                        .min(available_right - width / 2.0);
                    let file_rect = Rect::from_center_size(center, vec2(width, 32.0));
                    let badge = Rect::from_center_size(
                        file_rect.left_center() + vec2(23.0, 0.0),
                        vec2(46.0, 24.0),
                    );
                    ui.painter().rect_filled(badge, 6, self.palette.active);
                    ui.painter().text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        &active.format,
                        FontId::proportional(13.0),
                        self.palette.accent,
                    );
                    let name = Rect::from_min_max(file_rect.min + vec2(55.0, 0.0), file_rect.max);
                    ui.scope_builder(
                        UiBuilder::new()
                            .max_rect(name)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(&active.name)
                                        .color(self.palette.text)
                                        .size(14.0),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&active.name);
                        },
                    );
                }
            });
    }

    fn status(&self, ctx: &Context) {
        TopBottomPanel::bottom("status")
            .exact_height(33.0)
            .frame(style::panel(&self.palette, 16, 0))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let status = if let Some(active) = &self.active {
                    let sample = active.paint_time.load(Ordering::Relaxed);
                    let timing = if sample > 0 && rect.width() >= 695.0 {
                        format!("     {} {:.0} ms", text().frame, sample as f64 / 1000.0)
                    } else {
                        String::new()
                    };
                    format!(
                        "{} {}     {} {}     {} {}{timing}",
                        text().meshes,
                        style::grouped(active.model.meshes.len()),
                        text().triangles,
                        style::grouped(active.triangles),
                        text().tex_count,
                        active.textures
                    )
                } else if self.loading {
                    text().loading.to_owned()
                } else {
                    text().open_shortcut.to_owned()
                };
                let left = ui.painter().text(
                    rect.left_center(),
                    Align2::LEFT_CENTER,
                    status,
                    FontId::proportional(12.5),
                    self.palette.dim,
                );
                if rect.right() - left.right() > 352.0 {
                    ui.painter().text(
                        rect.right_center(),
                        Align2::RIGHT_CENTER,
                        text().navigation,
                        FontId::proportional(12.5),
                        self.palette.dim,
                    );
                }
            });
    }

    fn animation_bar(&mut self, ctx: &Context) {
        if self
            .active
            .as_ref()
            .is_none_or(|a| a.model.clips.is_empty())
        {
            return;
        }
        TopBottomPanel::bottom("animation")
            .exact_height(64.0)
            .frame(style::panel(&self.palette, 14, 0))
            .show(ctx, |ui| {
                let duration = self.duration();
                let enabled = duration > 0.0;
                let rect = ui.max_rect();
                let y = rect.center().y;
                ui.painter().text(
                    Pos2::new(rect.left(), y),
                    Align2::LEFT_CENTER,
                    text().clip,
                    FontId::proportional(14.0),
                    self.palette.text,
                );
                let clip_width = (rect.width() * 0.19).clamp(110.0, 205.0);
                let selector = Rect::from_min_size(
                    Pos2::new(rect.left() + 62.0, y - 13.0),
                    vec2(clip_width, 26.0),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(selector)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            let clips = self
                                .active
                                .as_ref()
                                .map(|asset| asset.model.clips.as_slice())
                                .unwrap_or_default();
                            let current = clips
                                .get(self.playback.clip)
                                .map(|clip| clip.name.as_str())
                                .unwrap_or(text().no_animation);
                            ComboBox::from_id_salt("clips")
                                .width(clip_width)
                                .selected_text(current)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    for (i, clip) in clips.iter().enumerate() {
                                        if ui
                                            .selectable_label(self.playback.clip == i, &clip.name)
                                            .clicked()
                                        {
                                            self.playback.select(i);
                                        }
                                    }
                                });
                        });
                    },
                );
                let x = selector.right() + 14.0;
                let transport =
                    |left| Rect::from_min_size(Pos2::new(left, y - 17.0), vec2(34.0, 34.0));
                if self
                    .palette
                    .button_at(
                        ui,
                        "first",
                        transport(x),
                        Some(Icon::First),
                        "",
                        false,
                        enabled,
                    )
                    .on_hover_text(text().first)
                    .clicked()
                {
                    self.playback.seek(0.0, duration);
                }
                let play = if self.playback.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                };
                if self
                    .palette
                    .button_at(
                        ui,
                        "play",
                        transport(x + 41.0),
                        Some(play),
                        "",
                        self.playback.playing,
                        enabled,
                    )
                    .on_hover_text(if self.playback.playing {
                        text().pause_tip
                    } else {
                        text().play_tip
                    })
                    .clicked()
                {
                    self.playback.toggle(duration);
                }
                let timer_x = rect.right() - 232.0;
                let bar = Rect::from_min_max(
                    Pos2::new(x + 91.0, y - 11.0),
                    Pos2::new(timer_x - 12.0, y + 11.0),
                );
                if bar.width() > 18.0 {
                    self.palette.seekbar(ui, bar, &mut self.playback, duration);
                }
                ui.painter().text(
                    Pos2::new(timer_x, y),
                    Align2::LEFT_CENTER,
                    format!("{:.2} / {:.2} s", self.playback.time, duration),
                    FontId::monospace(12.0),
                    self.palette.dim,
                );
                let speed = Rect::from_min_size(
                    Pos2::new(rect.right() - 118.0, y - 13.0),
                    vec2(66.0, 26.0),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(speed)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            ComboBox::from_id_salt("speed")
                                .width(66.0)
                                .selected_text(format!("{}×", self.playback.speed))
                                .show_ui(ui, |ui| {
                                    for rate in [0.25, 0.5, 1.0, 1.5, 2.0] {
                                        ui.selectable_value(
                                            &mut self.playback.speed,
                                            rate,
                                            format!("{rate}×"),
                                        );
                                    }
                                });
                        });
                    },
                );
                if self
                    .palette
                    .button_at(
                        ui,
                        "loop",
                        transport(rect.right() - 37.0),
                        Some(Icon::Loop),
                        "",
                        enabled && self.playback.looping,
                        enabled,
                    )
                    .on_hover_text(text().loop_tip)
                    .clicked()
                {
                    self.playback.looping = !self.playback.looping;
                }
            });
    }

    fn tools(&mut self, ctx: &Context) {
        SidePanel::left("tools")
            .exact_width(if Language::current() == Language::Japanese {
                88.0
            } else {
                76.0
            })
            .resizable(false)
            .frame(style::panel(&self.palette, 8, 9))
            .show(ctx, |ui| {
                let tool_height =
                    ((ui.available_height() - 18.0 - 8.0 * ui.spacing().item_spacing.y) / 6.0)
                        .clamp(35.0, 58.0);
                ui.spacing_mut().interact_size.y = tool_height;
                for (mode, icon, label, hotkey) in [
                    (
                        DisplayMode::Material,
                        Icon::Material,
                        text().material,
                        text().material_tip,
                    ),
                    (
                        DisplayMode::Solid,
                        Icon::Cube,
                        text().solid,
                        text().solid_tip,
                    ),
                    (DisplayMode::Wire, Icon::Wire, text().wire, text().wire_tip),
                    (
                        DisplayMode::Overlay,
                        Icon::Overlay,
                        text().overlay,
                        text().overlay_tip,
                    ),
                ] {
                    if self
                        .palette
                        .tool(ui, label, icon, self.mode == mode, true)
                        .on_hover_text(hotkey)
                        .clicked()
                    {
                        self.mode = mode;
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                if self
                    .palette
                    .tool(ui, text().grid, Icon::Grid, self.grid, true)
                    .on_hover_text(text().grid_tip)
                    .clicked()
                {
                    self.grid = !self.grid;
                }
                if self
                    .palette
                    .tool(ui, text().fit, Icon::Fit, false, self.active.is_some())
                    .on_hover_text(text().fit_tip)
                    .clicked()
                {
                    self.fit();
                }
            });
    }

    fn viewport(&mut self, ctx: &Context) {
        CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let aspect = (rect.width() / rect.height().max(1.0)).max(0.15);
                if (self.aspect - aspect).abs() > 1e-4 {
                    self.aspect = aspect;
                    if self.auto_fit {
                        self.fit();
                    }
                }
                let canvas = ui.interact(rect, ui.id().with("canvas"), Sense::drag());
                let delta = canvas.drag_delta();
                if delta != Vec2::ZERO {
                    if canvas.dragged_by(PointerButton::Primary) {
                        self.camera.orbit(Motion::new(delta.x, delta.y));
                        self.auto_fit = false;
                    } else if canvas.dragged_by(PointerButton::Secondary)
                        || canvas.dragged_by(PointerButton::Middle)
                    {
                        self.camera
                            .pan(Motion::new(delta.x, delta.y), rect.height());
                        self.auto_fit = false;
                    }
                }
                if canvas.hovered() {
                    let zoom = ctx.input(|input| input.smooth_scroll_delta.y);
                    if zoom.abs() > 0.001 {
                        self.camera.zoom(zoom);
                        self.auto_fit = false;
                    }
                    ctx.set_cursor_icon(if canvas.dragged() {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
                    });
                }
                self.update_pose();
                let first_frame = self.active.as_ref().and_then(|active| {
                    (active.paint_time.load(Ordering::Relaxed) == 0)
                        .then(|| (active.started, Arc::clone(&active.paint_time)))
                });
                if first_frame.is_some() {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
                let draw = ViewportCallback {
                    frame: ViewFrame::new(
                        &self.camera,
                        self.aspect,
                        self.bounds(),
                        self.grid,
                        self.device.target_format.is_srgb(),
                        &self.palette.viewport,
                    ),
                    mode: self.mode,
                    first_frame,
                };
                ui.painter()
                    .add(egui_wgpu::Callback::new_paint_callback(rect, draw));

                self.palette.view_badge(
                    ui.painter(),
                    rect.left_top() + vec2(14.0, 13.0),
                    self.camera.view.label(),
                );
                if let Some(selected) = self.palette.orientation(ui, rect, &self.camera) {
                    self.view(selected);
                    ctx.request_repaint();
                }
                if self.active.is_none() && !self.loading && self.palette.empty(ui, rect).clicked()
                {
                    self.dialog();
                }

                if let Some((error, message)) = &self.notice {
                    let pos = rect.left_bottom() + vec2(18.0, -17.0);
                    self.palette
                        .notice(ui.painter(), pos, message, *error, rect.width() - 30.0);
                }
                if ctx.input(|input| !input.raw.hovered_files.is_empty()) {
                    self.palette.drop_hint(ui.painter(), rect);
                }
            });
    }

    fn screenshot(&mut self, ctx: &Context) {
        let Some(path) = &self.capture else {
            return;
        };
        if self.loading || self.image_busy.is_some() {
            return;
        }
        if self.active.is_none() && self.notice.as_ref().is_some_and(|(error, _)| *error) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let sample = self
            .active
            .as_ref()
            .map(|active| active.paint_time.load(Ordering::Relaxed));
        ctx.request_repaint_after(Duration::from_millis(16));
        if sample == Some(0) || ctx.cumulative_frame_nr() < 2 {
            return;
        }
        if let Some(replacement) = self.capture_relinks.pop_front() {
            if let Some(image) = self
                .active
                .as_ref()
                .and_then(|a| a.model.missing_textures.first())
            {
                self.relink_image(image.image, replacement);
            } else {
                let _ = std::fs::write(path.with_extension("error.txt"), "没有缺失贴图可供测试");
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if !self.capture_sent {
            self.capture_sent = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
            return;
        }
        let _ = self.device.device.poll(wgpu::PollType::Poll);
        let screenshot = ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let Event::Screenshot { image, .. } = event {
                    Some(Arc::clone(image))
                } else {
                    None
                }
            })
        });
        if let Some(screenshot) = screenshot {
            let pixels: Vec<u8> = screenshot
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_array())
                .collect();
            if let Err(error) = image::save_buffer(
                path,
                &pixels,
                screenshot.size[0] as u32,
                screenshot.size[1] as u32,
                image::ColorType::Rgba8,
            ) {
                let _ = std::fs::write(path.with_extension("error.txt"), error.to_string());
            } else if let (Some(active), Some(sample)) = (&self.active, sample) {
                let adapter = self.device.adapter.get_info();
                let diagnostics = serde_json::json!({
                    "name": active.name,
                    "language": model_preview::i18n::Language::current().code(),
                    "meshes": active.model.meshes.len(),
                    "triangles": active.triangles,
                    "textures": active.textures,
                    "clips": active.model.clips.len(),
                    "time": self.playback.time,
                    "camera_target": self.camera.target.to_array(),
                    "camera_position": self.camera.position().to_array(),
                    "missing_textures": active.model.missing_textures.iter()
                        .map(|image| &image.problem).collect::<Vec<_>>(),
                    "parse_ms": active.parse_ms,
                    "first_frame_ms": sample as f64 / 1000.0,
                    "capture_from_start_ms": self.process_started.elapsed().as_millis(),
                    "gpu": adapter.name,
                    "backend": format!("{:?}", adapter.backend),
                    "native_wire": self.device.device.features().contains(wgpu::Features::POLYGON_MODE_LINE),
                    "warnings": active.model.warnings,
                    "theme": format!("{:?}", self.palette.appearance.mode),
                    "windows_accent": self.palette.appearance.accent.to_array(),
                });
                let _ = std::fs::write(path.with_extension("json"), diagnostics.to_string());
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.refresh_appearance(ctx);
        self.incoming();
        let files: Vec<_> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !files.is_empty() {
            self.open(files);
        }
        self.keyboard(ctx);
        if self.playback.playing {
            let delta = ctx.input(|input| input.stable_dt.min(0.1));
            self.playback.advance(delta, self.duration());
        }
        self.toolbar(ctx);
        if ctx.content_rect().height() >= 465.0
            || self
                .active
                .as_ref()
                .is_none_or(|a| a.model.clips.is_empty())
        {
            self.status(ctx);
        }
        self.animation_bar(ctx);
        self.tools(ctx);
        self.viewport(ctx);
        self.texture_window(ctx);
        #[cfg(windows)]
        self.settings.show(ctx, &self.palette, &self.loader.cache);
        self.screenshot(ctx);
        if self.playback.playing {
            ctx.request_repaint();
        }
    }
}

fn format_label(extension: &str) -> String {
    if extension.eq_ignore_ascii_case("gltf") {
        "glTF".into()
    } else {
        extension.to_ascii_uppercase()
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

// Preserve actionable filenames. Parser diagnostics are kept verbatim in capture reports.
fn model_error(error: &anyhow::Error) -> String {
    let message = error.to_string();
    let t = text();
    if message.starts_with(t.buffer_failed) || message == t.file_read {
        return message;
    }
    let contains = |terms: &[&str]| terms.iter().any(|term| message.contains(term));
    if contains(&["没有多边形面", "没有可预览的三角网格"]) {
        t.no_faces
    } else if contains(&["需要 glTF 2.0"]) {
        t.invalid_version
    } else if contains(&[
        "超限",
        "过多",
        "过大",
        "显存",
        "显卡",
        "Too many",
        "exceeds",
        "Excessive",
    ]) {
        t.too_large
    } else if contains(&[
        "循环",
        "Cyclic",
        "Missing 3MF component",
        "Missing COLLADA node",
    ]) {
        t.invalid_scene
    } else if contains(&["缺少二进制", "引用的二进制", "Missing 3MF part"]) {
        t.missing_resource
    } else if contains(&["顶点", "索引", "vertex", "index", "polygon"]) {
        t.invalid_mesh
    } else if (Language::current() == Language::Chinese && !message.is_ascii())
        || (Language::current() == Language::English && message.is_ascii())
    {
        return message;
    } else {
        t.bad_data
    }
    .to_owned()
}
