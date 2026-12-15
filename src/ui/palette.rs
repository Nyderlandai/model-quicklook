use eframe::egui::{Color32, Theme};

use crate::appearance::{Appearance, ViewportColors};

pub struct Palette {
    pub appearance: Appearance,
    pub panel: Color32,
    pub field: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub active: Color32,
    pub active_line: Color32,
    pub track: Color32,
    pub error: Color32,
    pub viewport: ViewportColors,
}

impl Palette {
    pub fn new(appearance: Appearance) -> Self {
        let dark = appearance.mode == Theme::Dark;
        let [
            panel,
            field,
            line,
            text,
            dim,
            hover,
            track,
            error,
            center,
            edge,
            grid,
        ] = if dark {
            [
                [28, 31, 38],
                [38, 41, 49],
                [51, 57, 69],
                [237, 242, 247],
                [178, 185, 200],
                [48, 53, 64],
                [78, 86, 102],
                [255, 181, 174],
                [54, 62, 78],
                [18, 21, 29],
                [112, 127, 150],
            ]
        } else {
            [
                [251, 252, 254],
                [255, 255, 255],
                [220, 226, 234],
                [26, 37, 48],
                [73, 91, 107],
                [228, 236, 244],
                [156, 173, 190],
                [144, 38, 31],
                [248, 250, 253],
                [220, 229, 240],
                [111, 134, 155],
            ]
        }
        .map(|[r, g, b]| Color32::from_rgb(r, g, b));
        let raw = appearance.accent;
        let active = mix(panel, raw, if dark { 0.19 } else { 0.12 });
        let accent = readable(raw, &[panel, active], dark, 4.5);
        Self {
            appearance,
            panel,
            field,
            line,
            text,
            dim,
            hover,
            accent,
            active,
            track,
            error,
            active_line: mix(line, accent, 0.47),
            viewport: ViewportColors {
                center,
                edge,
                grid,
                wire: readable(raw, &[center, edge], dark, 3.5),
            },
        }
    }

    pub fn disabled(&self) -> Color32 {
        mix(self.panel, self.dim, 0.60)
    }

    pub fn strong_line(&self) -> Color32 {
        mix(self.line, self.text, 0.28)
    }

    pub fn cube_face(&self, shade: f32) -> Color32 {
        let dark = self.appearance.mode == Theme::Dark;
        let material = mix(self.line, self.accent, if dark { 0.35 } else { 0.20 });
        mix(self.panel, material, if dark { shade } else { 1.0 - shade })
    }

    pub fn primary_button(&self, hovered: bool) -> (Color32, Color32) {
        let (fill, ink) = self.play_button(hovered);
        if contrast(fill, Color32::WHITE) >= 3.6 {
            (
                readable(fill, &[Color32::WHITE], false, 4.5),
                Color32::WHITE,
            )
        } else {
            (fill, ink)
        }
    }

    pub fn play_button(&self, hovered: bool) -> (Color32, Color32) {
        let raw = self.appearance.accent;
        let fill = if hovered {
            mix(raw, best_ink(raw), 0.10)
        } else {
            raw
        };
        (fill, best_ink(fill))
    }
}

pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let blend = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(
        blend(from.r(), to.r()),
        blend(from.g(), to.g()),
        blend(from.b(), to.b()),
    )
}

fn luminance(color: Color32) -> f32 {
    let linear = |channel: u8| {
        let x = f32::from(channel) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn best_ink(fill: Color32) -> Color32 {
    if contrast(fill, Color32::BLACK) >= contrast(fill, Color32::WHITE) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn readable(color: Color32, backgrounds: &[Color32], dark: bool, minimum: f32) -> Color32 {
    let passes = |accent| {
        backgrounds
            .iter()
            .all(|&bg| contrast(accent, bg) >= minimum)
    };
    if passes(color) {
        return color;
    }
    let target = if dark { Color32::WHITE } else { Color32::BLACK };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..8 {
        let t = (low + high) * 0.5;
        if passes(mix(color, target, t)) {
            high = t;
        } else {
            low = t;
        }
    }
    mix(color, target, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_keep_light_and_dark_windows_accents_legible() {
        for mode in [Theme::Dark, Theme::Light] {
            for accent in [
                Color32::BLACK,
                Color32::WHITE,
                Color32::from_rgb(0, 120, 212),
                Color32::from_rgb(192, 52, 103),
                Color32::from_rgb(228, 201, 35),
            ] {
                let palette = Palette::new(Appearance { mode, accent });
                assert!(contrast(palette.text, palette.panel) >= 4.5);
                assert!(contrast(palette.dim, palette.field) >= 4.5);
                assert!(contrast(palette.accent, palette.panel) >= 4.5);
                assert!(contrast(palette.accent, palette.active) >= 4.5);
                assert!(contrast(palette.viewport.wire, palette.viewport.center) >= 3.5);
                assert!(contrast(palette.viewport.wire, palette.viewport.edge) >= 3.5);
                assert_eq!(palette.play_button(false).0, accent);
                for hovered in [false, true] {
                    let (fill, ink) = palette.play_button(hovered);
                    assert!(contrast(fill, ink) >= 4.5);
                    let (primary, label) = palette.primary_button(hovered);
                    assert!(contrast(primary, label) >= 4.5);
                }
            }
        }
    }
}
