use anyhow::{Result, ensure};
use glam::{DMat3, DVec3, Vec2, Vec3};

use super::{Thumbnail, scene::Triangle};

pub fn render(triangles: &[Triangle], edge: u32) -> Result<Thumbnail> {
    let eye = DVec3::new(3.0, 2.15, 4.0).normalize();
    let right = DVec3::Y.cross(eye).normalize();
    let camera = DMat3::from_cols(right, eye.cross(right), eye).transpose();
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for p in triangles.iter().flat_map(|triangle| triangle.corners) {
        let p = camera * p;
        ensure!(p.is_finite(), "模型坐标无效");
        min = min.min(p);
        max = max.max(p);
    }
    let span = (max.x - min.x).max(max.y - min.y);
    ensure!(span.is_finite() && span > 0.0, "模型没有可绘制的表面");
    let center = min.midpoint(max);
    let size = edge as usize * 2;
    let scale = size as f64 * 0.86;
    let half = size as f32 * 0.5;
    let mut depth = vec![f32::NEG_INFINITY; size * size];
    let mut colors = vec![[0u8; 4]; size * size];
    let mut budget = 24_000_000usize;
    let light = Vec3::new(-0.55, 0.72, 0.8).normalize();

    for triangle in triangles {
        let [a, b, c] = triangle.corners.map(|p| {
            ((camera * p - center) / span * scale).as_vec3() * Vec3::new(1.0, -1.0, 1.0)
                + Vec3::new(half, half, 0.0)
        });
        let ab = b - a;
        let ac = c - a;
        let cross = ab.cross(ac);
        if !cross.is_finite() || cross.z.abs() < 1e-5 {
            continue;
        }
        let max_pixel = (size - 1) as f32;
        let min = a
            .min(b)
            .min(c)
            .truncate()
            .floor()
            .clamp(Vec2::ZERO, Vec2::splat(max_pixel));
        let max = a
            .max(b)
            .max(c)
            .truncate()
            .ceil()
            .clamp(Vec2::ZERO, Vec2::splat(max_pixel));
        let from_x = min.x as usize;
        let from_y = min.y as usize;
        let to_x = max.x as usize;
        let to_y = max.y as usize;
        let area = (to_x - from_x + 1) * (to_y - from_y + 1);
        ensure!(area <= budget, "网格重叠过多，已跳过缩略图");
        budget -= area;

        let normal = (cross * cross.z.signum()).normalize() * Vec3::new(1.0, -1.0, 1.0);
        let intensity = 0.36 + 0.64 * normal.dot(light).max(0.0);
        // Thumbnails intentionally skip external textures. Keep shadows readable
        // on dark backgrounds even when the material multiplier is nearly black.
        let rgb = (triangle.color.max(Vec3::splat(0.085)) * intensity).clamp(Vec3::ZERO, Vec3::ONE);
        let rgb = rgb
            .to_array()
            .map(|v| (255.0 * v.powf(1.0 / 2.2)).round() as u8);
        let pixel = [rgb[2], rgb[1], rgb[0], 255];
        let inv_area = cross.z.recip();
        for y in from_y..=to_y {
            let dy = y as f32 + 0.5 - a.y;
            for x in from_x..=to_x {
                let dx = x as f32 + 0.5 - a.x;
                let u = (dx * ac.y - dy * ac.x) * inv_area;
                let v = (ab.x * dy - ab.y * dx) * inv_area;
                if u < 0.0 || v < 0.0 || u + v > 1.0 {
                    continue;
                }
                let z = a.z + u * ab.z + v * ac.z;
                let index = y * size + x;
                if z > depth[index] {
                    depth[index] = z;
                    colors[index] = pixel;
                }
            }
        }
    }

    let mut bgra = Vec::with_capacity(edge as usize * edge as usize * 4);
    for row in (0..size).step_by(2) {
        for col in (0..size).step_by(2) {
            let i = row * size + col;
            let samples = [
                colors[i],
                colors[i + 1],
                colors[i + size],
                colors[i + size + 1],
            ];
            bgra.extend((0..4).map(|channel| {
                (samples.iter().map(|p| u16::from(p[channel])).sum::<u16>() / 4) as u8
            }));
        }
    }
    ensure!(
        bgra.chunks_exact(4).any(|pixel| pixel[3] != 0),
        "模型表面不可见"
    );
    Ok(Thumbnail { edge, bgra })
}
