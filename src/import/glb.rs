use crate::i18n::text;
use std::borrow::Cow;

use anyhow::{Context, Result, bail, ensure};
use draco_gltf::meshopt::{MeshoptFilter, MeshoptMode, decode_buffer_view};
use glam::{Mat4, Vec2, Vec3, Vec4};
use gltf::{
    accessor::{DataType, Item, Iter},
    mesh::{Mode, Semantic},
    texture::{MagFilter, MinFilter, Sampler, WrappingMode},
};
use serde_json::Value;

use super::{Resources, add_image};
use crate::model::{
    Alpha, Channel, Clip, Filter, Interpolation, Map, Material, Mesh, Model, Node, Sampling, Track,
    Vertex, Wrap, smooth_normals,
};

const DRACO: &str = "KHR_draco_mesh_compression";
const MESHOPT: &str = "EXT_meshopt_compression";
const MESHOPT_KHR: &str = "KHR_meshopt_compression";
const THUMBNAIL_BUFFER_BYTES: usize = 64 * 1024 * 1024;

pub fn load(bytes: &[u8], resources: Option<&Resources<'_>>) -> Result<Model> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let (json, binary) = unpack(bytes)?;
    let raw: Value = serde_json::from_slice(&json).context("glTF 场景描述无效")?;
    ensure!(
        raw["asset"]["version"].as_str() == Some("2.0"),
        "需要 glTF 2.0 模型"
    );
    let embedded = resources.is_some_and(|r| r.embedded);
    let bounded = resources.is_none() || embedded;
    if embedded {
        for property in ["buffers", "images"] {
            ensure!(
                raw[property]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|entry| entry.get("uri").is_none()),
                "GLB uses sidecar data"
            );
        }
    }
    if bounded {
        check_thumbnail_limits(&raw)?;
    }
    let extensions: Vec<_> = raw["extensionsUsed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let decoded;
    let (json, binary, raw) = if extensions.contains(&DRACO) {
        let resolver = |uri: &str| {
            resources
                .and_then(|r| r.read_uri(uri).ok())
                .ok_or_else(|| draco_gltf::GltfError::ExternalResourceDenied(uri.to_owned()))
        };
        let mut options = draco_gltf::ImportOptions::default();
        if !bounded {
            options.resolver = Some(&resolver);
        }
        if bounded {
            check_draco_thumbnail_limits(&raw)?;
            options.limits.max_resource_bytes = Some(THUMBNAIL_BUFFER_BYTES);
            options.limits.max_total_buffer_bytes = Some(THUMBNAIL_BUFFER_BYTES);
            options.draco_decode_limits = options
                .draco_decode_limits
                .with_max_points(550_000)
                .with_max_faces(450_000)
                .with_max_decoded_bytes(32 * 1024 * 1024);
        }
        let mut scene = draco_gltf::import_slice_with_options(bytes, &options)
            .context("无法读取 Draco 模型")?;
        scene.decompress_in_place().context("Draco 解码失败")?;
        decoded = scene.to_bytes(draco_gltf::OutputFormat::GlbV2)?;
        let new = gltf::binary::Glb::from_slice(&decoded)?;
        let json = serde_json::from_slice(&new.json)?;
        if bounded {
            check_thumbnail_limits(&json)?;
        }
        (new.json, new.bin, json)
    } else {
        (json, binary, raw)
    };
    let document = gltf::Gltf::from_slice_without_validation(&json)?.document;
    let mut buffers = document
        .buffers()
        .map(|buffer| -> Result<Cow<'_, [u8]>> {
            let bytes = match buffer.source() {
                gltf::buffer::Source::Bin => binary
                    .as_deref()
                    .map(Cow::Borrowed)
                    .context("模型缺少二进制缓冲区")?,
                gltf::buffer::Source::Uri(uri) if uri.starts_with("data:") => {
                    Cow::Owned(draco_gltf::resolve_resource_uri(
                        uri,
                        None,
                        resources.is_none().then_some(THUMBNAIL_BUFFER_BYTES),
                    )?)
                }
                gltf::buffer::Source::Uri(uri) => {
                    let resources = resources.context("缩略图需要内嵌网格数据")?;
                    Cow::Owned(resources.read_uri(uri).with_context(|| {
                        let decoded = percent_encoding::percent_decode_str(uri).decode_utf8_lossy();
                        let name = decoded
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .take(120)
                            .collect::<String>();
                        format!("{}  {name}", text().buffer_failed)
                    })?)
                }
            };
            Ok(bytes)
        })
        .collect::<Vec<_>>();
    if let Some(views) = raw["bufferViews"].as_array() {
        for view in views {
            let extension = &view["extensions"];
            let Some(ext) = extension
                .get(MESHOPT)
                .or_else(|| extension.get(MESHOPT_KHR))
            else {
                continue;
            };
            let source = field(ext, "buffer")?;
            let start = optional_offset(ext);
            let end = start
                .checked_add(field(ext, "byteLength")?)
                .context("Meshopt 缓冲区溢出")?;
            let src = buffers
                .get(source)
                .context("缺少 Meshopt 源数据")?
                .as_ref()
                .map_err(|err| anyhow::anyhow!("{err}"))?
                .get(start..end)
                .context("Meshopt 源数据长度无效")?;
            let count = field(ext, "count")?;
            let stride = field(ext, "byteStride")?;
            let len = field(view, "byteLength")?;
            ensure!(
                count.checked_mul(stride) == Some(len) && len <= 1 << 30,
                "Meshopt 目标长度无效"
            );
            let mut out = vec![0; len];
            let mode = MeshoptMode::from_name(ext["mode"].as_str().context("缺少 Meshopt 模式")?)?;
            let filter = MeshoptFilter::from_name(ext["filter"].as_str().unwrap_or("NONE"))?;
            decode_buffer_view(&mut out, src, mode, filter, count, stride)?;
            let target = field(view, "buffer")?;
            let offset = optional_offset(view);
            let target_len = field(&raw["buffers"][target], "byteLength")?;
            ensure!(target_len <= 1 << 30, "Meshopt 目标缓冲区过大");
            let dst = buffers.get_mut(target).context("缺少 Meshopt 目标缓冲区")?;
            if dst
                .as_ref()
                .map_or(true, |buffer| buffer.len() < target_len)
            {
                *dst = Ok(Cow::Owned(vec![0; target_len]));
            }
            let end = offset.checked_add(len).context("Meshopt 目标缓冲区溢出")?;
            dst.as_mut()
                .expect("target initialized")
                .to_mut()
                .get_mut(offset..end)
                .context("Meshopt 目标长度无效")?
                .copy_from_slice(&out);
        }
    }
    // Meshopt can populate a buffer without its own URI. Report the original
    // read error only after that step, leaving image-only failures relinkable.
    if buffers.iter().any(Result::is_err) {
        for view in document.accessors().filter_map(|accessor| accessor.view()) {
            if let Some(Err(error)) = buffers.get(view.buffer().index()) {
                bail!("{error:#}");
            }
        }
    }
    let get_buffer =
        |buffer: gltf::Buffer<'_>| buffers.get(buffer.index())?.as_ref().ok().map(Cow::as_ref);

    let mut model = Model::new();
    let mut images = Vec::new();
    let mut image_bytes = 0usize;
    for (resources, image) in resources
        .into_iter()
        .flat_map(|r| document.images().map(move |i| (r, i)))
    {
        let (name, data) = match image.source() {
            gltf::image::Source::View { view, mime_type: _ } => {
                if embedded {
                    image_bytes = image_bytes.saturating_add(view.length());
                    ensure!(
                        image_bytes <= 24 * 1024 * 1024,
                        "Too much embedded texture data"
                    );
                }
                let start = view.offset();
                let bytes = get_buffer(view.buffer())
                    .and_then(|data| data.get(start..start.saturating_add(view.length())));
                (
                    image.name().unwrap_or(text().embedded),
                    bytes.map(Cow::Borrowed).context(text().invalid_texture),
                )
            }
            gltf::image::Source::Uri { uri, mime_type: _ } => (
                if uri.starts_with("data:") {
                    image.name().unwrap_or(text().embedded)
                } else {
                    uri
                },
                resources.read_uri(uri).map(Cow::Owned),
            ),
        };
        images.push(add_image(&mut model, name, data, resources));
    }
    let texture_ref = |texture: gltf::Texture<'_>, uv| {
        let data = &raw["textures"][texture.index()];
        let i = data["extensions"]["KHR_texture_basisu"]["source"]
            .as_u64()
            .or_else(|| data["extensions"]["EXT_texture_webp"]["source"].as_u64())
            .or_else(|| data["source"].as_u64())? as usize;
        let mut map = Map::new(*images.get(i)?, uv);
        map.sampling = sampling(texture.sampler());
        Some(map)
    };
    let map = |info: gltf::texture::Info<'_>| {
        let mut map = texture_ref(info.texture(), info.tex_coord())?;
        if let Some(transform) = info.texture_transform() {
            map.scale = Vec2::from_array(transform.scale());
            map.offset = Vec2::from_array(transform.offset());
            map.rotation = transform.rotation();
            map.uv_set = transform.tex_coord().unwrap_or(map.uv_set);
        }
        Some(map)
    };
    for material in document.materials() {
        let pbr = material.pbr_metallic_roughness();
        model.materials.push(Material {
            color: pbr.base_color_factor(),
            emissive: material.emissive_factor(),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor(),
            normal_scale: material.normal_texture().map_or(1.0, |info| info.scale()),
            occlusion_strength: material
                .occlusion_texture()
                .map_or(1.0, |info| info.strength()),
            alpha: match material.alpha_mode() {
                gltf::material::AlphaMode::Mask => Alpha::Mask,
                gltf::material::AlphaMode::Blend => Alpha::Blend,
                _ => Alpha::Opaque,
            },
            alpha_cutoff: material.alpha_cutoff().unwrap_or(0.5),
            double_sided: material.double_sided(),
            unlit: material.unlit(),
            maps: [
                pbr.base_color_texture().and_then(map),
                pbr.metallic_roughness_texture().and_then(map),
                material.normal_texture().and_then(|info| {
                    texture_ref(info.texture(), info.tex_coord()).map(|map| {
                        apply_uv_transform(map, info.extension_value("KHR_texture_transform"))
                    })
                }),
                material.occlusion_texture().and_then(|info| {
                    texture_ref(info.texture(), info.tex_coord()).map(|map| {
                        apply_uv_transform(map, info.extension_value("KHR_texture_transform"))
                    })
                }),
                material.emissive_texture().and_then(map),
            ],
        });
    }
    let default_material = model.materials.len();
    model.materials.push(Material {
        color: [1.0; 4],
        metallic: 1.0,
        roughness: 1.0,
        ..Default::default()
    });

    let mut parents = vec![None; document.nodes().len()];
    for node in document.nodes() {
        for child in node.children() {
            parents[child.index()] = Some(node.index());
        }
    }
    model.nodes = document
        .nodes()
        .map(|node| {
            Node::new(
                parents[node.index()],
                Mat4::from_cols_array_2d(&node.transform().matrix()),
            )
        })
        .collect();
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .context("glTF 中没有场景")?;
    let mut stack: Vec<_> = scene.nodes().collect();
    let mut seen = vec![false; model.nodes.len()];
    let mut thumbnail_vertices = 0;
    let mut thumbnail_indices = 0;
    let mut joint_count = 0;
    while let Some(node) = stack.pop() {
        let i = node.index();
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        stack.extend(node.children());
        let Some(mesh) = node.mesh() else {
            continue;
        };
        let joints = resources
            .and_then(|_| node.skin())
            .map(|skin| {
                let inverse = skin
                    .reader(get_buffer)
                    .read_inverse_bind_matrices()
                    .into_iter()
                    .flatten()
                    .map(|matrix| Mat4::from_cols_array_2d(&matrix))
                    .chain(std::iter::repeat(Mat4::IDENTITY));
                skin.joints()
                    .map(|joint| joint.index())
                    .zip(inverse)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for primitive in mesh.primitives() {
            if !matches!(
                primitive.mode(),
                Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
            ) {
                continue;
            }
            if bounded {
                if embedded {
                    joint_count += joints.len();
                    ensure!(
                        joint_count <= 65536 && model.meshes.len() < 8192,
                        "Too many mesh instances"
                    );
                }
                let vertices = primitive.get(&Semantic::Positions).map_or(0, |a| a.count());
                thumbnail_vertices += vertices;
                thumbnail_indices += primitive.indices().map_or(vertices, |a| a.count())
                    * if primitive.mode() == Mode::Triangles {
                        1
                    } else {
                        3
                    };
                ensure!(
                    thumbnail_vertices <= 550_000 && thumbnail_indices <= 1_350_000,
                    "网格过大，已跳过缩略图"
                );
            }
            let positions = attribute(primitive.get(&Semantic::Positions), get_buffer)?;
            let positions = positions.context("网格缺少顶点坐标")?;
            let (normals, uv, uv2) = if resources.is_some() {
                (
                    attribute(primitive.get(&Semantic::Normals), get_buffer)?,
                    attribute(primitive.get(&Semantic::TexCoords(0)), get_buffer)?
                        .unwrap_or_default(),
                    attribute(primitive.get(&Semantic::TexCoords(1)), get_buffer)?
                        .unwrap_or_default(),
                )
            } else {
                (None, Vec::new(), Vec::new())
            };
            let reader = primitive.reader(get_buffer);
            let weights: Vec<_> = resources
                .and_then(|_| reader.read_weights(0))
                .into_iter()
                .flat_map(|item| item.into_f32())
                .collect();
            let bones: Vec<_> = resources
                .and_then(|_| reader.read_joints(0))
                .into_iter()
                .flat_map(|item| item.into_u16())
                .collect();
            let colors: Vec<_> = reader
                .read_colors(0)
                .into_iter()
                .flat_map(|item| item.into_rgba_f32())
                .take(positions.len())
                .collect();
            let mut vertices: Vec<_> = positions
                .into_iter()
                .enumerate()
                .map(|(n, position)| Vertex {
                    position,
                    normal: normals
                        .as_ref()
                        .and_then(|values| values.get(n))
                        .copied()
                        .unwrap_or_default(),
                    uv: uv.get(n).copied().unwrap_or_default(),
                    uv2: uv2.get(n).copied().unwrap_or_default(),
                    joints: bones.get(n).copied().unwrap_or_default().map(u32::from),
                    weights: weights.get(n).copied().unwrap_or_default(),
                    color: colors.get(n).copied().unwrap_or([1.0; 4]),
                })
                .collect();
            let mut indices: Vec<_> = if primitive.indices().is_some() {
                reader
                    .read_indices()
                    .context("无法读取网格索引，请检查模型引用的二进制文件是否齐全")?
                    .into_u32()
                    .collect()
            } else {
                (0..vertices.len() as u32).collect()
            };
            ensure!(
                indices
                    .iter()
                    .all(|&index| (index as usize) < vertices.len()),
                "网格索引超出顶点范围"
            );
            if primitive.mode() != Mode::Triangles {
                indices = (2..indices.len())
                    .flat_map(|k| {
                        if primitive.mode() == Mode::TriangleFan {
                            [indices[0], indices[k - 1], indices[k]]
                        } else if k % 2 == 0 {
                            [indices[k - 2], indices[k - 1], indices[k]]
                        } else {
                            [indices[k - 1], indices[k - 2], indices[k]]
                        }
                    })
                    .collect();
            }
            if indices.len() < 3 {
                continue;
            }
            if resources.is_some() && normals.is_none() {
                smooth_normals(&mut vertices, &indices);
            }
            model.meshes.push(Mesh {
                vertices,
                indices,
                node: i,
                joints: joints.clone(),
                geometry_to_node: Mat4::IDENTITY,
                material: primitive.material().index().unwrap_or(default_material),
                center: Vec3::ZERO,
            });
        }
    }

    if resources.is_none() {
        return Ok(model);
    }
    let mut key_count = 0usize;
    for animation in document.animations() {
        use gltf::animation::{Interpolation as GltfInterpolation, util::ReadOutputs};
        let mut tracks = Vec::new();
        let mut duration: f32 = 0.0;
        for channel in animation.channels() {
            if embedded {
                let sampler = channel.sampler();
                key_count = key_count
                    .saturating_add(sampler.input().count())
                    .saturating_add(sampler.output().count());
                ensure!(
                    key_count <= 1_000_000,
                    "Too many animation samples for preloading"
                );
            }
            let reader = channel.reader(get_buffer);
            let Some(times) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<_> = times.collect();
            if times.is_empty() {
                continue;
            }
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            let (property, values): (_, Vec<_>) = match outputs {
                ReadOutputs::Translations(list) => (
                    Channel::Translation,
                    list.map(|v| Vec4::new(v[0], v[1], v[2], 0.0)).collect(),
                ),
                ReadOutputs::Rotations(list) => (
                    Channel::Rotation,
                    list.into_f32().map(Vec4::from_array).collect(),
                ),
                ReadOutputs::Scales(list) => (
                    Channel::Scale,
                    list.map(|v| Vec4::new(v[0], v[1], v[2], 0.0)).collect(),
                ),
                ReadOutputs::MorphTargetWeights(_) => {
                    if !model.warnings.iter().any(|warning| warning == text().morph) {
                        model.warnings.push(text().morph.into());
                    }
                    continue;
                }
            };
            let interpolation = match channel.sampler().interpolation() {
                GltfInterpolation::Linear => Interpolation::Linear,
                GltfInterpolation::Step => Interpolation::Step,
                GltfInterpolation::CubicSpline => Interpolation::Cubic,
            };
            let span = if interpolation == Interpolation::Cubic {
                3
            } else {
                1
            };
            ensure!(
                values.len() == times.len() * span,
                "动画时间与关键帧数量不符"
            );
            duration = duration.max(*times.last().expect("nonempty times"));
            tracks.push(Track {
                node: channel.target().node().index(),
                channel: property,
                interpolation,
                times,
                values,
            });
        }
        if !tracks.is_empty() && duration > 0.0 {
            let name = animation
                .name()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{} {}", text().clip, animation.index() + 1));
            model.clips.push(Clip {
                name,
                duration,
                tracks,
            });
        }
    }
    Ok(model)
}

type GltfParts<'a> = (Cow<'a, [u8]>, Option<Cow<'a, [u8]>>);

fn unpack(bytes: &[u8]) -> Result<GltfParts<'_>> {
    if bytes.trim_ascii_start().starts_with(b"{") {
        return Ok((Cow::Borrowed(bytes), None));
    }
    let data = gltf::binary::Glb::from_slice(bytes).context("GLB 文件头无效")?;
    Ok((data.json, data.bin))
}

fn check_thumbnail_limits(raw: &Value) -> Result<()> {
    for (property, count, capacity) in [
        ("buffers", "byteLength", THUMBNAIL_BUFFER_BYTES),
        ("bufferViews", "byteLength", THUMBNAIL_BUFFER_BYTES),
        ("accessors", "count", 4_000_000),
    ] {
        let mut total = 0usize;
        for entry in raw[property].as_array().into_iter().flatten() {
            total = total.saturating_add(field(entry, count)?);
            ensure!(total <= capacity, "GLB 数据过大，已跳过缩略图");
        }
    }
    for property in ["nodes", "meshes", "materials", "images", "textures"] {
        ensure!(
            raw[property]
                .as_array()
                .is_none_or(|entries| entries.len() <= 8192),
            "GLB 场景过大，已跳过缩略图"
        );
    }
    Ok(())
}

fn check_draco_thumbnail_limits(raw: &Value) -> Result<()> {
    let mut expanded = 0usize;
    let mut primitive_count = 0;
    for mesh in raw["meshes"].as_array().into_iter().flatten() {
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            if primitive["extensions"][DRACO].is_null() {
                continue;
            }
            primitive_count += 1;
            ensure!(primitive_count <= 2048, "Draco 图元过多，已跳过缩略图");
            ensure!(
                primitive["mode"].as_u64().unwrap_or(4) == 4,
                "Draco 缩略图需要三角形图元"
            );
            let indices = field(primitive, "indices")?;
            let attributes = primitive["attributes"]
                .as_object()
                .context("缺少 Draco 属性")?;
            // The decoder checks reconstructed counts against these accessors.
            // Count each use, including shared accessors that are expanded again.
            for index in attributes
                .values()
                .chain(std::iter::once(&primitive["indices"]))
            {
                let index = index.as_u64().context("Draco 属性索引无效")? as usize;
                let entry = &raw["accessors"][index];
                let components = match entry["type"].as_str() {
                    Some("SCALAR") => 1,
                    Some("VEC2") => 2,
                    Some("VEC3") => 3,
                    Some("VEC4" | "MAT2") => 4,
                    Some("MAT3") => 9,
                    Some("MAT4") => 16,
                    _ => bail!("Draco 属性类型无效"),
                };
                let count = field(entry, "count")?;
                if index == indices {
                    ensure!(count <= 1_350_000, "Draco 索引过多");
                }
                expanded = expanded.saturating_add(count.saturating_mul(4 * components));
                ensure!(
                    expanded <= THUMBNAIL_BUFFER_BYTES,
                    "Draco 数据过大，已跳过缩略图"
                );
            }
        }
    }
    Ok(())
}

fn sampling(sampler: Sampler<'_>) -> Sampling {
    let wrap = |mode| match mode {
        WrappingMode::ClampToEdge => Wrap::Clamp,
        WrappingMode::MirroredRepeat => Wrap::Mirror,
        WrappingMode::Repeat => Wrap::Repeat,
    };
    let (min, mip) = match sampler.min_filter() {
        Some(MinFilter::Nearest) => (Filter::Nearest, None),
        Some(MinFilter::NearestMipmapNearest) => (Filter::Nearest, Some(Filter::Nearest)),
        Some(MinFilter::LinearMipmapNearest) => (Filter::Linear, Some(Filter::Nearest)),
        Some(MinFilter::NearestMipmapLinear) => (Filter::Nearest, Some(Filter::Linear)),
        Some(MinFilter::LinearMipmapLinear) => (Filter::Linear, Some(Filter::Linear)),
        Some(MinFilter::Linear) | None => (Filter::Linear, None),
    };
    Sampling {
        u: wrap(sampler.wrap_s()),
        v: wrap(sampler.wrap_t()),
        mag: if sampler.mag_filter() == Some(MagFilter::Nearest) {
            Filter::Nearest
        } else {
            Filter::Linear
        },
        min,
        mip,
    }
}

fn field(json: &Value, key: &str) -> Result<usize> {
    json.get(key)
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .with_context(|| format!("缺少缓冲区属性 {key}"))
}

fn apply_uv_transform(mut map: Map, extension: Option<&Value>) -> Map {
    let Some(extra) = extension else {
        return map;
    };
    let vec2 = |field: &str| {
        let points = extra.get(field)?.as_array()?;
        Some(Vec2::new(
            points.first()?.as_f64()? as f32,
            points.get(1)?.as_f64()? as f32,
        ))
    };
    map.scale = vec2("scale").unwrap_or(map.scale);
    map.offset = vec2("offset").unwrap_or(map.offset);
    map.rotation = extra["rotation"]
        .as_f64()
        .map_or(map.rotation, |v| v as f32);
    map.uv_set = extra["texCoord"].as_u64().map_or(map.uv_set, |v| v as u32);
    map
}

fn optional_offset(json: &Value) -> usize {
    json["byteOffset"].as_u64().unwrap_or(0) as usize
}

fn attribute<'a, const N: usize>(
    accessor: Option<gltf::Accessor<'a>>,
    buffer: impl Clone + Fn(gltf::Buffer<'a>) -> Option<&'a [u8]>,
) -> Result<Option<Vec<[f32; N]>>>
where
    [f32; N]: Item,
    [i8; N]: Item,
    [u8; N]: Item,
    [i16; N]: Item,
    [u16; N]: Item,
{
    let Some(accessor) = accessor else {
        return Ok(None);
    };
    let normalized = accessor.normalized();
    macro_rules! read {
        ($ty:ty, $max:expr) => {{
            let max = if normalized { $max } else { 1.0 };
            Iter::<[$ty; N]>::new(accessor, buffer)
                .context("网格属性缓冲区无效")?
                .map(|values| {
                    values.map(|value| {
                        (value as f32 / max).max(if normalized { -1.0 } else { f32::NEG_INFINITY })
                    })
                })
                .collect()
        }};
    }
    let result = match accessor.data_type() {
        DataType::F32 => Iter::<[f32; N]>::new(accessor, buffer)
            .context("网格属性缓冲区无效")?
            .collect(),
        DataType::I8 => read!(i8, 127.0),
        DataType::U8 => read!(u8, 255.0),
        DataType::I16 => read!(i16, 32767.0),
        DataType::U16 => read!(u16, 65535.0),
        _ => bail!("不支持的网格属性类型"),
    };
    Ok(Some(result))
}
