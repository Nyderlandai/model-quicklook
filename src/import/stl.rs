use anyhow::{Context, Result, ensure};
use glam::Vec3;

use crate::model::{Model, Vertex};

pub(super) fn binary_count(bytes: &[u8]) -> Option<usize> {
    let count = u32::from_le_bytes(bytes.get(80..84)?.try_into().ok()?) as usize;
    (count.checked_mul(50)?.checked_add(84)? == bytes.len()).then_some(count)
}

pub(super) fn load(bytes: &[u8], thumbnail: bool) -> Result<Model> {
    let limit = if thumbnail { 450_000 } else { 4_000_000 };
    let mut vertices = Vec::new();
    if let Some(count) = binary_count(bytes) {
        ensure!(count <= limit, "STL 三角面过多");
        vertices.try_reserve_exact(count * 3)?;
        for facet in bytes[84..].chunks_exact(50) {
            let points = std::array::from_fn(|index| {
                let start = 12 + index * 12;
                let [x, y, z] = [start, start + 4, start + 8]
                    .map(|i| f32::from_le_bytes(facet[i..i + 4].try_into().unwrap()));
                Vec3::new(x, y, z)
            });
            add_facet(&mut vertices, points)?;
        }
    } else {
        let text = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
            .context("二进制 STL 长度与面数不符")?;
        let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
        let mut inside = false;
        let mut count = 0usize;
        while let Some(line) = lines.next() {
            match line.split_ascii_whitespace().next() {
                Some("solid") if !inside => inside = true,
                Some("endsolid") if inside => inside = false,
                Some("facet") if inside => {
                    count += 1;
                    ensure!(count <= limit, "STL 三角面过多");
                    let mut outer = lines
                        .next()
                        .context("STL 缺少外环")?
                        .split_ascii_whitespace();
                    ensure!(
                        outer.next() == Some("outer") && outer.next() == Some("loop"),
                        "STL 外环无效"
                    );
                    let mut points = [Vec3::ZERO; 3];
                    for point in &mut points {
                        let mut values = lines
                            .next()
                            .context("STL 缺少顶点")?
                            .split_ascii_whitespace();
                        ensure!(values.next() == Some("vertex"), "STL 顶点无效");
                        for value in point.as_mut() {
                            *value = values.next().context("缺少 STL 顶点坐标")?.parse()?;
                        }
                    }
                    ensure!(
                        lines.next() == Some("endloop") && lines.next() == Some("endfacet"),
                        "STL 三角面不完整"
                    );
                    add_facet(&mut vertices, points)?;
                }
                _ => anyhow::bail!("STL 格式无效或文件不完整"),
            }
        }
        ensure!(!inside, "STL 缺少结束标记");
    }
    let indices = (0..vertices.len() as u32).collect();
    super::static_mesh(vertices, indices)
}

fn add_facet(vertices: &mut Vec<Vertex>, [a, b, c]: [Vec3; 3]) -> Result<()> {
    ensure!(
        a.is_finite() && b.is_finite() && c.is_finite(),
        "STL 顶点坐标无效"
    );
    // Exporters frequently write a zero facet normal. Winding is authoritative.
    let Some(normal) = (b - a).cross(c - a).try_normalize() else {
        return Ok(());
    };
    vertices.extend([a, b, c].map(|p| Vertex {
        position: p.to_array(),
        normal: normal.to_array(),
        color: super::UNCOLORED_MESH,
        ..Default::default()
    }));
    Ok(())
}
