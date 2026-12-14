mod fbx;
mod glb;
mod obj;

use std::{
    borrow::Cow,
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use basisu::{DecodeFlags, TargetFormat, Transcoder};
use percent_encoding::percent_decode_str;

use crate::model::{MissingTexture, Model, Texture};

pub const MODEL_EXTENSIONS: &[&str] = &["glb", "fbx", "obj"];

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
    let file = fs::read(path).context("无法读取模型文件")?;
    let resources = Resources {
        folder: path.parent().unwrap_or(Path::new(".")),
        companions,
    };
    let mut result = match extension(path)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "glb" => glb::load(&file, Some(&resources))?,
        "fbx" => fbx::load(&file, &resources)?,
        "obj" => obj::load(&file, &resources)?,
        _ => bail!("请选择 GLB、FBX 或 OBJ 文件"),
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

pub fn load_texture(path: &Path) -> Result<Texture> {
    let data = fs::read(path).context("无法读取所选贴图")?;
    decode_texture(&data, &path.to_string_lossy()).context("无法解码所选贴图")
}

pub(super) struct Resources<'a> {
    folder: &'a Path,
    companions: &'a [PathBuf],
}

impl Resources<'_> {
    fn read_uri(&self, uri: &str) -> Result<Vec<u8>> {
        if let Some(data) = uri.strip_prefix("data:") {
            let (mime, data) = data.split_once(',').context("无效的内嵌数据")?;
            if mime.ends_with(";base64") {
                return Ok(STANDARD.decode(data)?);
            }
            return Ok(percent_decode_str(data).collect());
        }
        let path = percent_decode_str(uri).decode_utf8_lossy();
        let file = self.resolve(&path).context("找不到引用文件")?;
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
            "无效的二维 KTX2 贴图"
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

fn add_image(model: &mut Model, name: &str, data: Result<Cow<'_, [u8]>>) -> usize {
    let image = model.textures.len();
    let texture = match data.and_then(|bytes| decode_texture(&bytes, name)) {
        Ok(texture) => Some(texture),
        Err(error) => {
            model.missing_textures.push(MissingTexture {
                image,
                name: if name.is_empty() {
                    "未命名贴图"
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
