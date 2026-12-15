use crate::i18n::text;
use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::Context;
use glam::Vec2;

use crate::{
    import::{Resources, add_image},
    model::{Alpha, Filter, Map, Material, Model, Wrap},
};

pub(super) fn convert(
    source: tobj::Material,
    resources: &Resources<'_>,
    folder: &Path,
    model: &mut Model,
    images: &mut HashMap<PathBuf, usize>,
) -> Material {
    let unknown = &source.unknown_param;
    let scalar = |key| {
        unknown
            .get(key)?
            .split_whitespace()
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
    };
    let mut map = |reference: Option<&str>| {
        let reference = TextureRef::parse(reference?);
        let path = resolve_texture(resources, folder, reference.name);
        let key = path.clone().unwrap_or_else(|| folder.join(reference.name));
        let image = *images.entry(key).or_insert_with(|| {
            let bytes = path
                .context(text().not_found)
                .and_then(|path| fs::read(path).context(text().invalid_texture))
                .map(Cow::Owned);
            add_image(model, reference.name, bytes, resources.cache)
        });
        let mut map = Map::new(image, 0);
        map.scale = reference.scale;
        map.offset = Vec2::new(reference.offset.x, 1.0 - map.scale.y - reference.offset.y);
        if reference.clamp {
            map.sampling.u = Wrap::Clamp;
            map.sampling.v = Wrap::Clamp;
        }
        map.sampling.mip = Some(Filter::Linear);
        Some(map)
    };
    let diffuse = map(source.diffuse_texture.as_deref());
    let normal = map(unknown.get("norm").map(String::as_str));
    let glow = map(unknown.get("map_Ke").map(String::as_str));
    let [r, g, b] = source.diffuse.unwrap_or(if diffuse.is_some() {
        [1.0; 3]
    } else {
        [0.8; 3]
    });
    let opacity = source
        .dissolve
        .filter(|value| value.is_finite())
        .or_else(|| scalar("Tr").map(|transparency| 1.0 - transparency))
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    Material {
        color: [r, g, b, opacity],
        emissive: source
            .emissive
            .unwrap_or(if glow.is_some() { [1.0; 3] } else { [0.0; 3] }),
        metallic: scalar("Pm").unwrap_or(0.0).clamp(0.0, 1.0),
        roughness: scalar("Pr")
            .or_else(|| {
                source
                    .shininess
                    .filter(|value| value.is_finite())
                    .map(|value| (2.0 / (value.max(0.0) + 2.0)).sqrt())
            })
            .unwrap_or(0.65)
            .clamp(0.025, 1.0),
        alpha: if opacity < 0.999 {
            Alpha::Blend
        } else if diffuse.is_some() {
            Alpha::Mask
        } else {
            Alpha::Opaque
        },
        double_sided: true,
        unlit: source.illumination_model == Some(0),
        maps: [diffuse, None, normal, None, glow],
        ..Default::default()
    }
}

fn resolve_texture(resources: &Resources<'_>, folder: &Path, name: &str) -> Option<PathBuf> {
    let local = Resources {
        folder,
        companions: resources.companions,
        cache: resources.cache,
    };
    let portable = name.replace('\\', "/");
    let path = Path::new(&portable);
    if path.components().any(|part| part == Component::ParentDir)
        && let Ok(parent) = folder.strip_prefix(resources.folder)
    {
        let mut relative = PathBuf::new();
        for part in parent.components().chain(path.components()) {
            match part {
                Component::Normal(piece) => relative.push(piece),
                Component::CurDir => {}
                Component::ParentDir if relative.pop() => {}
                _ => return None,
            }
        }
        return resources.resolve(relative.to_str()?);
    }
    local.resolve(name).or_else(|| resources.resolve(name))
}

struct TextureRef<'a> {
    name: &'a str,
    scale: Vec2,
    offset: Vec2,
    clamp: bool,
}

impl<'a> TextureRef<'a> {
    fn parse(value: &'a str) -> Self {
        let mut source = value.trim();
        let mut reference = Self {
            name: source,
            scale: Vec2::ONE,
            offset: Vec2::ZERO,
            clamp: false,
        };
        while source.starts_with('-') {
            let (option, rest) = word(source);
            match option {
                "-o" | "-s" | "-t" => {
                    let default = if option == "-s" { 1.0 } else { 0.0 };
                    let mut values = [default; 3];
                    source = rest;
                    for value in &mut values {
                        let (token, remainder) = word(source);
                        let Ok(number) = token.parse::<f32>() else {
                            break;
                        };
                        if number.is_finite() {
                            *value = number;
                        }
                        source = remainder;
                    }
                    if option == "-o" {
                        reference.offset = Vec2::new(values[0], values[1]);
                    } else if option == "-s" {
                        reference.scale = Vec2::new(values[0], values[1]);
                    }
                }
                "-clamp" => {
                    let (value, rest) = word(rest);
                    reference.clamp = value.eq_ignore_ascii_case("on");
                    source = rest;
                }
                "-mm" => source = word(word(rest).1).1,
                "-blendu" | "-blendv" | "-boost" | "-bm" | "-cc" | "-imfchan" | "-texres"
                | "-type" => {
                    source = word(rest).1;
                }
                _ => break,
            }
        }
        reference.name = source.trim_matches('"');
        reference
    }
}

fn word(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(head, tail)| (head, tail.trim_start()))
}
