use model_preview::i18n::{Language, text};
use std::sync::mpsc;

use anyhow::Result;
use eframe::egui::*;
use model_preview::import::{MODEL_EXTENSIONS, TextureCache};

use super::{Icon, Palette, glyph};
use crate::shell;

pub struct SettingsPanel {
    pub open: bool,
    pub(super) state: shell::Settings,
    adapter: wgpu::AdapterInfo,
    gpu_at_launch: bool,
    feedback: Option<(bool, String)>,
    refresh: Option<(usize, mpsc::Receiver<Result<usize>>)>,
}

const MIB: usize = 1024 * 1024;

impl SettingsPanel {
    pub fn new(
        cache: &TextureCache,
        adapter: wgpu::AdapterInfo,
        gpu_at_launch: bool,
        open: bool,
    ) -> Self {
        let mut state = shell::settings();
        state.gpu_acceleration = gpu_at_launch;
        cache.set_limit(state.cache_mb as usize * MIB);
        Self {
            open,
            state,
            adapter,
            gpu_at_launch,
            feedback: None,
            refresh: None,
        }
    }

    pub fn open(&mut self, cache: &TextureCache) {
        self.state = shell::settings();
        cache.set_limit(self.state.cache_mb as usize * MIB);
        self.feedback = None;
        self.open = true;
    }

    fn register(&mut self, ext: Option<&str>, enabled: bool) {
        self.feedback = match shell::change_registration(ext, enabled) {
            Err(e) => Some((true, format!("{e:#}"))),
            Ok(()) if ext.is_none() && !enabled => Some((false, text().disabled_hint.into())),
            Ok(()) => None,
        };
        self.state = shell::settings();
    }

    fn refresh_files(&mut self, ctx: &Context) {
        let Some(paths) = rfd::FileDialog::new()
            .set_title(text().choose_refresh)
            .add_filter(text().models, MODEL_EXTENSIONS)
            .pick_files()
            .filter(|v| !v.is_empty())
        else {
            return;
        };
        let count = paths.len();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("thumbnail-refresh".into())
            .spawn(move || {
                let _ = tx.send(shell::refresh_previews(&paths));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.refresh = Some((count, rx));
                self.feedback = None;
            }
            Err(e) => self.feedback = Some((true, e.to_string())),
        }
    }

    fn poll(&mut self) {
        if let Some((total, receiver)) = &self.refresh {
            let result = match receiver.try_recv() {
                Ok(Ok(n)) if n == *total => (false, format!("{}  {n}", text().refreshed)),
                Ok(Ok(n)) => (
                    true,
                    format!(
                        "{}  {n} / {total}   {}",
                        text().refreshed,
                        text().check_files
                    ),
                ),
                Ok(Err(e)) => (true, format!("{e:#}")),
                Err(mpsc::TryRecvError::Disconnected) => (true, text().interrupted.to_owned()),
                Err(mpsc::TryRecvError::Empty) => return,
            };
            self.feedback = Some(result);
            self.refresh = None;
        }
    }

    pub fn show(&mut self, ctx: &Context, p: &Palette, cache: &TextureCache) {
        if !self.open {
            return;
        }
        self.poll();
        let size = ctx.content_rect().size();
        let compact = size.y < 560.0;
        let frame = Frame::window(&ctx.style())
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(16)
            .inner_margin(if compact { 16 } else { 22 });
        let modal = Modal::new(Id::new("settings-panel"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((size.x - 76.0).clamp(310.0, 500.0));
                ui.set_max_height((size.y - if compact { 54. } else { 74. }).max(200.0));
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(29.0), Sense::hover());
                    glyph(ui.painter(), icon.center(), 11.0, Icon::Settings, p.accent);
                    ui.label(RichText::new(text().settings).size(21.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("×").size(18.0))
                            .on_hover_text(text().close_settings)
                            .clicked()
                        {
                            self.open = false;
                        }
                        self.language(ui);
                    });
                });
                ui.add_space(if compact { 2.0 } else { 6.0 });
                ScrollArea::vertical()
                    .max_height((size.y - if compact { 98. } else { 124. }).max(150.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = if compact { 4.0 } else { 10.0 };
                        self.graphics(ui, p);
                        if !self.state.installed {
                            ui.label(RichText::new(text().install).color(p.accent));
                        }
                        self.associations(ui, p);
                        self.previews(ui, p);
                        self.cache_settings(ui, p, cache);
                        self.browsing(ui, p);
                        if let Some((error, message)) = &self.feedback {
                            ui.label(RichText::new(message).color(if *error {
                                p.error
                            } else {
                                p.accent
                            }));
                        }
                    });
            });
        if modal.should_close() {
            self.open = false;
        }
    }

    fn graphics(&mut self, ui: &mut Ui, p: &Palette) {
        let on = self.state.gpu_acceleration;
        let software = self.adapter.device_type == wgpu::DeviceType::Cpu;
        let api = match self.adapter.backend {
            wgpu::Backend::Vulkan => "Vulkan",
            wgpu::Backend::Dx12 => "DirectX 12",
            _ => "wgpu",
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(text().gpu_acceleration).size(16.).strong())
                .on_hover_text(text().gpu_hint);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if switch(ui, p, text().gpu_acceleration, on)
                    .on_hover_text(text().gpu_hint)
                    .clicked()
                {
                    match shell::set_gpu_acceleration(!on) {
                        Ok(()) => {
                            self.state.gpu_acceleration = !on;
                            self.feedback = None;
                            ui.ctx().request_repaint();
                        }
                        Err(e) => {
                            self.feedback = Some((true, format!("{} {e}", text().gpu_save_failed)))
                        }
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.separator();
                    Frame::new()
                        .fill(if software { p.hover } else { p.active })
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(if software { "CPU" } else { api })
                                    .size(12.)
                                    .color(if software { p.text } else { p.accent }),
                            );
                        });
                    if software {
                        hint(ui, api, p);
                    }
                    ui.add(
                        Label::new(RichText::new(&self.adapter.name).size(13.).color(p.dim))
                            .truncate(),
                    )
                    .on_hover_text(&self.adapter.name);
                });
            });
        });
        if self.state.gpu_acceleration != self.gpu_at_launch {
            hint(ui, text().gpu_restart, p);
        } else if on && software {
            hint(ui, text().gpu_fallback, p);
        }
    }

    fn browsing(&mut self, ui: &mut Ui, p: &Palette) {
        heading(ui, text().browsing, p, |_| {});
        let mut prefs = self.state.browsing;
        ui.columns(2, |col| {
            col[0].checkbox(&mut prefs.preload, text().preload);
            col[0].checkbox(&mut prefs.resident, text().resident);
            col[1].checkbox(&mut prefs.watch, text().auto_refresh);
            col[1].checkbox(&mut prefs.peek, text().peek);
        });
        hint(ui, text().browse_hint, p);
        if prefs != self.state.browsing {
            match prefs.save() {
                Ok(()) => {
                    self.state.browsing = prefs;
                    self.feedback = None;
                }
                Err(e) => self.feedback = Some((true, e.to_string())),
            }
        }
    }

    fn language(&mut self, ui: &mut Ui) {
        let mut selected = self.state.language;
        let response = ComboBox::from_id_salt("interface-language")
            .width(172.0)
            .selected_text(selected.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, shell::LanguageChoice::Auto, text().auto);
                for lang in Language::ALL {
                    ui.selectable_value(
                        &mut selected,
                        shell::LanguageChoice::Manual(lang),
                        lang.name(),
                    );
                }
            });
        response.response.on_hover_text(text().language);
        if selected != self.state.language {
            self.state.language = selected;
            selected.resolve().activate();
            self.feedback = shell::set_language(selected)
                .err()
                .map(|e| (true, format!("{} {e}", text().language_fail)));
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Title(text().title.into()));
            super::style::install_fonts(ui.ctx());
            ui.ctx().request_repaint();
        }
        ui.label(text().language);
    }

    fn associations(&mut self, ui: &mut Ui, p: &Palette) {
        heading(ui, text().associations, p, |ui| {
            if ui
                .add_enabled(self.state.installed, Button::new(text().defaults))
                .on_hover_text(text().defaults_tip)
                .clicked()
                && let Err(e) = shell::default_apps()
            {
                self.feedback = Some((true, e.to_string()));
            }
        });
        hint(ui, text().association_hint, p);
        ui.add_enabled_ui(self.state.installed, |ui| {
            ui.horizontal_wrapped(|ui| {
                let n = MODEL_EXTENSIONS.len().min(5) as f32;
                let width =
                    ((ui.available_width() - (n - 1.0) * ui.spacing().item_spacing.x) / n).floor();
                for (idx, &ext) in MODEL_EXTENSIONS.iter().enumerate() {
                    let on = self.state.formats[idx];
                    let name = super::format_label(ext);
                    let (r, button) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
                    button.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, &name)
                    });
                    let focus = button.hovered() || button.has_focus();
                    let edge = if focus {
                        p.accent
                    } else if on {
                        p.active_line
                    } else {
                        p.line
                    };
                    let fill = if on {
                        p.active
                    } else if focus {
                        p.hover
                    } else {
                        p.field
                    };
                    ui.painter()
                        .rect(r, 7, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
                    let mark = r.center() - vec2(18.0, 0.0);
                    if on {
                        ui.painter().add(Shape::line(
                            vec![
                                mark + vec2(-5., 0.),
                                mark + vec2(-1.5, 3.5),
                                mark + vec2(5., -4.),
                            ],
                            Stroke::new(1.8, p.accent),
                        ));
                    } else {
                        ui.painter().rect_stroke(
                            Rect::from_center_size(mark, Vec2::splat(11.0)),
                            3,
                            Stroke::new(1.0, p.dim),
                            StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        r.center() + vec2(9.0, 0.0),
                        Align2::CENTER_CENTER,
                        name,
                        FontId::proportional(13.0),
                        if on { p.accent } else { p.dim },
                    );
                    if button.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.register(Some(ext), !on);
                    }
                }
            });
        });
    }

    fn previews(&mut self, ui: &mut Ui, p: &Palette) {
        let on = self.state.thumbnails;
        let busy = self.refresh.is_some();
        heading(ui, text().previews, p, |ui| {
            ui.add_enabled_ui(self.state.installed && !busy, |ui| {
                if switch(ui, p, text().previews, on)
                    .on_hover_text(text().previews_tip)
                    .clicked()
                {
                    self.register(None, !on);
                }
                let label = if !self.state.installed {
                    text().not_installed
                } else if on {
                    text().enabled
                } else {
                    text().disabled
                };
                hint(ui, label, p);
            });
        });
        hint(ui, text().previews_hint, p);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    on && !busy,
                    Button::new(if busy {
                        text().refreshing
                    } else {
                        text().refresh
                    }),
                )
                .clicked()
            {
                self.refresh_files(ui.ctx());
            }
            if on {
                let count = self.state.preview_count;
                let total = MODEL_EXTENSIONS.len();
                let suffix = if count < total { text().preserved } else { "" };
                hint(
                    ui,
                    &format!("{} {count} / {total}{suffix}", text().registered),
                    p,
                );
            }
        });
    }

    fn cache_settings(&mut self, ui: &mut Ui, p: &Palette, cache: &TextureCache) {
        let label = |n| {
            if n == 0 {
                text().off.into()
            } else {
                format!("{n} MiB")
            }
        };
        let mut limit = self.state.cache_mb;
        heading(ui, text().cache, p, |ui| {
            ComboBox::from_id_salt("texture-limit")
                .width(98.0)
                .selected_text(label(limit))
                .show_ui(ui, |ui| {
                    for size in shell::CACHE_OPTIONS {
                        ui.selectable_value(&mut limit, size, label(size));
                    }
                });
            hint(ui, text().memory, p);
        });
        if limit != self.state.cache_mb {
            match shell::set_cache_mb(limit) {
                Ok(()) => {
                    self.state.cache_mb = limit;
                    cache.set_limit(limit as usize * MIB);
                    self.feedback = None;
                }
                Err(e) => self.feedback = Some((true, format!("{} {e}", text().save_failed))),
            }
        }
        hint(ui, text().cache_hint, p);
        let (count, bytes) = cache.usage();
        let mb = bytes as f32 / MIB as f32;
        let fraction = mb / self.state.cache_mb.max(1) as f32;
        ui.add(
            ProgressBar::new(fraction)
                .fill(p.accent)
                .corner_radius(3)
                .desired_height(5.0),
        );
        ui.horizontal(|ui| {
            hint(
                ui,
                &format!("{} {count}  ·  {mb:.1} MiB", text().tex_count),
                p,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(count > 0, Button::new(text().clear))
                    .clicked()
                {
                    cache.clear();
                    self.feedback = Some((false, text().cleared.into()));
                }
            });
        });
    }
}

fn switch(ui: &mut Ui, p: &Palette, label: &str, on: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(42.0, 23.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, label));
    let (fill, knob) = if on {
        p.play_button(response.hovered())
    } else {
        (p.track, p.panel)
    };
    let stroke = if response.has_focus() || response.hovered() {
        Stroke::new(1.0, p.accent)
    } else {
        Stroke::NONE
    };
    ui.painter().rect(r, 12, fill, stroke, StrokeKind::Inside);
    let x = if on {
        r.right() - 11.5
    } else {
        r.left() + 11.5
    };
    ui.painter().circle_filled(pos2(x, r.center().y), 8.0, knob);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn heading(ui: &mut Ui, name: &str, p: &Palette, control: impl FnOnce(&mut Ui)) {
    ui.add_space(3.0);
    ui.separator();
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(16.0).strong().color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn hint(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(RichText::new(text).size(13.0).color(p.dim));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(output: &FullOutput, label: &str) -> Option<Pos2> {
        output.shapes.iter().find_map(|shape| {
            if let Shape::Text(text) = &shape.shape
                && text.galley.text() == label
            {
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                if shape.clip_rect.contains_rect(rect) {
                    return Some(rect.center());
                }
            }
            None
        })
    }

    #[test]
    fn cache_and_format_controls_are_reachable_at_normal_and_minimum_window_sizes() {
        for lang in Language::ALL {
            lang.activate();
            for (size, installed) in [(vec2(1280., 800.), true), (vec2(620., 420.), false)] {
                let ctx = Context::default();
                super::super::style::install(&ctx);
                let palette = Palette::new(Default::default());
                let cache = TextureCache::default();
                cache.set_limit(128 * MIB);
                cache
                    .load(
                        include_bytes!("../../assets/model-quicklook.png"),
                        "logo.png",
                    )
                    .unwrap();
                let mut panel = SettingsPanel {
                    open: true,
                    gpu_at_launch: true,
                    adapter: wgpu::AdapterInfo {
                        name: "Example Graphics".into(),
                        vendor: 0,
                        device: 0,
                        device_type: if installed {
                            wgpu::DeviceType::DiscreteGpu
                        } else {
                            wgpu::DeviceType::Cpu
                        },
                        backend: if installed {
                            wgpu::Backend::Vulkan
                        } else {
                            wgpu::Backend::Dx12
                        },
                        driver: String::new(),
                        driver_info: String::new(),
                    },
                    state: shell::Settings {
                        gpu_acceleration: true,
                        language: shell::LanguageChoice::Manual(lang),
                        browsing: Default::default(),
                        installed,
                        thumbnails: installed,
                        cache_mb: 128,
                        preview_count: if installed { MODEL_EXTENSIONS.len() } else { 0 },
                        formats: vec![installed; MODEL_EXTENSIONS.len()],
                    },
                    feedback: None,
                    refresh: None,
                };
                let mut frame = |events| {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        },
                        |ctx| panel.show(ctx, &palette, &cache),
                    )
                };
                for _ in 0..3 {
                    frame(vec![]);
                }
                let mut out = frame(vec![]);
                assert!(visible(&out, Language::current().name()).is_some());
                assert!(visible(&out, "Example Graphics").is_some());
                assert!(visible(&out, text().gpu_acceleration).is_some());
                assert_eq!(visible(&out, "CPU").is_some(), !installed);
                assert_eq!(visible(&out, text().gpu_fallback).is_some(), !installed);
                assert!(visible(&out, if installed { "Vulkan" } else { "DirectX 12" }).is_some());
                for ext in MODEL_EXTENSIONS {
                    let name = super::super::format_label(ext);
                    assert!(visible(&out, &name).is_some(), "{name}");
                }
                assert!(visible(&out, text().previews).is_some());
                if size.y < 500. {
                    frame(vec![
                        Event::PointerMoved((size * 0.5).to_pos2()),
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Point,
                            delta: vec2(0., -430.),
                            modifiers: Modifiers::NONE,
                        },
                    ]);
                    for _ in 0..8 {
                        out = frame(vec![]);
                    }
                }
                let pos = visible(&out, text().clear).expect("clear button clipped");
                for pressed in [true, false] {
                    frame(vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]);
                }
                assert_eq!(cache.usage(), (0, 0));
            }
        }
        Language::English.activate();
    }
}
