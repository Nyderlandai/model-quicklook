use crate::i18n::text;
use std::{borrow::Cow, collections::HashMap, fs};

use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3, Vec4};

use super::{Resources, add_image};
use crate::model::{
    Alpha, Channel, Clip, Interpolation, Map, Material, Mesh, Model, Node, Track, Vertex, Wrap,
};

pub fn load(bytes: &[u8], resources: &Resources<'_>) -> Result<Model> {
    let scene = ufbx::load_memory(
        bytes,
        ufbx::LoadOpts {
            target_axes: ufbx::axes_right_handed_y_up(),
            target_unit_meters: 1.0,
            generate_missing_normals: true,
            inherit_mode_handling: ufbx::InheritModeHandling::HelperNodes,
            ..Default::default()
        },
    )
    .map_err(|error| anyhow::anyhow!("Invalid or unsupported FBX. {}", error.description))?;
    let mut model = Model::new();
    let mut textures = HashMap::new();
    for source in &scene.materials {
        let pbr = &source.pbr;
        let fallback = &source.fbx;
        let base = if pbr.base_color.has_value || pbr.base_color.texture.is_some() {
            &pbr.base_color
        } else {
            &fallback.diffuse_color
        };
        let base_value = if base.has_value {
            vec4(base.value_vec4).to_array()
        } else {
            [0.8; 4]
        };
        let alpha = opacity(source);
        let factor = if pbr.base_factor.has_value {
            pbr.base_factor.value_vec4.x as f32
        } else {
            1.0
        };
        let roughness = if pbr.roughness.has_value {
            pbr.roughness.value_vec4.x as f32
        } else {
            0.65
        };
        let metallic = if pbr.metalness.has_value {
            pbr.metalness.value_vec4.x as f32
        } else {
            0.0
        };
        let normal = if pbr.normal_map.texture.is_some() {
            &pbr.normal_map
        } else {
            &fallback.normal_map
        };
        let emissive = vec4(pbr.emission_color.value_vec4).truncate()
            * pbr.emission_factor.value_vec4.x as f32;
        let mut find_texture = |map: &ufbx::MaterialMap| -> Option<Map> {
            let original = map.texture.as_deref()?;
            let texture = original
                .file_textures
                .first()
                .map(AsRef::as_ref)
                .unwrap_or(original);
            let index = *textures.entry(texture.element.typed_id).or_insert_with(|| {
                let filename: &str = texture.relative_filename.as_ref();
                let name = if filename.is_empty() {
                    texture.filename.as_ref()
                } else {
                    filename
                };
                let embedded: &[u8] = if texture.content.is_empty() {
                    texture
                        .video
                        .as_deref()
                        .map(|video| video.content.as_ref())
                        .unwrap_or_default()
                } else {
                    texture.content.as_ref()
                };
                let data = if embedded.is_empty() {
                    resources
                        .resolve(name)
                        .and_then(|path| fs::read(path).ok())
                        .map(Cow::Owned)
                        .context(text().not_found)
                } else {
                    Ok(Cow::Borrowed(embedded))
                };
                add_image(&mut model, name, data, resources.cache)
            });
            let mut output = Map::new(index, 0);
            let wrap = |mode| match mode {
                ufbx::WrapMode::Repeat => Wrap::Repeat,
                ufbx::WrapMode::Clamp => Wrap::Clamp,
            };
            output.sampling.u = wrap(texture.wrap_u);
            output.sampling.v = wrap(texture.wrap_v);
            if texture.has_uv_transform {
                let uv = texture.uv_to_texture;
                output.scale = Vec2::new(uv.m00.hypot(uv.m10) as f32, uv.m01.hypot(uv.m11) as f32);
                output.rotation = -uv.m10.atan2(uv.m00) as f32;
                output.offset = Vec2::new((uv.m03 + uv.m01) as f32, (1.0 - uv.m13 - uv.m11) as f32);
            }
            Some(output)
        };
        let maps = [
            find_texture(base),
            None,
            find_texture(normal),
            None,
            find_texture(&pbr.emission_color),
        ];
        model.materials.push(Material {
            color: [
                base_value[0] * factor,
                base_value[1] * factor,
                base_value[2] * factor,
                alpha,
            ],
            emissive: emissive.to_array(),
            metallic,
            roughness,
            alpha: if alpha < 0.999 {
                Alpha::Blend
            } else {
                Alpha::Opaque
            },
            double_sided: true,
            maps,
            ..Default::default()
        });
    }
    let default_material = model.materials.len();
    model.materials.push(Material {
        double_sided: true,
        ..Default::default()
    });
    model.nodes = scene
        .nodes
        .into_iter()
        .map(|node| {
            Node::new(
                node.parent
                    .as_deref()
                    .map(|parent| parent.element.typed_id as usize),
                matrix(node.node_to_parent),
            )
        })
        .collect();

    for node in &scene.nodes {
        let Some(mesh) = node.mesh.as_deref() else {
            continue;
        };
        if !node.visible || mesh.num_triangles == 0 {
            continue;
        }
        let node_index = node.element.typed_id as usize;
        let skin = mesh.skin_deformers.first().map(AsRef::as_ref);
        let joints = skin
            .map(|skin| {
                skin.clusters
                    .into_iter()
                    .map(|cluster| {
                        cluster
                            .bone_node
                            .as_deref()
                            .map(|bone| {
                                (
                                    bone.element.typed_id as usize,
                                    matrix(cluster.geometry_to_bone),
                                )
                            })
                            .unwrap_or((node_index, Mat4::IDENTITY))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut triangulated = vec![0; mesh.max_face_triangles.max(1) * 3];
        let parts: Vec<(Option<usize>, Vec<u32>)> = if mesh.material_parts.is_empty() {
            vec![(None, (0..mesh.faces.len() as u32).collect::<Vec<_>>())]
        } else {
            mesh.material_parts
                .iter()
                .filter(|part| part.num_triangles > 0)
                .map(|part| {
                    (
                        node.materials
                            .get(part.index as usize)
                            .map(|mat| mat.element.typed_id as usize),
                        part.face_indices.to_vec(),
                    )
                })
                .collect()
        };
        let mut remap = vec![u32::MAX; mesh.num_indices];
        for (material, faces) in parts {
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            for face_index in faces {
                let face = mesh.faces[face_index as usize];
                let triangle_count = ufbx::triangulate_face(&mut triangulated, mesh, face) as usize;
                for &corner in &triangulated[..triangle_count * 3] {
                    let i = corner as usize;
                    if remap[i] == u32::MAX {
                        remap[i] = vertices.len() as u32;
                        vertices.push(vertex(mesh, skin, i));
                    }
                    indices.push(remap[i]);
                }
            }
            if indices.is_empty() {
                continue;
            }
            remap.fill(u32::MAX);
            model.meshes.push(Mesh {
                vertices,
                indices,
                node: node_index,
                geometry_to_node: matrix(node.geometry_to_node),
                joints: joints.clone(),
                material: material.unwrap_or(default_material),
                center: Vec3::ZERO,
            });
        }
    }
    for (index, stack) in scene.anim_stacks.into_iter().enumerate() {
        if stack.time_end <= stack.time_begin {
            continue;
        }
        let baked = ufbx::bake_anim(
            &scene,
            &stack.anim,
            ufbx::BakeOpts {
                resample_rate: 30.0,
                maximum_sample_rate: 120.0,
                ..Default::default()
            },
        )
        .map_err(|error| {
            anyhow::anyhow!("FBX animation conversion failed. {}", error.description)
        })?;
        let start = baked.playback_time_begin;
        let mut tracks = Vec::new();
        for node in &baked.nodes {
            let i = node.typed_id as usize;
            for (channel, keys) in [
                (Channel::Translation, &node.translation_keys),
                (Channel::Scale, &node.scale_keys),
            ] {
                let iterator = keys
                    .iter()
                    .map(|key| (key.time, vec3(key.value).extend(0.0)));
                push_track(&mut tracks, i, channel, start, iterator);
            }
            let rotation = node.rotation_keys.iter().map(|key| {
                (
                    key.time,
                    Vec4::new(
                        key.value.x as f32,
                        key.value.y as f32,
                        key.value.z as f32,
                        key.value.w as f32,
                    ),
                )
            });
            push_track(&mut tracks, i, Channel::Rotation, start, rotation);
        }
        if !tracks.is_empty() && baked.playback_duration > 0.0 {
            let name = stack.element.name.as_ref().trim();
            let name = if name.is_empty() {
                format!("{} {}", text().clip, index + 1)
            } else {
                name.to_owned()
            };
            model.clips.push(Clip {
                name,
                duration: baked.playback_duration as f32,
                tracks,
            });
        }
    }
    if !scene.blend_deformers.is_empty() {
        model.warnings.push(text().morph.into());
    }
    Ok(model)
}

fn push_track(
    tracks: &mut Vec<Track>,
    node: usize,
    channel: Channel,
    start: f64,
    keys: impl Iterator<Item = (f64, Vec4)>,
) {
    let (times, values): (Vec<_>, Vec<_>) = keys
        .map(|(time, value)| ((time - start) as f32, value))
        .unzip();
    if !times.is_empty() {
        tracks.push(Track {
            node,
            channel,
            times,
            values,
            interpolation: Interpolation::Linear,
        });
    }
}

fn opacity(material: &ufbx::Material) -> f32 {
    let legacy = matches!(
        material.shader_type,
        ufbx::ShaderType::FbxLambert
            | ufbx::ShaderType::FbxPhong
            | ufbx::ShaderType::BlenderPhong
            | ufbx::ShaderType::Unknown
    );
    let alpha = if legacy {
        let transparency = &material.fbx.transparency_factor;
        let opacity_from_factor = 1.0 - transparency.value_vec4.x as f32;
        if transparency.has_value && opacity_from_factor > 0.0 && opacity_from_factor < 1.0 {
            opacity_from_factor
        } else {
            // Several exporters use the legacy factor's endpoints as defaults.
            ufbx::find_prop(&material.element.props, "Opacity")
                .map_or(1.0, |prop| prop.value_vec4.x as f32)
        }
    } else if material.pbr.opacity.has_value {
        material.pbr.opacity.value_vec4.x as f32
    } else {
        1.0
    };
    alpha.clamp(0.0, 1.0)
}

fn vertex(mesh: &ufbx::Mesh, skin: Option<&ufbx::SkinDeformer>, i: usize) -> Vertex {
    let position = vec3(mesh.vertex_position[i]).to_array();
    let normal = if mesh.vertex_normal.exists {
        vec3(mesh.vertex_normal[i]).to_array()
    } else {
        [0.0, 1.0, 0.0]
    };
    let uv = if mesh.vertex_uv.exists {
        let p = mesh.vertex_uv[i];
        [p.x as f32, 1.0 - p.y as f32]
    } else {
        [0.0; 2]
    };
    let color = if mesh.vertex_color.exists {
        vec4(mesh.vertex_color[i]).to_array()
    } else {
        [1.0; 4]
    };
    let mut result = Vertex {
        position,
        normal,
        uv,
        uv2: uv,
        color,
        ..Default::default()
    };
    if let Some(skin) = skin {
        let vert = skin.vertices[mesh.vertex_indices[i] as usize];
        let begin = vert.weight_begin as usize;
        let weights = &skin.weights.as_ref()[begin..begin + vert.num_weights.min(4) as usize];
        for (slot, weight) in weights.iter().enumerate() {
            result.joints[slot] = weight.cluster_index;
            result.weights[slot] = weight.weight as f32;
        }
        let sum: f32 = result.weights.iter().sum();
        if sum > 0.0 {
            result.weights.iter_mut().for_each(|w| *w /= sum);
        }
    }
    result
}

fn vec3(v: ufbx::Vec3) -> glam::Vec3 {
    glam::Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}
fn vec4(v: ufbx::Vec4) -> Vec4 {
    Vec4::new(v.x as f32, v.y as f32, v.z as f32, v.w as f32)
}

fn matrix(m: ufbx::Matrix) -> Mat4 {
    let values = [
        m.m00, m.m10, m.m20, 0.0, m.m01, m.m11, m.m21, 0.0, m.m02, m.m12, m.m22, 0.0, m.m03, m.m13,
        m.m23, 1.0,
    ];
    Mat4::from_cols_array(&values.map(|v| v as f32))
}
