use crate::i18n::text;
mod material;
mod source;

use std::{cell::RefCell, collections::HashMap, fs, io::Cursor, path::PathBuf};

use anyhow::{Context, Result, ensure};
use glam::{DVec3, Mat4, Vec3};

use super::Resources;
use crate::model::{Material, Mesh, Model, Node, Vertex};
use source::{Corner, Normal};

pub fn load(bytes: &[u8], resources: &Resources<'_>) -> Result<Model> {
    let origins = RefCell::new(Vec::<PathBuf>::new());
    let warnings = RefCell::new(Vec::new());
    let (input, corners) = source::prepare(bytes)?;
    let mut reader = Cursor::new(input.as_bytes());
    let options = tobj::LoadOptions {
        ignore_points: true,
        ignore_lines: true,
        ..Default::default()
    };
    let (objects, materials) = tobj::load_obj_buf(&mut reader, &options, |name| {
        let reference = name.to_string_lossy();
        let path = resources.resolve(reference.trim_matches('"'));
        let loaded = path.as_deref().and_then(|path| {
            let data = fs::read(path).ok()?;
            let mut reader = Cursor::new(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data));
            let loaded = tobj::load_mtl_buf(&mut reader).ok()?;
            let folder = path.parent().unwrap_or(resources.folder);
            origins
                .borrow_mut()
                .extend(std::iter::repeat_n(folder.to_owned(), loaded.0.len()));
            Some(loaded)
        });
        Ok(loaded.unwrap_or_else(|| {
            warnings
                .borrow_mut()
                .push(format!("{} {reference}", text().mtl_failed));
            (Vec::new(), Default::default())
        }))
    })
    .context("OBJ 网格格式无效")?;
    let mut model = Model::new();
    model.warnings = warnings.into_inner();
    model.nodes.push(Node::new(None, Mat4::IDENTITY));
    let materials = materials.context("OBJ 材质格式无效")?;
    let mut images = HashMap::new();
    for (source, folder) in materials.into_iter().zip(origins.into_inner()) {
        let converted = material::convert(source, resources, &folder, &mut model, &mut images);
        model.materials.push(converted);
    }
    let fallback = model.materials.len();
    model.materials.push(Material {
        double_sided: true,
        ..Default::default()
    });
    let mut start = 0;
    for object in objects {
        let end = start + object.mesh.indices.len();
        let mesh_corners = corners.get(start..end).context("OBJ 面索引无法对应")?;
        if let Some(mesh) = convert_mesh(object.mesh, mesh_corners, fallback)? {
            model.meshes.push(mesh);
        }
        start = end;
    }
    ensure!(start == corners.len(), "OBJ 面索引无法对应");
    Ok(model)
}

fn convert_mesh(source: tobj::Mesh, corners: &[Corner], fallback: usize) -> Result<Option<Mesh>> {
    if source.indices.is_empty() {
        return Ok(None);
    }
    ensure!(
        !source.texcoord_indices.is_empty() || !corners.iter().any(|corner| corner.has_uv),
        "OBJ 面引用了缺失的纹理坐标"
    );
    ensure!(
        !source.normal_indices.is_empty()
            || !corners
                .iter()
                .any(|corner| corner.normal == Normal::Explicit),
        "OBJ 面引用了缺失的顶点法线"
    );
    let positions: Vec<_> = source
        .positions
        .chunks_exact(3)
        .map(Vec3::from_slice)
        .collect();
    ensure!(
        positions.iter().all(|point| point.is_finite()),
        "OBJ 顶点坐标无效"
    );
    let mut vertices: Vec<Vertex> = Vec::with_capacity(positions.len());
    let mut indices = Vec::with_capacity(source.indices.len());
    let mut shared = HashMap::new();
    let mut normal_groups = HashMap::new();
    let mut sums = Vec::<Vec3>::new();
    let mut generated = Vec::new();
    let mut push = |corner: usize| {
        let position = source.indices[corner] as usize;
        let attributes = corners[corner];
        let uv = attributes.has_uv.then(|| source.texcoord_indices[corner]);
        let explicit =
            (attributes.normal == Normal::Explicit).then(|| source.normal_indices[corner]);
        let key = (position, uv, explicit, attributes.normal);
        let index = *shared.entry(key).or_insert_with(|| {
            let uv = uv.map_or([0.0; 2], |i| {
                let j = i as usize * 2;
                [source.texcoords[j], 1.0 - source.texcoords[j + 1]]
            });
            let normal = explicit.map_or([0.0; 3], |i| {
                let n = Vec3::from_slice(&source.normals[i as usize * 3..]);
                n.normalize_or(Vec3::Y).to_array()
            });
            if explicit.is_none() {
                // Share the generated normal across UV seams within each smoothing group.
                let at = match attributes.normal {
                    Normal::Flat(_) => 0,
                    _ => position,
                };
                let group = *normal_groups
                    .entry((at, attributes.normal))
                    .or_insert_with(|| {
                        sums.push(Vec3::ZERO);
                        sums.len() - 1
                    });
                generated.resize(vertices.len() + 1, None);
                generated[vertices.len()] = Some(group);
            }
            let mut color = [1.0; 4];
            if let Some(rgb) = source.vertex_color.get(position * 3..position * 3 + 3) {
                color[..3].copy_from_slice(rgb);
            }
            let index = vertices.len() as u32;
            vertices.push(Vertex {
                position: positions[position].to_array(),
                normal,
                uv,
                color,
                ..Default::default()
            });
            index
        });
        indices.push(index);
    };
    if source.face_arities.is_empty() {
        for corner in 0..source.indices.len() {
            push(corner);
        }
    } else {
        let mut start = 0;
        for &arity in &source.face_arities {
            let end = start + arity as usize;
            if arity == 3 {
                for corner in start..end {
                    push(corner);
                }
            } else if arity > 3 {
                triangulate(&source.indices[start..end], &positions, |corner| {
                    push(start + corner)
                })?;
            }
            start = end;
        }
    }
    if indices.is_empty() {
        return Ok(None);
    }
    if !generated.is_empty() {
        for triangle in indices.chunks_exact(3) {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|index| index as usize);
            let [a_pos, b_pos, c_pos] =
                [a, b, c].map(|index| Vec3::from_array(vertices[index].position));
            let normal = (b_pos - a_pos).cross(c_pos - a_pos);
            for i in [a, b, c] {
                if let Some(&Some(group)) = generated.get(i) {
                    sums[group] += normal;
                }
            }
        }
        for (vertex, group) in vertices.iter_mut().zip(generated) {
            if let Some(group) = group {
                vertex.normal = sums[group].normalize_or(Vec3::Y).to_array();
            }
        }
    }
    Ok(Some(Mesh {
        vertices,
        indices,
        node: 0,
        geometry_to_node: Mat4::IDENTITY,
        joints: Vec::new(),
        material: source
            .material_id
            .filter(|&id| id < fallback)
            .unwrap_or(fallback),
        center: Vec3::ZERO,
    }))
}

pub(super) fn triangulate(
    face: &[u32],
    positions: &[Vec3],
    mut push: impl FnMut(usize),
) -> Result<()> {
    let point = |index: usize| positions[face[index] as usize].as_dvec3();
    let origin = point(0);
    let normal = (1..face.len() - 1)
        .map(|i| (point(i) - origin).cross(point(i + 1) - origin))
        .sum::<DVec3>();
    let n = normal.abs();
    let axis = if n.x >= n.y && n.x >= n.z {
        0
    } else if n.y >= n.z {
        1
    } else {
        2
    };
    if n[axis] == 0.0 {
        return Ok(());
    }
    let project = |i| {
        let p = point(i) - origin;
        glam::DVec2::new(p[(axis + 1) % 3], p[(axis + 2) % 3])
    };
    let sign = normal[axis].signum();
    let convex = (0..face.len()).all(|i| {
        let a = project(i);
        let b = project((i + 1) % face.len());
        let c = project((i + 2) % face.len());
        (b - a).perp_dot(c - b) * sign >= 0.0
    });
    if convex {
        for i in 1..face.len() - 1 {
            [0, i, i + 1].into_iter().for_each(&mut push);
        }
    } else {
        let points: Vec<_> = (0..face.len())
            .flat_map(|i| project(i).to_array())
            .collect();
        let triangles = earcutr::earcut(&points, &[], 2)
            .map_err(|error| anyhow::anyhow!("多边形三角化失败：{error}"))?;
        for triangle in triangles.chunks_exact(3) {
            let (a, mut b, mut c) = (triangle[0], triangle[1], triangle[2]);
            if (project(b) - project(a)).perp_dot(project(c) - project(a)) * sign < 0.0 {
                std::mem::swap(&mut b, &mut c);
            }
            [a, b, c].into_iter().for_each(&mut push);
        }
    }
    Ok(())
}
