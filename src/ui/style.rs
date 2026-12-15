use model_preview::i18n::text;
use std::{path::PathBuf, sync::Arc};

use eframe::egui::*;
use glam::Vec3;
use model_preview::{
    camera::{Camera, View},
    playback::Playback,
};

use super::palette::{Palette, mix};

pub fn install_fonts(ctx: &Context) {
    use model_preview::i18n::Language;
    let mut fonts = FontDefinitions::default();
    let mut append = |name: &str, data: FontData| {
        fonts.font_data.insert(name.into(), Arc::new(data));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.into());
        }
    };
    // The small bundled subsets also cover the language menu on systems
    // without East Asian optional fonts. Prefer the active region's glyphs.
    let sc = (
        "sc",
        include_bytes!("../../assets/fonts/QuicklookUI-SC.otf").as_slice(),
    );
    let jp = (
        "jp",
        include_bytes!("../../assets/fonts/QuicklookUI-JP.otf").as_slice(),
    );
    let kr = (
        "kr",
        include_bytes!("../../assets/fonts/QuicklookUI-KR.otf").as_slice(),
    );
    let (subsets, names) = match Language::current() {
        Language::Japanese => ([jp, sc, kr], ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]),
        Language::Korean => ([kr, sc, jp], ["malgun.ttf", "gulim.ttc", "msyh.ttc"]),
        _ => ([sc, jp, kr], ["msyh.ttc", "msyh.ttf", "simhei.ttf"]),
    };
    for (key, bytes) in subsets {
        append(key, FontData::from_static(bytes));
    }
    if let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        for name in names {
            if let Ok(data) = std::fs::read(windows.join("Fonts").join(name)) {
                append("system-cjk", FontData::from_owned(data));
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
}

pub fn install(ctx: &Context) {
    install_fonts(ctx);
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.interact_size.y = 28.0;
            style.spacing.item_spacing = vec2(6.0, 5.0);
            style.spacing.button_padding = vec2(8.0, 4.0);
            style.animation_time = 0.0;
        });
    }
}

pub fn apply_appearance(ctx: &Context, colors: &Palette) {
    let mode = colors.appearance.mode;
    let mut visuals = match mode {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    visuals.window_fill = colors.panel;
    visuals.panel_fill = colors.field;
    visuals.extreme_bg_color = colors.field;
    visuals.override_text_color = Some(colors.text);
    visuals.window_stroke = Stroke::new(1.0, colors.line);
    visuals.selection.bg_fill = colors.active;
    visuals.selection.stroke = Stroke::new(1.0, colors.accent);
    visuals.hyperlink_color = colors.accent;
    visuals.error_fg_color = colors.error;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.bg_fill = colors.field;
        widget.weak_bg_fill = colors.field;
        widget.bg_stroke = Stroke::new(1.0, colors.line);
        widget.fg_stroke = Stroke::new(1.0, colors.text);
        widget.corner_radius = CornerRadius::same(5);
    }
    visuals.widgets.hovered.bg_fill = colors.hover;
    visuals.widgets.hovered.weak_bg_fill = colors.hover;
    visuals.widgets.hovered.bg_stroke.color = colors.dim;
    visuals.widgets.active.bg_stroke.color = colors.accent;
    visuals.widgets.open.bg_stroke.color = colors.active_line;
    visuals.widgets.noninteractive.fg_stroke.color = colors.dim;
    visuals.widgets.noninteractive.bg_fill = colors.track;
    ctx.set_visuals_of(mode, visuals);
    ctx.set_theme(mode);
}

pub fn panel(colors: &Palette, horizontal: i8, vertical: i8) -> Frame {
    Frame::new()
        .fill(colors.panel)
        .stroke(Stroke::new(1.0, colors.line))
        .inner_margin(Margin::symmetric(horizontal, vertical))
}

#[derive(Clone, Copy)]
pub enum Icon {
    Settings,
    Previous,
    Next,
    Filmstrip,
    Reload,
    Fullscreen,
    ExitFullscreen,
    Cube,
    Wire,
    Overlay,
    Material,
    Grid,
    Fit,
    Home,
    Open,
    Play,
    Pause,
    First,
    Loop,
}

pub fn surface(painter: &Painter, rect: Rect, p: &Palette, radius: u8) {
    let shadow = if p.appearance.mode == Theme::Dark {
        42
    } else {
        21
    };
    painter.add(
        eframe::egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(shadow),
        }
        .as_shape(rect, CornerRadius::same(radius)),
    );
    painter.rect(
        rect,
        radius,
        p.panel,
        Stroke::new(1., p.line),
        StrokeKind::Inside,
    );
}

fn logo(painter: &Painter, center: Pos2, radius: f32, p: &Palette) {
    let accent = p.appearance.accent;
    let points = cube_lines()[0]
        .iter()
        .map(|&[x, y]| center + vec2(x, y) * radius)
        .collect::<Vec<_>>();
    for (i, face) in [
        (5, mix(accent, Color32::WHITE, 0.46)),
        (3, accent),
        (1, mix(accent, Color32::BLACK, 0.24)),
    ] {
        painter.add(Shape::convex_polygon(
            vec![points[i], points[i + 1], points[(i + 2) % 6], center],
            face,
            Stroke::new(1.0, p.panel),
        ));
    }
}

fn cube_lines() -> Vec<Vec<[f32; 2]>> {
    vec![
        vec![
            [0.0, -1.0],
            [0.88, -0.49],
            [0.88, 0.49],
            [0.0, 1.0],
            [-0.88, 0.49],
            [-0.88, -0.49],
            [0.0, -1.0],
        ],
        vec![[-0.88, -0.49], [0.0, 0.02], [0.88, -0.49]],
        vec![[0.0, 0.02], [0.0, 1.0]],
    ]
}

pub fn glyph(painter: &Painter, origin: Pos2, size: f32, icon: Icon, color: Color32) {
    let point = |[x, y]: [f32; 2]| origin + vec2(x, y) * size;
    let stroke = Stroke::new(1.4, color);
    let line = |points: &[[f32; 2]]| {
        painter.add(Shape::line(
            points.iter().copied().map(point).collect(),
            stroke,
        ))
    };
    match icon {
        Icon::Previous | Icon::Next => {
            let k = if matches!(icon, Icon::Next) { 1. } else { -1. };
            line(&[[-0.30 * k, -0.68], [0.38 * k, 0.], [-0.30 * k, 0.68]]);
        }
        Icon::Reload => {
            let arc: Vec<_> = (0..=28)
                .map(|i| {
                    let a = -0.57 + i as f32 * 0.19;
                    [a.cos() * 0.82, a.sin() * 0.82]
                })
                .collect();
            line(&arc);
            line(&[[0.68, -0.96], [0.68, -0.43], [0.15, -0.43]]);
        }
        Icon::ExitFullscreen => {
            for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                line(&[
                    [0.86 * x, 0.31 * y],
                    [0.31 * x, 0.31 * y],
                    [0.31 * x, 0.86 * y],
                ]);
            }
        }
        Icon::Fullscreen => {
            for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                line(&[
                    [0.31 * x, 0.86 * y],
                    [0.86 * x, 0.86 * y],
                    [0.86 * x, 0.31 * y],
                ]);
            }
        }
        Icon::Filmstrip => {
            for x in [-1., 1.] {
                line(&[
                    [x * 0.61, -0.55],
                    [x * 0.95, -0.55],
                    [x * 0.95, 0.55],
                    [x * 0.61, 0.55],
                ]);
            }
            painter.rect_stroke(
                Rect::from_center_size(origin, vec2(size * 0.86, size * 1.52)),
                1,
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Settings => {
            let mut edge = Vec::with_capacity(48);
            for tooth in 0..8 {
                for (offset, radius) in [
                    (-0.5, 0.76),
                    (-0.30, 0.76),
                    (-0.18, 1.0),
                    (0.18, 1.0),
                    (0.30, 0.76),
                ] {
                    let angle = (tooth as f32 + offset) * std::f32::consts::FRAC_PI_4;
                    edge.push(origin + Vec2::angled(angle) * (size * radius));
                }
            }
            painter.add(Shape::closed_line(edge, stroke));
            painter.circle_stroke(origin, size * 0.32, stroke);
        }
        Icon::Cube | Icon::Wire | Icon::Overlay => {
            if matches!(icon, Icon::Overlay) {
                painter.add(Shape::convex_polygon(
                    vec![
                        point([0.0, -1.0]),
                        point([0.88, -0.49]),
                        point([0.0, 0.02]),
                        point([-0.88, -0.49]),
                    ],
                    color.gamma_multiply(0.35),
                    Stroke::NONE,
                ));
            }
            for edges in cube_lines() {
                line(&edges);
            }
            if matches!(icon, Icon::Wire | Icon::Overlay) {
                line(&[[-0.88, 0.49], [0.0, -0.12], [0.88, 0.49]]);
                line(&[[0.0, -1.0], [0.0, 0.02]]);
            }
        }
        Icon::Material => {
            painter.circle_stroke(origin, size * 0.83, stroke);
            line(&[
                [-0.36, -0.57],
                [-0.02, -0.65],
                [0.31, -0.55],
                [0.54, -0.25],
                [0.6, 0.08],
            ]);
            line(&[[-0.64, 0.21], [-0.38, 0.5], [-0.08, 0.6], [0.31, 0.49]]);
        }
        Icon::Grid => {
            painter.rect_stroke(
                Rect::from_center_size(origin, Vec2::splat(size * 1.65)),
                2,
                stroke,
                StrokeKind::Inside,
            );
            for factor in [-0.28, 0.28] {
                line(&[[factor, -0.82], [factor, 0.82]]);
                line(&[[-0.82, factor], [0.82, factor]]);
            }
        }
        Icon::Fit => {
            for [x, y] in [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]] {
                line(&[
                    [x * 0.34, y * 0.84],
                    [x * 0.84, y * 0.84],
                    [x * 0.84, y * 0.34],
                ]);
            }
            painter.circle_stroke(origin, size * 0.27, stroke);
        }
        Icon::Home => {
            line(&[[-0.89, -0.05], [0.0, -0.84], [0.89, -0.05]]);
            line(&[[-0.64, -0.21], [-0.64, 0.78], [0.64, 0.78], [0.64, -0.21]]);
            line(&[[-0.19, 0.76], [-0.19, 0.25], [0.19, 0.25], [0.19, 0.76]]);
        }
        Icon::Open => {
            line(&[
                [-0.94, 0.66],
                [-0.94, -0.62],
                [-0.28, -0.62],
                [0.02, -0.31],
                [0.76, -0.31],
                [0.76, 0.0],
            ]);
            line(&[
                [-0.94, 0.66],
                [-0.6, -0.11],
                [0.96, -0.11],
                [0.62, 0.66],
                [-0.94, 0.66],
            ]);
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![
                    point([-0.55, -0.76]),
                    point([0.68, 0.0]),
                    point([-0.55, 0.76]),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [-0.31, 0.31] {
                painter.line_segment(
                    [point([x, -0.71]), point([x, 0.71])],
                    Stroke::new(2.3, color),
                );
            }
        }
        Icon::First => {
            line(&[[-0.69, -0.7], [-0.69, 0.7]]);
            line(&[[0.56, -0.68], [-0.4, 0.0], [0.56, 0.68], [0.56, -0.68]]);
        }
        Icon::Loop => {
            line(&[[-0.86, 0.05], [-0.86, -0.36], [-0.62, -0.57], [0.76, -0.57]]);
            line(&[[0.39, -0.9], [0.76, -0.57], [0.39, -0.20]]);
            line(&[[0.86, -0.05], [0.86, 0.36], [0.62, 0.57], [-0.76, 0.57]]);
            line(&[[-0.39, 0.9], [-0.76, 0.57], [-0.39, 0.20]]);
        }
    }
}

impl Palette {
    pub fn button_at(
        &self,
        ui: &Ui,
        id: &str,
        rect: Rect,
        icon: Option<Icon>,
        label: &str,
        selected: bool,
        enabled: bool,
    ) -> Response {
        let response = ui.interact(
            rect,
            ui.id().with(id),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let name = match (id, icon) {
            ("open", _) => text().open,
            (_, Some(Icon::Previous)) => text().previous,
            (_, Some(Icon::Next)) => text().next_model,
            (_, Some(Icon::Filmstrip)) => text().filmstrip,
            (_, Some(Icon::Reload)) => text().reload,
            (_, Some(Icon::Fullscreen)) => text().fullscreen,
            (_, Some(Icon::ExitFullscreen)) => text().leave_full,
            ("settings", _) => text().settings,
            ("view-home", _) => text().home,
            ("first", _) => text().first,
            ("loop", _) => text().loop_tip,
            ("play", Some(Icon::Pause)) => text().pause,
            ("play", _) => text().play,
            _ => label,
        };
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
        let primary = id == "open" || id == "play";
        let (fill, border, color) = if !enabled {
            (Color32::TRANSPARENT, Color32::TRANSPARENT, self.disabled())
        } else if primary {
            let (fill, ink) = self.primary_button(response.hovered() || response.has_focus());
            (fill, fill, ink)
        } else if selected {
            (
                self.active,
                if response.hovered() || response.has_focus() {
                    self.accent
                } else {
                    self.active_line
                },
                self.accent,
            )
        } else if response.hovered() || response.has_focus() {
            (
                self.hover,
                if response.has_focus() {
                    self.accent
                } else {
                    self.hover
                },
                self.text,
            )
        } else {
            if id == "missing-textures" || id == "view-home" {
                (self.field, self.line, self.text)
            } else {
                (Color32::TRANSPARENT, Color32::TRANSPARENT, self.dim)
            }
        };
        ui.painter().rect(
            rect,
            if id == "play" { 17 } else { 8 },
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if let Some(icon) = icon {
            let center = if label.is_empty() {
                rect.center()
            } else {
                let width = ui
                    .painter()
                    .layout_no_wrap(label.to_owned(), FontId::proportional(14.0), color)
                    .size()
                    .x;
                rect.center() - vec2(width * 0.5 + 4.0, 0.0)
            };
            glyph(
                ui.painter(),
                center,
                match id {
                    "view-home" => 9.0,
                    "settings" => 10.0,
                    _ => 8.5,
                },
                icon,
                color,
            );
        }
        if !label.is_empty() {
            ui.painter().text(
                rect.center() + vec2(if icon.is_some() { 12.5 } else { 0.0 }, 0.0),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.0),
                color,
            );
        }
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }

    pub fn tool(
        &self,
        ui: &mut Ui,
        label: &str,
        icon: Icon,
        selected: bool,
        enabled: bool,
    ) -> Response {
        let height = ui.spacing().interact_size.y;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let response = ui.interact(
            rect,
            ui.id().with(label),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
        let color = if !enabled {
            self.disabled()
        } else if selected {
            self.accent
        } else if response.hovered() {
            self.text
        } else {
            self.dim
        };
        if selected || (response.hovered() || response.has_focus()) && enabled {
            let fill = if selected { self.active } else { self.hover };
            let edge = if response.has_focus() {
                self.accent
            } else {
                fill
            };
            ui.painter()
                .rect(rect, 10, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
            if selected {
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        rect.left_center() + vec2(1.0, 0.0),
                        vec2(3.0, height * 0.41),
                    ),
                    2,
                    self.accent,
                );
            }
        }
        if height < 46. {
            glyph(
                ui.painter(),
                rect.center(),
                (height * 0.29).min(10.5),
                icon,
                color,
            );
        } else {
            glyph(
                ui.painter(),
                rect.center_top() + vec2(0.0, height * 0.32),
                (height * 0.22).min(11.0),
                icon,
                color,
            );
            ui.painter().text(
                rect.center_bottom() - vec2(0.0, height * 0.22),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(if height < 44.0 || label.chars().count() >= 5 {
                    11.5
                } else {
                    13.0
                }),
                color,
            );
        }
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }

    pub fn seekbar(&self, ui: &Ui, rect: Rect, player: &mut Playback, duration: f32) {
        let enabled = duration > 0.0;
        let response = ui.interact(
            rect,
            ui.id().with("seek"),
            if enabled {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| WidgetInfo::slider(enabled, player.time as f64, text().timeline));
        if enabled && (response.clicked() || response.dragged()) {
            if let Some(cursor) = response.interact_pointer_pos() {
                let t = ((cursor.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                player.seek(t * duration, duration);
            }
        }
        if enabled && response.has_focus() {
            let step = ui.input(|input| {
                i32::from(input.key_pressed(Key::ArrowRight))
                    - i32::from(input.key_pressed(Key::ArrowLeft))
            });
            if step != 0 {
                player.seek(player.time + step as f32 / 30.0, duration);
            }
        }
        let fill = if enabled {
            self.accent
        } else {
            self.disabled()
        };
        let y = rect.center().y;
        let x = rect.left() + rect.width() * if enabled { player.time / duration } else { 0.0 };
        ui.painter().line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(4.0, self.track),
        );
        ui.painter()
            .line_segment([pos2(rect.left(), y), pos2(x, y)], Stroke::new(4.0, fill));
        ui.painter()
            .circle_filled(pos2(x, y), if response.dragged() { 7.0 } else { 6.0 }, fill);
    }

    pub fn empty(&self, ui: &Ui, viewport: Rect) -> Response {
        let compact = viewport.width() < 680.0 || viewport.height() < 370.0;
        let size = if compact {
            vec2(370.0, 150.0)
        } else {
            vec2(422.0, 202.0)
        };
        let rect = Rect::from_center_size(viewport.center(), size);
        let response = ui.interact(rect, ui.id().with("empty"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, text().choose));
        let painter = ui.painter();
        let hovered = response.hovered() || response.has_focus();
        let edge = if hovered {
            self.accent
        } else {
            self.active_line
        };
        let fill = if hovered {
            mix(self.panel, self.active, 0.42)
        } else {
            self.panel
        };
        surface(painter, rect, self, 18);
        if hovered {
            painter.rect(rect, 18, fill, Stroke::new(1., edge), StrokeKind::Inside);
        }
        let center = rect.center_top() + vec2(0.0, size.y * 0.31);
        let radius = if compact { 21.0 } else { 28.0 };
        for (scale, amount) in [(2.1, 0.35), (1.65, 0.7)] {
            let c = center + vec2(0.0, radius * 0.68);
            let w = radius * scale;
            let h = w * 0.40;
            painter.add(Shape::closed_line(
                vec![
                    c - vec2(w, 0.0),
                    c - vec2(0.0, h),
                    c + vec2(w, 0.0),
                    c + vec2(0.0, h),
                ],
                Stroke::new(1.2, mix(fill, edge, amount)),
            ));
        }
        logo(painter, center, radius, self);
        painter.text(
            rect.center_top() + vec2(0.0, size.y * 0.66),
            Align2::CENTER_CENTER,
            text().drop,
            FontId::proportional(if compact { 16.0 } else { 19.0 }),
            self.text,
        );
        painter.text(
            rect.center_top() + vec2(0.0, size.y * 0.83),
            Align2::CENTER_CENTER,
            model_preview::import::FORMAT_LIST,
            FontId::proportional(if compact { 12.0 } else { 14.0 }),
            self.dim,
        );
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    pub fn orientation(&self, ui: &mut Ui, viewport: Rect, camera: &Camera) -> Option<View> {
        let center = viewport.right_top() + vec2(-72., 90.);
        let home = Rect::from_min_size(viewport.right_top() + vec2(-48., 16.), vec2(32., 32.));
        let mut picked = None;
        if self
            .button_at(ui, "view-home", home, Some(Icon::Home), "", false, true)
            .on_hover_text(text().home_tip)
            .clicked()
        {
            picked = Some(View::Perspective);
        }
        let cube = Rect::from_center_size(center, vec2(92.0, 88.0));
        let response = ui.interact(cube, ui.id().with("orientation-cube"), Sense::click());
        let cursor = response.hover_pos();
        let (right, up) = camera.axes();
        let project = |p: Vec3| {
            let scale = 28.0 / (1.0 - p.dot(camera.direction) * 0.10);
            center + vec2(p.dot(right), -p.dot(up)) * scale
        };
        for (axis, sign, view, label, shade) in [
            (2, 1.0, View::Front, text().cube_front, 0.58),
            (2, -1.0, View::Back, text().cube_back, 0.54),
            (0, 1.0, View::Right, text().cube_right, 0.36),
            (0, -1.0, View::Left, text().cube_left, 0.42),
            (1, 1.0, View::Top, text().cube_top, 0.83),
            (1, -1.0, View::Bottom, text().cube_bottom, 0.50),
        ] {
            if camera.direction[axis] * sign <= 0.001 {
                continue;
            }
            let mut points = Vec::with_capacity(4);
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut world = Vec3::ZERO;
                world[axis] = sign;
                world[(axis + 1) % 3] = a;
                world[(axis + 2) % 3] = b;
                points.push(project(world));
            }
            let hovered = cursor.is_some_and(|p| inside_polygon(p, &points));
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if response.clicked() {
                    picked = Some(view);
                }
            }
            let sum = points
                .iter()
                .fold(Vec2::ZERO, |sum, point| sum + point.to_vec2());
            let mid = (sum / points.len() as f32).to_pos2();
            let active = hovered || camera.view == view;
            let edge = if active {
                self.accent
            } else {
                self.strong_line()
            };
            let fill = if active {
                self.active
            } else {
                self.cube_face(shade)
            };
            ui.painter()
                .add(Shape::convex_polygon(points, fill, Stroke::new(1.0, edge)));
            if camera.direction[axis] * sign > 0.20 {
                ui.painter().text(
                    mid,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(15.0),
                    if active { self.accent } else { self.text },
                );
            }
        }
        let selector =
            Rect::from_center_size(cube.center_bottom() + vec2(0., 26.), vec2(110., 28.));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(selector)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ComboBox::from_id_salt("view-menu")
                    .width(selector.width())
                    .selected_text(
                        RichText::new(camera.view.label())
                            .size(13.)
                            .color(self.text),
                    )
                    .show_ui(ui, |ui| {
                        for view in View::PRESETS {
                            if ui
                                .selectable_label(camera.view == view, view.label())
                                .clicked()
                            {
                                picked = Some(view);
                            }
                        }
                    });
            },
        );
        picked
    }
}

fn inside_polygon(point: Pos2, polygon: &[Pos2]) -> bool {
    let mut negative = false;
    let mut positive = false;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let d = polygon[(i + 1) % polygon.len()] - a;
        let p = point - a;
        let cross = d.x * p.y - d.y * p.x;
        negative |= cross < -0.01;
        positive |= cross > 0.01;
    }
    !(negative && positive)
}

pub fn grouped(amount: usize) -> String {
    let digits = amount.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl Palette {
    pub fn notice(&self, painter: &Painter, position: Pos2, text: &str, error: bool, width: f32) {
        let color = if error { self.error } else { self.text };
        let galley = painter.layout(
            text.to_owned(),
            FontId::proportional(13.0),
            color,
            (width - 24.0).max(80.0),
        );
        let area = Align2::LEFT_BOTTOM.anchor_size(position, galley.size());
        let fill = if error {
            mix(self.panel, self.error, 0.12)
        } else {
            self.hover
        };
        let edge = if error {
            mix(self.line, self.error, 0.48)
        } else {
            self.strong_line()
        };
        painter.rect(
            area.expand2(vec2(9.0, 7.0)),
            5,
            fill,
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        painter.galley(area.min, galley, color);
    }

    pub fn drop_hint(&self, painter: &Painter, rect: Rect) {
        let [r, g, b, _] = self.active.to_array();
        painter.rect(
            rect.shrink(2.0),
            4,
            Color32::from_rgba_unmultiplied(r, g, b, 235),
            Stroke::new(2.0, self.accent),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text().release,
            FontId::proportional(23.0),
            self.accent,
        );
    }
}
