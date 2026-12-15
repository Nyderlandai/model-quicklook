use super::{
    Icon, Palette,
    browse::Browser,
    file_name,
    style::{glyph, surface},
};
use eframe::egui::*;
use model_preview::{i18n::text, thumbnail};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn preview(path: &Path) -> Option<ColorImage> {
    if !super::read_ahead::local_file(path) {
        return None;
    }
    let f = std::fs::File::open(path).ok()?;
    let limit = thumbnail::MAX_FILE_BYTES as u64;
    if f.metadata().ok()?.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(limit + 1).read_to_end(&mut bytes).ok()?;
    let img = super::loader::guarded(|| thumbnail::render(&bytes, 128)).ok()?;
    let edge = img.edge as usize;
    let pixels = img
        .bgra
        .chunks_exact(4)
        .map(|p| Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3]))
        .collect();
    Some(ColorImage::new([edge, edge], pixels))
}

type Batch = (u64, Vec<PathBuf>);
type Ready = (u64, PathBuf, Option<ColorImage>);

pub(super) struct Strip {
    pub pinned: bool,
    until: Option<Instant>,
    generation: Arc<AtomicU64>,
    tx: mpsc::Sender<Batch>,
    rx: mpsc::Receiver<Ready>,
    images: HashMap<PathBuf, Option<TextureHandle>>,
    visible: Vec<PathBuf>,
}

impl Strip {
    pub fn new(ctx: Context, pinned: bool) -> anyhow::Result<Self> {
        let (tx, requests) = mpsc::channel::<Batch>();
        let (output, rx) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let latest = generation.clone();
        std::thread::Builder::new()
            .name("filmstrip".into())
            .spawn(move || {
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::System::Threading::*;
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                while let Ok(mut job) = requests.recv() {
                    for newer in requests.try_iter() {
                        job = newer;
                    }
                    for path in job.1 {
                        if job.0 != latest.load(Ordering::Acquire) {
                            break;
                        }
                        let image = preview(&path);
                        if output.send((job.0, path, image)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            })?;
        Ok(Self {
            pinned,
            until: None,
            generation,
            tx,
            rx,
            images: HashMap::new(),
            visible: Vec::new(),
        })
    }

    pub fn reset(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.visible.clear();
        self.images.clear();
    }

    pub fn rendered(&self) -> usize {
        self.images.values().flatten().count()
    }

    pub fn ready(&self) -> bool {
        self.visible.iter().all(|p| self.images.contains_key(p))
    }

    fn request(&mut self, ctx: &Context, paths: &[PathBuf]) {
        if self.visible != paths {
            let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
            self.images.retain(|path, _| paths.contains(path));
            self.visible = paths.to_vec();
            let mut files: Vec<_> = paths
                .iter()
                .filter(|p| !self.images.contains_key(*p))
                .cloned()
                .collect();
            files.sort_by_key(|p| {
                paths
                    .iter()
                    .position(|f| f == p)
                    .unwrap()
                    .abs_diff(paths.len() / 2)
            });
            let _ = self.tx.send((id, files));
        }
        while let Ok((id, path, image)) = self.rx.try_recv() {
            if id == self.generation.load(Ordering::Acquire) {
                let texture =
                    image.map(|i| ctx.load_texture("model-preview", i, TextureOptions::LINEAR));
                self.images.insert(path, texture);
            }
        }
    }

    pub fn layout(&mut self, ui: &Ui, viewport: Rect, count: usize) -> Option<Rect> {
        if count < 2 {
            return None;
        }
        let compact = viewport.height() < 440.;
        let tile = if compact { 74. } else { 96. };
        let width = (viewport.width() - if compact { 150. } else { 222. }).max(264.);
        let n = (((width - 80.) / tile).floor() as usize)
            .clamp(2, 7)
            .min(count);
        let size = vec2(tile * n as f32 + 80., if compact { 84. } else { 108. });
        let rect =
            Rect::from_center_size(viewport.center_bottom() - vec2(0., size.y / 2. + 14.), size);
        let ctx = ui.ctx();
        let now = Instant::now();
        let hot = ctx.input(|i| {
            i.pointer.hover_pos().is_some_and(|p| {
                let zone = if self.until.is_some_and(|t| t > now) || self.pinned {
                    rect.expand(12.)
                } else {
                    Rect::from_min_max(
                        pos2(rect.left(), viewport.bottom() - 30.),
                        pos2(rect.right(), viewport.bottom()),
                    )
                };
                zone.contains(p) && !i.pointer.any_down()
            })
        });
        if hot {
            self.until = Some(now + Duration::from_millis(350));
        }
        if !self.pinned && self.until.is_none_or(|t| t <= now) {
            if !self.visible.is_empty() && !self.ready() {
                self.reset();
            }
            return None;
        }
        if !self.pinned && !hot {
            ctx.request_repaint_after(self.until.unwrap().saturating_duration_since(now));
        }
        Some(rect)
    }

    pub fn paint(&mut self, ui: &Ui, rect: Rect, p: &Palette, browser: &mut Browser) {
        let px = if rect.height() < 100. { 74. } else { 96. };
        let count = (((rect.width() - 80.) / px).round() as usize).min(browser.files.len());
        let start = browser
            .index
            .saturating_sub(count / 2)
            .min(browser.files.len() - count);
        let paths = &browser.files[start..start + count];
        self.request(ui.ctx(), paths);
        let painter = ui.painter();
        surface(painter, rect, p, 16);
        let mut step = 0;
        let mut pick = None;
        let keep = ui.input(|i| i.modifiers.ctrl);
        let hit = ui.interact(rect, ui.id().with("strip-bg"), Sense::click_and_drag());
        if hit.contains_pointer() {
            let scroll = ui.input(|i| i.raw_scroll_delta);
            if scroll.y.abs() > 1. || scroll.x.abs() > 1. {
                step = if scroll.y + scroll.x > 0. { -1 } else { 1 };
            }
        }
        for (delta, x, icon, name) in [
            (-1, rect.left() + 20., Icon::Previous, text().previous),
            (1, rect.right() - 20., Icon::Next, text().next_model),
        ] {
            let enabled = if delta < 0 {
                browser.index > 0
            } else {
                browser.index + 1 < browser.files.len()
            };
            let r = Rect::from_center_size(pos2(x, rect.center().y), vec2(32., 44.));
            if p.button_at(
                ui,
                if delta < 0 {
                    "strip-back"
                } else {
                    "strip-next"
                },
                r,
                Some(icon),
                "",
                false,
                enabled,
            )
            .on_hover_text(name)
            .clicked()
            {
                step = delta;
            }
        }
        for (j, path) in paths.iter().enumerate() {
            let index = j + start;
            let selected = index == browser.index;
            let center = pos2(rect.left() + 40. + px * (j as f32 + 0.5), rect.center().y);
            let tile = Rect::from_center_size(center, vec2(px - 6., rect.height() - 18.));
            let name = file_name(path);
            let button = ui.interact(tile, ui.id().with(("thumb", index)), Sense::click());
            button.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, &name));
            let hover = button.hovered() || button.has_focus();
            painter.rect(
                tile,
                10,
                if selected {
                    p.active
                } else if hover {
                    p.hover
                } else {
                    p.field
                },
                Stroke::new(
                    if selected { 1.7 } else { 1. },
                    if selected || hover { p.accent } else { p.line },
                ),
                StrokeKind::Inside,
            );
            let edge = tile.height() - 24.;
            let image = Rect::from_center_size(center - vec2(0., 9.), Vec2::splat(edge));
            match self.images.get(path) {
                Some(Some(t)) => {
                    painter.image(
                        t.id(),
                        image,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                _ => {
                    glyph(painter, image.center(), 12., Icon::Cube, p.dim);
                }
            };
            let label = path.file_stem().unwrap_or_default().to_string_lossy();
            let font = FontId::proportional(11.5);
            let mut job = eframe::egui::text::LayoutJob::simple_singleline(
                label.into_owned(),
                font,
                if selected { p.accent } else { p.text },
            );
            job.wrap.max_width = tile.width() - 10.;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = painter.layout_job(job);
            painter.galley(
                tile.center_bottom() - vec2(galley.size().x / 2., 19.),
                galley,
                p.text,
            );
            if button
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(name)
                .clicked()
            {
                pick = Some(index);
            }
        }
        if let Some(index) = pick {
            browser.choose(index, keep);
        } else if step != 0 {
            browser.step(step, keep);
        }
        if pick.is_some() || step != 0 {
            ui.ctx().request_repaint();
        }
    }
}
