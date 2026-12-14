use std::sync::mpsc;

use anyhow::Result;
use eframe::egui::*;
use model_preview::import::{MODEL_EXTENSIONS, TextureCache};

use super::{Icon, Palette, glyph};
use crate::shell;

pub struct SettingsPanel {
    pub open: bool,
    state: shell::Settings,
    feedback: Option<(bool, String)>,
    refresh: Option<(usize, mpsc::Receiver<Result<usize>>)>,
}

const MIB: usize = 1024 * 1024;

impl SettingsPanel {
    pub fn new(cache: &TextureCache, open: bool) -> Self {
        let state = shell::settings();
        cache.set_limit(state.cache_mb as usize * MIB);
        Self {
            open,
            state,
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
            Ok(()) if ext.is_none() && !enabled => Some((
                false,
                "已停止生成预览图。Windows 可能仍显示以前缓存的图片。".into(),
            )),
            Ok(()) => None,
        };
        self.state = shell::settings();
    }

    fn refresh_files(&mut self, ctx: &Context) {
        let Some(paths) = rfd::FileDialog::new()
            .set_title("选择需要重新生成预览图的模型")
            .add_filter("三维模型", MODEL_EXTENSIONS)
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
                Ok(Ok(n)) if n == *total => (false, format!("已刷新 {n} 个模型的预览图。")),
                Ok(Ok(n)) => (
                    true,
                    format!("已刷新 {n} / {total} 个。请检查文件大小、外部依赖和格式。"),
                ),
                Ok(Err(e)) => (true, format!("{e:#}")),
                Err(mpsc::TryRecvError::Disconnected) => {
                    (true, "预览图刷新任务已中断。".to_owned())
                }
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
        let frame = Frame::window(&ctx.style())
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(16)
            .inner_margin(22);
        let modal = Modal::new(Id::new("settings-panel"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((size.x - 76.0).clamp(310.0, 500.0));
                ui.set_max_height((size.y - 74.0).max(200.0));
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(29.0), Sense::hover());
                    glyph(ui.painter(), icon.center(), 11.0, Icon::Settings, p.accent);
                    ui.label(RichText::new("设置").size(21.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("×").size(18.0))
                            .on_hover_text("关闭设置（Esc）")
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                });
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .max_height((size.y - 124.0).max(150.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = if size.y >= 560.0 { 10.0 } else { 7.0 };
                        if !self.state.installed {
                            ui.label(
                                RichText::new(concat!(
                                    "安装 ",
                                    env!("CARGO_PKG_VERSION"),
                                    " 后可管理文件关联和资源管理器预览图。"
                                ))
                                .color(p.accent),
                            );
                        }
                        self.associations(ui, p);
                        self.previews(ui, p);
                        self.cache_settings(ui, p, cache);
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

    fn associations(&mut self, ui: &mut Ui, p: &Palette) {
        heading(ui, "文件关联", p, |ui| {
            if ui
                .add_enabled(self.state.installed, Button::new("默认应用  ↗"))
                .on_hover_text("打开 Windows 默认应用设置")
                .clicked()
                && let Err(e) = shell::default_apps()
            {
                self.feedback = Some((true, e.to_string()));
            }
        });
        hint(
            ui,
            "勾选要加入「打开方式」的格式。要设为双击打开，请在 Windows 中选择默认应用。",
            p,
        );
        ui.add_enabled_ui(self.state.installed, |ui| {
            ui.horizontal(|ui| {
                let n = MODEL_EXTENSIONS.len() as f32;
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
        heading(ui, "资源管理器预览图", p, |ui| {
            ui.add_enabled_ui(self.state.installed && !busy, |ui| {
                let (r, response) = ui.allocate_exact_size(vec2(42.0, 23.0), Sense::click());
                response.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        ui.is_enabled(),
                        on,
                        "资源管理器预览图",
                    )
                });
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
                if response
                    .on_hover_text("在大图标和超大图标视图中显示模型")
                    .clicked()
                {
                    self.register(None, !on);
                }
                let label = if !self.state.installed {
                    "未安装"
                } else if on {
                    "已开启"
                } else {
                    "已关闭"
                };
                hint(ui, label, p);
            });
        });
        hint(
            ui,
            "在大图标和超大图标中显示模型。glTF 须内嵌网格，PLY 须包含多边形面。",
            p,
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    on && !busy,
                    Button::new(if busy {
                        "正在刷新…"
                    } else {
                        "选择文件刷新"
                    }),
                )
                .clicked()
            {
                self.refresh_files(ui.ctx());
            }
            if on {
                let count = self.state.preview_count;
                let total = MODEL_EXTENSIONS.len();
                let suffix = if count < total {
                    " · 其他格式保留原处理器"
                } else {
                    ""
                };
                hint(ui, &format!("已注册 {count} / {total} 种格式{suffix}"), p);
            }
        });
    }

    fn cache_settings(&mut self, ui: &mut Ui, p: &Palette, cache: &TextureCache) {
        let label = |n| {
            if n == 0 {
                "关闭".into()
            } else {
                format!("{n} MiB")
            }
        };
        let mut limit = self.state.cache_mb;
        heading(ui, "贴图缓存", p, |ui| {
            ComboBox::from_id_salt("texture-limit")
                .width(98.0)
                .selected_text(label(limit))
                .show_ui(ui, |ui| {
                    for size in shell::CACHE_OPTIONS {
                        ui.selectable_value(&mut limit, size, label(size));
                    }
                });
            hint(ui, "内存上限", p);
        });
        if limit != self.state.cache_mb {
            match shell::set_cache_mb(limit) {
                Ok(()) => {
                    self.state.cache_mb = limit;
                    cache.set_limit(limit as usize * MIB);
                    self.feedback = None;
                }
                Err(e) => self.feedback = Some((true, format!("无法保存缓存设置。{e}"))),
            }
        }
        hint(
            ui,
            "重复打开模型时复用已解码的贴图。关闭程序后自动释放，不占硬盘。",
            p,
        );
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
            hint(ui, &format!("{count} 张贴图  ·  已用 {mb:.1} MiB"), p);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(count > 0, Button::new("清空缓存")).clicked() {
                    cache.clear();
                    self.feedback = Some((
                        false,
                        "贴图缓存已清空。当前模型仍会使用已载入的贴图。".into(),
                    ));
                }
            });
        });
    }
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
                state: shell::Settings {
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
            for ext in MODEL_EXTENSIONS {
                let name = super::super::format_label(ext);
                assert!(visible(&out, &name).is_some(), "{name}");
            }
            assert!(visible(&out, "资源管理器预览图").is_some());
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
            let pos = visible(&out, "清空缓存").expect("clear button clipped");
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
}
