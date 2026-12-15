use anyhow::{Result, ensure};
use glam::{DMat4, DVec3, DVec4, Vec3, Vec4};
use model_preview::{
    import,
    model::{Alpha, Pose},
};

const MAX_TRIANGLES: usize = 450_000;
const DEFAULT_COLOR: Vec3 = Vec3::new(0.49, 0.58, 0.72);

pub struct Triangle {
    pub corners: [DVec3; 3],
    pub color: Vec3,
}

pub fn load(bytes: &[u8]) -> Result<Vec<Triangle>> {
    if let Some(model) = import::load_thumbnail_mesh(bytes) {
        return from_model(model?);
    }
    fbx_or_obj(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

fn from_model(model: model_preview::model::Model) -> Result<Vec<Triangle>> {
    ensure!(
        model.triangle_count() <= MAX_TRIANGLES,
        "网格过大，已跳过缩略图"
    );
    let mut pose = Pose::default();
    model.sample(None, 0.0, &mut pose);
    let mut triangles = Vec::with_capacity(model.triangle_count());
    for mesh in &model.meshes {
        let transform = (pose.world[mesh.node] * mesh.geometry_to_node).as_dmat4();
        let material = &model.materials[mesh.material];
        let base = Vec4::from_array(material.color);
        if material.alpha == Alpha::Blend && base.w <= 0.01 {
            continue;
        }
        for triangle in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[triangle[i] as usize]);
            let color =
                (Vec4::from_array(a.color) + Vec4::from_array(b.color) + Vec4::from_array(c.color))
                    / 3.0;
            if material.alpha == Alpha::Mask && base.w * color.w < material.alpha_cutoff {
                continue;
            }
            triangles.push(Triangle {
                corners: [a, b, c]
                    .map(|v| transform.transform_point3(Vec3::from_array(v.position).as_dvec3())),
                color: (base * color).truncate(),
            });
        }
    }
    Ok(triangles)
}

fn fbx_or_obj(bytes: &[u8]) -> Result<Vec<Triangle>> {
    let limits = || ufbx::AllocatorOpts {
        memory_limit: 96 * 1024 * 1024,
        ..Default::default()
    };
    let scene = ufbx::load_memory(
        bytes,
        ufbx::LoadOpts {
            temp_allocator: limits(),
            result_allocator: limits(),
            target_axes: ufbx::axes_right_handed_y_up(),
            target_unit_meters: 1.0,
            ignore_animation: true,
            ignore_embedded: true,
            load_external_files: false,
            ignore_missing_external_files: true,
            skip_skin_vertices: true,
            node_depth_limit: 128,
            ..Default::default()
        },
    )
    .map_err(|error| anyhow::anyhow!("无法读取缩略图网格：{}", error.description))?;
    ensure!(
        matches!(
            scene.metadata.file_format,
            ufbx::FileFormat::Fbx | ufbx::FileFormat::Obj
        ),
        "不支持的缩略图格式"
    );
    let mut triangles = Vec::new();
    for node in &scene.nodes {
        let Some(mesh) = node.mesh.as_deref().filter(|_| node.visible) else {
            continue;
        };
        ensure!(
            triangles.len().saturating_add(mesh.num_triangles) <= MAX_TRIANGLES
                && mesh.max_face_triangles <= 256,
            "网格过大，已跳过缩略图"
        );
        let mut indices = vec![0; 3 * mesh.max_face_triangles];
        let world = node.geometry_to_world;
        let transform = DMat4::from_cols(
            DVec4::new(world.m00, world.m10, world.m20, 0.0),
            DVec4::new(world.m01, world.m11, world.m21, 0.0),
            DVec4::new(world.m02, world.m12, world.m22, 0.0),
            DVec4::new(world.m03, world.m13, world.m23, 1.0),
        );
        for (i, &face) in mesh.faces.iter().enumerate() {
            if face.num_indices < 3 {
                continue;
            }
            let color = mesh
                .face_material
                .get(i)
                .and_then(|&index| node.materials.get(index as usize))
                .map_or(DEFAULT_COLOR, |material| {
                    let pbr = &material.pbr.base_color;
                    let base = if pbr.has_value {
                        pbr
                    } else {
                        &material.fbx.diffuse_color
                    };
                    let c = base.value_vec4;
                    if base.has_value {
                        Vec3::new(c.x as f32, c.y as f32, c.z as f32)
                    } else {
                        DEFAULT_COLOR
                    }
                });
            let count = ufbx::triangulate_face(&mut indices, mesh, face) as usize;
            for tri in indices[..count * 3].chunks_exact(3) {
                let corners = [0, 1, 2].map(|i| {
                    let p = mesh.vertex_position[tri[i] as usize];
                    transform.transform_point3(DVec3::new(p.x, p.y, p.z))
                });
                let color = if mesh.vertex_color.exists {
                    let vertex_color: Vec3 = tri
                        .iter()
                        .map(|&index| {
                            let c = mesh.vertex_color[index as usize];
                            Vec3::new(c.x as f32, c.y as f32, c.z as f32)
                        })
                        .sum();
                    color * vertex_color / 3.0
                } else {
                    color
                };
                triangles.push(Triangle { corners, color });
            }
        }
    }
    Ok(triangles)
}
