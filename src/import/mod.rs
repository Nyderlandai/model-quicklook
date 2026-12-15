use crate::i18n::text;
mod cache;
mod collada;
mod fbx;
mod glb;
mod obj;
mod off;
mod ply;
mod scene;
mod stl;
mod studio;
mod threemf;

use std::{
    borrow::Cow,
    cell::RefCell,
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use basisu::{DecodeFlags, TargetFormat, Transcoder};
use percent_encoding::percent_decode_str;

use crate::model::{MissingTexture, Model, Texture};
pub use cache::TextureCache;

pub const MODEL_EXTENSIONS: &[&str] = &[
    "glb", "gltf", "fbx", "obj", "stl", "ply", "3mf", "dae", "3ds", "off",
];
pub const FORMAT_LIST: &str = "GLB · glTF · FBX · OBJ · STL · PLY · 3MF · DAE · 3DS · OFF";
const UNCOLORED_MESH: [f32; 4] = [0.36, 0.48, 0.63, 1.0];

pub fn is_model(path: &Path) -> bool {
    extension(path).is_some_and(|ext| {
        MODEL_EXTENSIONS
            .iter()
            .any(|format| ext.eq_ignore_ascii_case(format))
    })
}

fn extension(path: &Path) -> Option<&str> {
    path.extension().and_then(|ext| ext.to_str())
}

pub fn load(path: &Path, companions: &[PathBuf]) -> Result<Model> {
    load_with_cache(path, companions, &TextureCache::default())
}

pub fn load_with_cache(path: &Path, companions: &[PathBuf], cache: &TextureCache) -> Result<Model> {
    let file = fs::read(path).context(text().file_read)?;
    import_bytes(path, companions, cache, &file, None, false)
}

/// Encoded image held until the mesh has been sent to the GPU.
pub struct PendingImage {
    pub index: usize,
    pub name: String,
    pub bytes: Vec<u8>,
}

pub fn staged(
    path: &Path,
    companions: &[PathBuf],
    cache: &TextureCache,
    file: &[u8],
) -> Result<(Model, Vec<PendingImage>)> {
    staged_impl(path, companions, cache, file, false)
}

/// Try decoding a neighbouring GLB with the thumbnail resource limits.
/// URI references are rejected so background work only reads the supplied bytes.
pub fn staged_neighbor_glb(file: &[u8]) -> Result<(Model, Vec<PendingImage>)> {
    ensure!(file.starts_with(b"glTF"), "Not a binary glTF file");
    staged_impl(
        Path::new("neighbor.glb"),
        &[],
        &TextureCache::default(),
        file,
        true,
    )
}

fn staged_impl(
    path: &Path,
    companions: &[PathBuf],
    cache: &TextureCache,
    file: &[u8],
    embedded: bool,
) -> Result<(Model, Vec<PendingImage>)> {
    let pending = RefCell::new(Vec::new());
    let model = import_bytes(path, companions, cache, file, Some(&pending), embedded)?;
    let mut pending = pending.into_inner();
    if !pending.is_empty() {
        let mut used = vec![false; model.textures.len()];
        for mesh in &model.meshes {
            for map in model.materials[mesh.material].maps.iter().flatten() {
                used[map.image] = true;
            }
        }
        pending.retain(|image| used[image.index]);
    }
    Ok((model, pending))
}

fn import_bytes(
    path: &Path,
    companions: &[PathBuf],
    cache: &TextureCache,
    file: &[u8],
    pending: Option<&RefCell<Vec<PendingImage>>>,
    embedded: bool,
) -> Result<Model> {
    let resources = Resources {
        embedded,
        pending,
        folder: path.parent().unwrap_or(Path::new(".")),
        companions,
        cache,
    };
    let mut result = match extension(path)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "glb" | "gltf" => glb::load(file, Some(&resources))?,
        "fbx" => fbx::load(file, &resources)?,
        "obj" => obj::load(file, &resources)?,
        "stl" => stl::load(file, false)?,
        "ply" => ply::load(file, false)?,
        "3mf" => threemf::load(file, false)?,
        "dae" => collada::load(file, Some(&resources))?,
        "3ds" => studio::load(file, Some(&resources))?,
        "off" => off::load(file, false)?,
        _ => bail!("支持的模型格式为 {FORMAT_LIST}"),
    };
    result.finish()?;
    if !result.missing_textures.is_empty() {
        let mut used = vec![false; result.textures.len()];
        for mesh in &result.meshes {
            for map in result.materials[mesh.material].maps.iter().flatten() {
                used[map.image] = true;
            }
        }
        result.missing_textures.retain(|image| used[image.image]);
    }
    Ok(result)
}

/// Loads only local, self-contained geometry for Windows thumbnail extraction.
pub fn load_thumbnail_glb(bytes: &[u8]) -> Result<Model> {
    let mut model = glb::load(bytes, None)?;
    model.finish()?;
    Ok(model)
}

/// Shell streams do not always carry a filename. Check the binary layout before
/// testing text signatures, since the first 80 bytes of an STL are arbitrary.
pub fn load_thumbnail_mesh(bytes: &[u8]) -> Option<Result<Model>> {
    let text = bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(bytes)
        .trim_ascii_start();
    let result = if stl::binary_count(bytes).is_some() || text.starts_with(b"solid") {
        stl::load(bytes, true)
    } else if text.starts_with(b"ply\n") || text.starts_with(b"ply\r") {
        ply::load(bytes, true)
    } else if bytes.starts_with(b"glTF") || text.starts_with(b"{") {
        return Some(load_thumbnail_glb(bytes));
    } else if bytes.starts_with(b"PK\x03\x04") {
        threemf::load(bytes, true)
    } else if bytes.starts_with(b"MM") {
        studio::load(bytes, None)
    } else if text.starts_with(b"<") {
        collada::load(bytes, None)
    } else if off::matches(text) {
        off::load(bytes, true)
    } else {
        return None;
    };
    Some(result.and_then(|mut model| {
        model.finish()?;
        Ok(model)
    }))
}

fn static_mesh(vertices: Vec<crate::model::Vertex>, indices: Vec<u32>) -> Result<Model> {
    use crate::model::{Material, Mesh, Node};
    use glam::{Mat4, Vec3};
    ensure!(!indices.is_empty(), "模型中没有可预览的三角网格");
    let mut model = Model::new();
    model.nodes.push(Node::new(None, Mat4::IDENTITY));
    model.materials.push(Material {
        double_sided: true,
        color: [1.0; 4],
        ..Default::default()
    });
    model.meshes.push(Mesh {
        vertices,
        indices,
        node: 0,
        geometry_to_node: Mat4::IDENTITY,
        joints: Vec::new(),
        material: 0,
        center: Vec3::ZERO,
    });
    Ok(model)
}

pub fn load_texture(path: &Path) -> Result<Texture> {
    let data = fs::read(path).context(text().file_read)?;
    decode_texture(&data, &path.to_string_lossy()).context(text().invalid_texture)
}

pub(super) struct Resources<'a> {
    folder: &'a Path,
    companions: &'a [PathBuf],
    cache: &'a TextureCache,
    pending: Option<&'a RefCell<Vec<PendingImage>>>,
    embedded: bool,
}

impl Resources<'_> {
    fn read_uri(&self, uri: &str) -> Result<Vec<u8>> {
        ensure!(
            !self.embedded,
            "External data not available during preloading"
        );
        if let Some(data) = uri.strip_prefix("data:") {
            let (mime, data) = data.split_once(',').context("无效的内嵌数据")?;
            if mime.ends_with(";base64") {
                return Ok(STANDARD.decode(data)?);
            }
            return Ok(percent_decode_str(data).collect());
        }
        let path = percent_decode_str(uri).decode_utf8_lossy();
        let file = self.resolve(&path).context(text().not_found)?;
        Ok(fs::read(file)?)
    }

    fn resolve(&self, path: &str) -> Option<PathBuf> {
        if path.contains("://") || path.is_empty() {
            return None;
        }
        let portable = path.replace('\\', "/");
        let relative = Path::new(&portable);
        let name = portable.rsplit('/').next()?;
        let mut named = self.companions.iter().filter(|file| {
            file.file_name()
                .is_some_and(|file_name| file_name.to_string_lossy().eq_ignore_ascii_case(name))
        });
        if let Some(file) = named.next() {
            if named.next().is_none() {
                return Some(file.clone());
            }
        }
        if !portable.contains(':')
            && relative
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            let exact = self.folder.join(relative);
            if exact.is_file() {
                return Some(exact);
            }
        }
        if name == "." || name == ".." || name.contains(':') {
            return None;
        }
        let nearby = self.folder.join(name);
        nearby.is_file().then_some(nearby)
    }
}

fn decode_texture(data: &[u8], name: &str) -> Result<Texture> {
    if data.starts_with(b"\xABKTX 20\xBB\r\n\x1A\n") {
        let decoder = Transcoder::new(data).map_err(|error| anyhow::anyhow!("KTX2: {error:?}"))?;
        let (width, height) = decoder.base_dimensions();
        ensure!(
            width > 0
                && height > 0
                && width <= 16384
                && height <= 16384
                && decoder.face_count() == 1
                && decoder.layer_count() <= 1,
            text().invalid_texture
        );
        let rgba = decoder
            .transcode(0, TargetFormat::Rgba32, DecodeFlags::NONE)
            .map_err(|error| anyhow::anyhow!("KTX2: {error:?}"))?;
        return Ok(Texture {
            width,
            height,
            rgba,
        });
    }
    let format = image::guess_format(data)
        .ok()
        .or_else(|| image::ImageFormat::from_path(name).ok());
    let source = std::io::Cursor::new(data);
    let mut reader = image::ImageReader::new(source);
    if let Some(format) = format {
        reader.set_format(format);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let rgba = reader.decode()?.into_rgba8();
    Ok(Texture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

fn add_image(
    model: &mut Model,
    name: &str,
    data: Result<Cow<'_, [u8]>>,
    resources: &Resources<'_>,
) -> usize {
    let image = model.textures.len();
    if let Some(pending) = resources.pending
        && let Ok(bytes) = data
    {
        model.textures.push(None);
        pending.borrow_mut().push(PendingImage {
            index: image,
            name: name.to_owned(),
            bytes: bytes.into_owned(),
        });
        return image;
    }
    let texture = match data.and_then(|bytes| resources.cache.load(&bytes, name)) {
        Ok(texture) => Some(texture),
        Err(error) => {
            model.missing_textures.push(MissingTexture {
                image,
                name: if name.is_empty() {
                    text().unknown
                } else {
                    name
                }
                .into(),
                problem: format!("{error:#}"),
            });
            None
        }
    };
    model.textures.push(texture);
    image
}
