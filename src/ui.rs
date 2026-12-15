mod browse;
mod chrome;
mod filmstrip;
mod loader;
mod palette;
mod read_ahead;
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
pub use loader::Startup;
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
    warmed: bool,
    deferred: usize,
    model: Model,
    name: String,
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
    browser: browse::Browser,
    strip: filmstrip::Strip,
    warmed_for: Option<(u64, usize)>,
    fullscreen: bool,
    #[cfg(windows)]
    settings: settings::SettingsPanel,
    #[cfg(windows)]
    desktop: Option<crate::desktop::Desktop>,
    #[cfg(windows)]
    applied: Option<crate::shell::Browsing>,
    preload: bool,
    peeking: bool,
    hidden: bool,
    quitting: bool,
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
    launch_started: Option<Instant>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut startup: Startup,
        capture: Option<PathBuf>,
        start_at: f32,
        process_started: Instant,
        #[cfg(windows)] mut desktop: Option<crate::desktop::Desktop>,
        #[cfg(windows)] gpu_acceleration: bool,
    ) -> Result<Self> {
        #[cfg(windows)]
        if let Some(instance) = &mut desktop {
            instance.attach(cc);
        }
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
        let loader = Loader::start(upload.clone(), cc.egui_ctx.clone(), &mut startup)?;
        let paths = startup.paths;
        #[cfg(windows)]
        let settings = settings::SettingsPanel::new(
            &loader.cache,
            device.adapter.get_info(),
            gpu_acceleration,
            capture.is_some()
                && std::env::var("MODEL_PREVIEW_CAPTURE_PANEL").as_deref() == Ok("settings"),
        );
        let capture_mode = match capture
            .as_ref()
            .and_then(|_| std::env::var("MODEL_PREVIEW_CAPTURE_MODE").ok())
            .as_deref()
        {
            Some("overlay") => DisplayMode::Overlay,
            Some("solid") => DisplayMode::Solid,
            Some("wire") => DisplayMode::Wire,
            _ => DisplayMode::Material,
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
            browser: browse::Browser::new(cc.egui_ctx.clone())?,
            strip: filmstrip::Strip::new(
                cc.egui_ctx.clone(),
                capture.is_some()
                    && std::env::var("MODEL_PREVIEW_CAPTURE_PANEL").as_deref() == Ok("strip"),
            )?,
            warmed_for: None,
            fullscreen: false,
            #[cfg(windows)]
            settings,
            #[cfg(windows)]
            desktop,
            #[cfg(windows)]
            applied: None,
            preload: true,
            peeking: false,
            hidden: false,
            quitting: false,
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
            launch_started: (!paths.is_empty()).then_some(process_started),
        };
        #[cfg(windows)]
        app.sync_options();
        if !paths.is_empty() {
            app.open(paths);
            app.launch_started = None;
        }
        // Load the Windows fallback font while the loader uploads the first mesh.
        style::install(&cc.egui_ctx);
        Ok(app)
    }

    #[cfg(windows)]
    fn sync_options(&mut self) {
        let prefs = self.settings.state.browsing;
        if self.applied == Some(prefs) {
            return;
        }
        self.applied = Some(prefs);
        self.browser
            .set_watch(self.capture.is_none() && prefs.watch);
        self.preload = prefs.preload;
        self.warmed_for = None;
        if !self.preload {
            self.loader.ahead.warm(Vec::new());
        }
        if let Some(desktop) = self.desktop.as_mut() {
            desktop.set_peek(prefs.peek);
            if !desktop.set_resident(prefs.resident) {
                self.notice = Some((true, text().tray_error.into()));
            }
        }
    }

    #[cfg(windows)]
    fn commands(&mut self, ctx: &Context) {
        use crate::desktop::Command;
        while let Some(command) = self.desktop.as_ref().and_then(|desktop| desktop.next()) {
            self.hidden = false;
            self.peeking = matches!(command, Command::Preview(_));
            self.settings.open = false;
            self.missing_open = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            match command {
                Command::Open(paths) => {
                    if !paths.is_empty() {
                        self.open(paths);
                    }
                }
                Command::Preview(path) => self.open(vec![path]),
                Command::Exit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        if !self.quitting
            && ctx.input(|i| i.viewport().close_requested())
            && self.desktop.as_ref().is_some_and(|d| d.resident())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dismiss(ctx);
        }
    }

    fn dismiss(&mut self, ctx: &Context) {
        #[cfg(windows)]
        if self.desktop.as_ref().is_some_and(|d| d.resident()) {
            self.hidden = true;
            self.playback.playing = false;
            self.peeking = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }
        if self.peeking {
            self.peeking = false;
            self.playback.playing = false;
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        } else {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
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
        if !self.browser.open(
            paths,
            self.capture.is_none() || std::env::var_os("MODEL_PREVIEW_CAPTURE_FOLDER").is_some(),
        ) {
            self.notice = Some((
                true,
                format!("{}   {}", text().supported, import::FORMAT_LIST),
            ));
            return;
        }
        self.strip.reset();
        // A second double-click may hit either neighbour of the current scene.
        // Let the loader consume it before the next scan retires the old entries.
        self.load_current(false, false);
    }

    fn load_current(&mut self, keep: bool, force: bool) {
        let Some(path) = self.browser.path().map(PathBuf::from) else {
            return;
        };
        if force {
            self.strip.reset();
        }
        self.serial = self.serial.wrapping_add(1);
        self.loading = true;
        self.notice = None;
        self.missing_open = false;
        self.image_busy = None;
        self.warmed_for = None;
        let request = Request {
            id: self.serial,
            path,
            companions: self.browser.companions.clone(),
            started: self.launch_started.take().unwrap_or_else(Instant::now),
            keep,
            force,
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

    fn incoming(&mut self, ctx: &Context) {
        let budget = Instant::now();
        while let Some(report) = self.loader.next() {
            let (request, result) = match report {
                Report::Model(request, result) => (request, result),
                Report::Texture(id, index, name, result) => {
                    if let Some(active) = self
                        .active
                        .as_mut()
                        .filter(|a| a.id == id && id == self.serial)
                    {
                        active.deferred = active.deferred.saturating_sub(1);
                        match result {
                            Ok(image) => {
                                self.device
                                    .renderer
                                    .write()
                                    .callback_resources
                                    .get_mut::<Renderer>()
                                    .unwrap()
                                    .model
                                    .as_mut()
                                    .unwrap()
                                    .replace_image(&self.upload, &active.model, index, image);
                                active.textures += 1;
                            }
                            Err(e) => active.model.missing_textures.push(
                                model_preview::model::MissingTexture {
                                    image: index,
                                    name,
                                    problem: format!("{}  {e:#}", text().invalid_texture),
                                },
                            ),
                        }
                    }
                    if budget.elapsed() >= Duration::from_millis(3) {
                        ctx.request_repaint();
                        break;
                    }
                    continue;
                }
                Report::Image(request, result) => {
                    self.image_loaded(request, result);
                    continue;
                }
            };
            if request.id != self.serial || (self.browser.pending() && !self.browser.scanning()) {
                continue;
            }
            self.loading = false;
            let name = file_name(&request.path);
            match result {
                Ok(opened) => {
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
                        deferred: opened.deferred,
                        warmed: opened.warmed,
                        model: opened.model,
                        name,
                        triangles: opened.triangles,
                        textures: opened.textures,
                        parse_ms: opened.parse_ms,
                        started: request.started,
                        paint_time: Arc::new(AtomicU64::new(0)),
                        sampled: None,
                    };
                    let staged = active.deferred != 0;
                    let first = self.active.is_none();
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
                    if !request.keep || first {
                        self.camera = Camera::default();
                        self.fit();
                    } else {
                        // Keep the same transform even if the animation bar changes height.
                        self.auto_fit = false;
                    }
                    // Always give the mesh a frame, even if multiple texture reports
                    // queued while this window was waiting for a redraw.
                    if staged {
                        ctx.request_repaint();
                        break;
                    }
                }
                Err(error) => {
                    let message = format!("{} {name}\n{}", text().open_error, model_error(&error));
                    if let Some(path) = &self.capture {
                        let _ = std::fs::write(
                            path.with_extension("error.txt"),
                            format!("{message}\n{error:#}"),
                        );
                    }
                    if !request.force {
                        self.active = None;
                        self.playback.playing = false;
                        self.device
                            .renderer
                            .write()
                            .callback_resources
                            .get_mut::<Renderer>()
                            .unwrap()
                            .model = None;
                    } else if let Some(active) = self.active.as_mut() {
                        active.deferred = 0;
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
        if Popup::is_any_open(ctx) {
            return;
        }
        if self.peeking && ctx.input(|i| i.key_pressed(Key::Space)) {
            self.dismiss(ctx);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.missing_open {
                self.missing_open = false;
            } else if self.fullscreen {
                self.toggle_fullscreen(ctx);
            } else if self.strip.pinned && !self.peeking {
                self.strip.pinned = false;
            } else {
                self.dismiss(ctx);
            }
            return;
        }
        if self.missing_open {
            return;
        }
        let (delta, keep) = ctx.input(|i| {
            let last = i
                .events
                .iter()
                .filter_map(|ev| match ev {
                    Event::Key {
                        key: Key::ArrowLeft,
                        pressed: true,
                        ..
                    } => Some(-1),
                    Event::Key {
                        key: Key::ArrowRight,
                        pressed: true,
                        ..
                    } => Some(1),
                    Event::PointerButton {
                        button: PointerButton::Extra1,
                        pressed: true,
                        ..
                    } => Some(-1),
                    Event::PointerButton {
                        button: PointerButton::Extra2,
                        pressed: true,
                        ..
                    } => Some(1),
                    _ => None,
                })
                .sum::<isize>();
            (last, i.modifiers.ctrl)
        });
        if delta != 0 {
            self.browser.step(delta, keep);
        }
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        if pressed(Key::T) && self.browser.files.len() > 1 {
            self.strip.pinned = !self.strip.pinned;
        }
        if pressed(Key::F11) {
            self.toggle_fullscreen(ctx);
        }
        if pressed(Key::F5) {
            self.load_current(true, true);
        }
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

    fn toggle_fullscreen(&mut self, ctx: &Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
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
            .exact_height(56.0)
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

    fn rail(&self, rect: Rect) -> (Rect, f32) {
        let h = ((rect.height() - 141.) / 6.).clamp(26., 56.).floor();
        let width = if h < 46. {
            50.
        } else if Language::current() == Language::Japanese {
            86.
        } else {
            74.
        };
        let inner_h = 6. * h + 40.;
        (
            Rect::from_center_size(
                rect.left_center() + vec2(16. + width / 2., 6.),
                vec2(width, inner_h),
            ),
            h,
        )
    }

    fn tools(&mut self, ui: &mut Ui, rect: Rect) {
        let (rail, h) = self.rail(rect);
        style::surface(ui.painter(), rail, &self.palette, 16);
        ui.interact(rail, ui.id().with("rail"), Sense::click_and_drag());
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rail.shrink(7.))
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.spacing_mut().interact_size.y = h;
                ui.spacing_mut().item_spacing.y = 3.;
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
                let (divider, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
                ui.painter().hline(
                    divider.left() + 6.0..=divider.right() - 6.,
                    divider.center().y,
                    Stroke::new(1., self.palette.line),
                );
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
            },
        );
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
                let strip = if !self.fullscreen && self.active.is_some() {
                    self.strip.layout(ui, rect, self.browser.files.len())
                } else {
                    None
                };
                let reserved = strip
                    .filter(|_| self.strip.pinned)
                    .map_or(0., |r| rect.bottom() - r.top());
                let over_controls = !self.fullscreen
                    && ctx.input(|i| {
                        i.pointer.hover_pos().is_some_and(|pos| {
                            self.rail(rect).0.contains(pos)
                                || strip.is_some_and(|r| r.contains(pos))
                        })
                    });
                let canvas = ui.interact(rect, ui.id().with("canvas"), Sense::drag());
                let delta = canvas.drag_delta();
                if delta != Vec2::ZERO {
                    if canvas.dragged_by(PointerButton::Primary) {
                        self.camera.orbit(Motion::new(delta.x, delta.y));
                        self.auto_fit = false;
                    } else if canvas.dragged_by(PointerButton::Secondary)
                        || canvas.dragged_by(PointerButton::Middle)
                    {
                        self.camera.pan(
                            Motion::new(delta.x, delta.y),
                            (rect.height() - reserved).max(1.),
                        );
                        self.auto_fit = false;
                    }
                }
                if canvas.hovered() && !over_controls {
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
                    )
                    .reserve_bottom(reserved / rect.height().max(1.)),
                    mode: self.mode,
                    first_frame,
                };
                ui.painter()
                    .add(egui_wgpu::Callback::new_paint_callback(rect, draw));

                if self.fullscreen
                    && ctx.input(|i| {
                        i.pointer
                            .hover_pos()
                            .is_some_and(|pt| pt.y < rect.top() + 56. && pt.x > rect.right() - 78.)
                    })
                {
                    let button =
                        Rect::from_min_size(rect.right_top() + vec2(-54., 12.), Vec2::splat(38.));
                    style::surface(ui.painter(), button, &self.palette, 10);
                    if self
                        .palette
                        .button_at(
                            ui,
                            "leave-full",
                            button,
                            Some(Icon::ExitFullscreen),
                            "",
                            false,
                            true,
                        )
                        .on_hover_text(text().leave_full)
                        .clicked()
                    {
                        self.toggle_fullscreen(ctx);
                    }
                } else if !self.fullscreen {
                    self.tools(ui, rect);
                    if let Some(selected) = self.palette.orientation(ui, rect, &self.camera) {
                        self.view(selected);
                        ctx.request_repaint();
                    }
                    if let Some(strip) = strip {
                        self.strip
                            .paint(ui, strip, &self.palette, &mut self.browser);
                    }
                }
                if self.active.is_none() && !self.loading && self.palette.empty(ui, rect).clicked()
                {
                    self.dialog();
                }

                if self.loading || self.browser.pending() {
                    let width = rect.width() * 0.31;
                    let t = ctx.input(|i| i.time as f32);
                    let x = rect.left() + (rect.width() - width) * (0.5 + 0.5 * (t * 5.).sin());
                    ui.painter().rect_filled(
                        Rect::from_min_size(pos2(x, rect.top()), vec2(width, 2.)),
                        1,
                        self.palette.accent,
                    );
                    ctx.request_repaint_after(Duration::from_millis(25));
                }
                if let Some((error, message)) = &self.notice {
                    let pos = pos2(
                        rect.left() + if self.fullscreen { 18. } else { 114. },
                        strip.map_or(rect.bottom(), |r| r.top()) - 18.,
                    );
                    self.palette.notice(
                        ui.painter(),
                        pos,
                        message,
                        *error,
                        rect.right() - pos.x - 18.0,
                    );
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
        if self.browser.scanning()
            || self.browser.pending()
            || !self.strip.ready()
            || self.loading
            || self.image_busy.is_some()
            || self.active.as_ref().is_some_and(|a| a.deferred != 0)
        {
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
                    "warmed":active.warmed,
                    "thumbnails":self.strip.rendered(),
                    "startup_to_frame_ms": active.started.saturating_duration_since(self.process_started).as_secs_f64()*1000.+sample as f64/1000.,
                    "position":self.browser.index+1,
                    "files":self.browser.files.len(),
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
                    "device_type":format!("{:?}",adapter.device_type),
                    "software":adapter.device_type==wgpu::DeviceType::Cpu,
                    "samples":crate::render::samples(adapter.device_type==wgpu::DeviceType::Cpu),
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
        #[cfg(windows)]
        {
            self.commands(ctx);
            self.sync_options();
        }
        if self.quitting || self.hidden {
            return;
        }
        self.refresh_appearance(ctx);
        self.incoming(ctx);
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
        if let Some((keep, force)) = self.browser.poll(ctx) {
            self.load_current(keep, force);
        }
        if self.preload
            && !self.loading
            && !self.browser.pending()
            && !self.browser.scanning()
            && self.browser.path().is_some()
        {
            let key = (self.serial, self.browser.files.len());
            if self.warmed_for != Some(key) {
                self.warmed_for = Some(key);
                self.loader.ahead.warm(self.browser.neighbors());
            }
        }
        if self.playback.playing {
            let delta = ctx.input(|input| input.stable_dt.min(0.1));
            self.playback.advance(delta, self.duration());
        }
        if !self.fullscreen {
            self.toolbar(ctx);
        }
        if !self.fullscreen
            && (ctx.content_rect().height() >= 465.0
                || self
                    .active
                    .as_ref()
                    .is_none_or(|a| a.model.clips.is_empty()))
        {
            self.status(ctx);
        }
        if !self.fullscreen {
            self.animation_bar(ctx);
        }
        self.viewport(ctx);
        self.texture_window(ctx);
        #[cfg(windows)]
        self.settings.show(ctx, &self.palette, &self.loader.cache);
        #[cfg(windows)]
        self.sync_options();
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
