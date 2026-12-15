use crate::i18n::text;
use glam::{Mat4, Vec2, Vec3};

use crate::model::Bounds;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Perspective,
    Front,
    Back,
    Right,
    Left,
    Top,
    Bottom,
    Orthographic,
}

impl View {
    pub const PRESETS: [Self; 7] = [
        Self::Perspective,
        Self::Front,
        Self::Back,
        Self::Right,
        Self::Left,
        Self::Top,
        Self::Bottom,
    ];

    pub fn direction(self) -> Vec3 {
        match self {
            Self::Front => Vec3::Z,
            Self::Back => Vec3::NEG_Z,
            Self::Right => Vec3::X,
            Self::Left => Vec3::NEG_X,
            Self::Top => Vec3::Y,
            Self::Bottom => Vec3::NEG_Y,
            _ => Vec3::new(1.0, 0.76, 1.4).normalize(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Perspective => text().perspective,
            Self::Front => text().front,
            Self::Back => text().back,
            Self::Right => text().right,
            Self::Left => text().left,
            Self::Top => text().top,
            Self::Bottom => text().bottom,
            Self::Orthographic => text().ortho,
        }
    }
}

const FOV: f32 = 38.0 * std::f32::consts::PI / 180.0;

pub struct Camera {
    pub view: View,
    pub direction: Vec3,
    pub target: Vec3,
    distance: f32,
    height: f32,
    size: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            view: View::Perspective,
            direction: View::Perspective.direction(),
            target: Vec3::Y * 0.65,
            distance: 9.5,
            height: 3.0,
            size: 3.5,
        }
    }
}

impl Camera {
    pub fn position(&self) -> Vec3 {
        self.target + self.direction * self.distance
    }

    pub fn axes(&self) -> (Vec3, Vec3) {
        let up = if self.direction.y.abs() > 0.9999 {
            Vec3::NEG_Z * self.direction.y.signum()
        } else {
            Vec3::Y
        };
        let right = up.cross(self.direction).normalize();
        (right, self.direction.cross(right))
    }

    pub fn matrix(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.001).max(1e-8);
        let far = (self.distance + self.size * 120.0).max(near * 2.0);
        let view = Mat4::look_at_rh(self.position(), self.target, self.axes().1);
        let projection = if self.view == View::Perspective {
            Mat4::perspective_rh(FOV, aspect, near, far)
        } else {
            let w = self.height * aspect;
            Mat4::orthographic_rh(-w, w, -self.height, self.height, near, far)
        };
        projection * view
    }

    pub fn fit(&mut self, bounds: Option<Bounds>, aspect: f32) {
        let Some(bounds) = bounds else {
            self.target = Vec3::Y * 0.65;
            self.distance = 9.5;
            self.height = 3.0;
            self.size = 3.5;
            return;
        };
        self.target = bounds.center();
        self.size = bounds.diameter();
        let (right, up) = self.axes();
        let tangent = (FOV * 0.5).tan() / 1.20;
        let mut half_height: f32 = 0.0;
        let mut distance: f32 = 0.0;
        for corner in bounds.corners() {
            let p = corner - self.target;
            let extent = (right.dot(p).abs() / aspect).max(up.dot(p).abs());
            half_height = half_height.max(extent);
            distance = distance.max(extent / tangent + self.direction.dot(p));
        }
        self.height = (half_height * 1.20).max(self.size * 0.02);
        self.distance = if self.view == View::Perspective {
            distance.max(self.size * 0.08)
        } else {
            self.size * 2.0
        };
    }

    pub fn set_view(&mut self, view: View, bounds: Option<Bounds>, aspect: f32) {
        self.view = view;
        self.direction = view.direction();
        self.fit(bounds, aspect);
    }

    pub fn orbit(&mut self, delta: Vec2) {
        let yaw = self.direction.x.atan2(self.direction.z) - delta.x * 0.008;
        let pitch = (self.direction.y.asin() + delta.y * 0.008).clamp(-1.55, 1.55);
        self.direction = Vec3::new(
            pitch.cos() * yaw.sin(),
            pitch.sin(),
            pitch.cos() * yaw.cos(),
        );
        if self.view != View::Perspective {
            self.view = View::Orthographic;
        }
    }

    pub fn pan(&mut self, delta: Vec2, viewport_height: f32) {
        let (right, up) = self.axes();
        let half_height = if self.view == View::Perspective {
            self.distance * (FOV * 0.5).tan()
        } else {
            self.height
        };
        self.target += (up * delta.y - right * delta.x) * (half_height * 2.0 / viewport_height);
    }

    pub fn zoom(&mut self, scroll: f32) {
        let factor = (-scroll * 0.004).exp();
        if self.view == View::Perspective {
            self.distance = (self.distance * factor).clamp(self.size * 0.007, self.size * 150.0);
        } else {
            self.height = (self.height * factor).clamp(self.size * 0.0005, self.size * 150.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_model_corners_in_all_views() {
        let bounds = Bounds {
            min: Vec3::new(-6.0, 0.0, -1.0),
            max: Vec3::new(8.0, 3.0, 2.0),
        };
        let mut camera = Camera::default();
        for aspect in [0.55, 1.9] {
            for view in View::PRESETS {
                camera.set_view(view, Some(bounds), aspect);
                for p in bounds.corners() {
                    let clip = camera.matrix(aspect) * p.extend(1.0);
                    let ndc = clip.truncate() / clip.w;
                    assert!(
                        ndc.x.abs() < 0.95 && ndc.y.abs() < 0.95 && (0.0..1.0).contains(&ndc.z)
                    );
                }
            }
        }
    }
}
