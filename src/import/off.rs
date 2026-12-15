use super::{UNCOLORED_MESH, obj, scene::Budget, static_mesh};
use crate::model::{Model, Vertex, smooth_normals};
use anyhow::{Context, Result, ensure};
use glam::Vec3;

fn header(token: &[u8]) -> bool {
    matches!(token, b"OFF" | b"COFF" | b"NOFF" | b"CNOFF" | b"NCOFF")
}

pub(super) fn matches(bytes: &[u8]) -> bool {
    bytes
        .split(|b| *b == b'\n')
        .map(<[u8]>::trim_ascii_start)
        .find(|line| !line.is_empty() && !line.starts_with(b"#"))
        .is_some_and(|line| header(line.split(u8::is_ascii_whitespace).next().unwrap()))
}

pub(super) fn load(bytes: &[u8], thumbnail: bool) -> Result<Model> {
    let mut lines = std::str::from_utf8(bytes)?
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.split('#').next().unwrap().trim())
        .filter(|l| !l.is_empty());
    let mut counts = lines
        .next()
        .context("Missing OFF header")?
        .split_ascii_whitespace();
    let magic = counts.next().unwrap();
    ensure!(header(magic.as_bytes()), "Unsupported OFF header");
    if counts.clone().next().is_none() {
        counts = lines
            .next()
            .context("Missing OFF counts")?
            .split_ascii_whitespace();
    }
    let nv = counts
        .next()
        .context("Missing OFF vertex count")?
        .parse::<usize>()?;
    let nf = counts
        .next()
        .context("Missing OFF face count")?
        .parse::<usize>()?;
    let limit = Budget::new(thumbnail);
    ensure!(
        nv <= limit.vertices && nf <= limit.triangles && nv <= bytes.len() / 5,
        "Invalid OFF counts"
    );
    let mut vertices = Vec::with_capacity(nv);
    let mut positions = Vec::with_capacity(nv);
    for _ in 0..nv {
        let mut row = lines
            .next()
            .context("Incomplete OFF vertices")?
            .split_ascii_whitespace();
        let mut number = || -> Result<f32> {
            let n: f32 = row.next().context("Incomplete OFF vertex")?.parse()?;
            ensure!(n.is_finite(), "Invalid OFF vertex");
            Ok(n)
        };
        let position = [number()?, number()?, number()?];
        let mut vertex = Vertex {
            position,
            color: UNCOLORED_MESH,
            ..Default::default()
        };
        if magic.contains('N') {
            vertex.normal = Vec3::new(number()?, number()?, number()?)
                .normalize_or_zero()
                .to_array();
        }
        if magic.contains('C') {
            let mut color = [number()?, number()?, number()?, 1.];
            let channels = if let Some(alpha) = row.next() {
                color[3] = alpha.parse()?;
                ensure!(color[3].is_finite(), "Invalid OFF alpha");
                4
            } else {
                3
            };
            if color.iter().any(|&c| c > 1.) {
                for c in &mut color[..channels] {
                    *c /= 255.;
                }
            }
            vertex.color = color.map(|c| c.clamp(0., 1.));
        }
        vertices.push(vertex);
        positions.push(Vec3::from_array(position));
    }
    let mut indices = Vec::with_capacity(3 * nf.min(bytes.len() / 6));
    let mut face = Vec::new();
    for _ in 0..nf {
        let mut row = lines
            .next()
            .context("Incomplete OFF faces")?
            .split_ascii_whitespace();
        let n = row.next().unwrap().parse::<usize>()?;
        ensure!(
            (3..=if thumbnail { 256 } else { 65536 }).contains(&n)
                && indices.len() / 3 + n - 2 <= limit.triangles,
            "Invalid OFF face size"
        );
        face.clear();
        for _ in 0..n {
            let idx: u32 = row.next().context("Incomplete OFF face")?.parse()?;
            ensure!((idx as usize) < nv, "Invalid OFF vertex index");
            face.push(idx);
        }
        if n == 3 {
            indices.extend_from_slice(&face);
        } else {
            obj::triangulate(&face, &positions, |i| indices.push(face[i]))?;
        }
    }
    if !magic.contains('N') {
        smooth_normals(&mut vertices, &indices);
    }
    static_mesh(vertices, indices)
}
