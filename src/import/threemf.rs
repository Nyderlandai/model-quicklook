//! Read only 3MF model parts in memory. Never extract files or follow external URIs.
use super::{
    UNCOLORED_MESH,
    scene::{Budget, Geometry, Scene, z_up},
};
use crate::model::{Model, Vertex};
use anyhow::{Context, Result, bail, ensure};
use glam::{Mat4, Vec3};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
};
use zip::ZipArchive;

type Package<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn read_part(zip: &mut Package, name: &str, remaining: &mut usize) -> Result<Vec<u8>> {
    let file = zip
        .by_name(name)
        .with_context(|| format!("Missing 3MF part {name}"))?;
    ensure!(
        file.size() <= *remaining as u64,
        "3MF data exceeds preview limit"
    );
    let mut bytes = Vec::new();
    file.take(*remaining as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= *remaining, "3MF data exceeds preview limit");
    *remaining -= bytes.len();
    Ok(bytes)
}

fn path(base: &str, uri: &str) -> Result<String> {
    ensure!(
        uri.len() <= 1024 && !uri.contains([':', '\\']),
        "Invalid 3MF path"
    );
    let mut parts: Vec<_> = base.split('/').collect();
    parts.pop();
    if uri.starts_with('/') {
        parts.clear();
    }
    for name in uri.split('/') {
        match name {
            "" | "." => (),
            ".." => {
                parts.pop().context("Invalid 3MF path")?;
            }
            _ => parts.push(name),
        }
    }
    let name = parts.join("/");
    ensure!(
        name.len() <= 1024 && name.to_ascii_lowercase().ends_with(".model"),
        "Invalid 3MF part"
    );
    Ok(name)
}

fn root(zip: &mut Package) -> Result<String> {
    if zip.index_for_name("_rels/.rels").is_some() {
        let bytes = read_part(zip, "_rels/.rels", &mut 1_048_576)?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes)?)?;
        for rel in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
            if rel
                .attribute("Type")
                .is_some_and(|t| t.ends_with("/3dmodel"))
            {
                ensure!(
                    rel.attribute("TargetMode") != Some("External"),
                    "External 3MF target"
                );
                return path("", rel.attribute("Target").context("Missing 3MF target")?);
            }
        }
    }
    zip.file_names()
        .find(|s| s.eq_ignore_ascii_case("3D/3dmodel.model"))
        .or_else(|| {
            zip.file_names()
                .find(|s| s.to_ascii_lowercase().ends_with(".model"))
        })
        .map(str::to_owned)
        .context("Missing 3MF model")
}

fn number<T: std::str::FromStr>(bytes: &[u8]) -> Result<T> {
    std::str::from_utf8(bytes)?
        .parse()
        .ok()
        .context("Invalid 3MF number")
}

fn transform(value: &[u8]) -> Result<Mat4> {
    let mut numbers = std::str::from_utf8(value)?.split_ascii_whitespace();
    let mut m = Mat4::IDENTITY.to_cols_array();
    for (i, v) in m.iter_mut().enumerate() {
        if i % 4 != 3 {
            *v = numbers.next().context("Invalid 3MF transform")?.parse()?;
        }
    }
    ensure!(numbers.next().is_none(), "Invalid 3MF transform");
    Ok(Mat4::from_cols_array(&m))
}

#[derive(Default)]
struct Object {
    geometry: Geometry,
    children: Vec<Instance>,
    pid: Option<u32>,
    index: u32,
    // Only split vertices on color boundaries when a face overrides the object color.
    colors: HashMap<(u32, u32, u32), u32>,
    original: usize,
}

struct Instance {
    id: u32,
    part: Option<String>,
    matrix: Mat4,
}

impl Instance {
    fn read(tag: &BytesStart, base: &str) -> Result<Self> {
        let mut id = None;
        let mut part = None;
        let mut matrix = Mat4::IDENTITY;
        for attr in tag.attributes() {
            let a = attr?;
            match a.key.local_name().as_ref() {
                b"objectid" => id = Some(number(&a.value)?),
                b"path" => {
                    part = Some(path(
                        base,
                        &a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?,
                    )?)
                }
                b"transform" => matrix = transform(&a.value)?,
                _ => {}
            }
        }
        Ok(Self {
            id: id.context("Missing 3MF object ID")?,
            part,
            matrix,
        })
    }
}

#[derive(Default)]
struct Part {
    objects: HashMap<u32, Object>,
    build: Vec<Instance>,
}

type Colors = HashMap<u32, Vec<[f32; 4]>>;

fn color(value: &[u8]) -> Result<[f32; 4]> {
    ensure!(
        matches!(value.len(), 7 | 9) && value.starts_with(b"#"),
        "Invalid 3MF color"
    );
    let mut rgba = [1.; 4];
    for (c, pair) in rgba.iter_mut().zip(value[1..].chunks_exact(2)) {
        *c = u8::from_str_radix(std::str::from_utf8(pair)?, 16)? as f32 / 255.;
    }
    Ok(rgba)
}

fn vertex(tag: &BytesStart, color: [f32; 4]) -> Result<Vertex> {
    let mut p = [f32::NAN; 3];
    for attr in tag.attributes() {
        let a = attr?;
        match a.key.as_ref() {
            b"x" => p[0] = number(&a.value)?,
            b"y" => p[1] = number(&a.value)?,
            b"z" => p[2] = number(&a.value)?,
            _ => {}
        }
    }
    ensure!(Vec3::from_array(p).is_finite(), "Invalid 3MF position");
    Ok(Vertex {
        position: p,
        color,
        ..Default::default()
    })
}

impl Object {
    fn face(&mut self, tag: &BytesStart, colors: &Colors, limit: &Budget) -> Result<()> {
        let mut ids = [u32::MAX; 3];
        let mut pid = self.pid;
        let mut properties = [None; 3];
        for attr in tag.attributes() {
            let a = attr?;
            match a.key.as_ref() {
                b"v1" => ids[0] = number(&a.value)?,
                b"v2" => ids[1] = number(&a.value)?,
                b"v3" => ids[2] = number(&a.value)?,
                b"pid" => pid = Some(number(&a.value)?),
                b"p1" => properties[0] = Some(number(&a.value)?),
                b"p2" => properties[1] = Some(number(&a.value)?),
                b"p3" => properties[2] = Some(number(&a.value)?),
                _ => {}
            }
        }
        ensure!(
            self.geometry.indices.len() / 3 < limit.triangles,
            "Too many 3MF faces"
        );
        for (id, property) in ids.into_iter().zip(properties) {
            ensure!((id as usize) < self.original, "Invalid 3MF vertex index");
            let p = property.or(properties[0]).unwrap_or(self.index);
            let mut index = id;
            if let Some(group) = pid
                && (pid != self.pid || p != self.index)
                && let Some(&rgba) = colors.get(&group).and_then(|g| g.get(p as usize))
            {
                let vertices = &mut self.geometry.vertices;
                index = *self.colors.entry((id, group, p)).or_insert_with(|| {
                    let mut v = vertices[id as usize];
                    v.color = rgba;
                    vertices.push(v);
                    vertices.len() as u32 - 1
                });
                ensure!(vertices.len() <= limit.vertices, "Too many 3MF vertices");
            }
            self.geometry.indices.push(index);
        }
        Ok(())
    }
}

fn id(tag: &BytesStart) -> Result<u32> {
    number(
        &tag.try_get_attribute("id")?
            .context("Missing 3MF ID")?
            .value,
    )
}

fn parse(bytes: &[u8], name: &str, budget: &mut Budget, refs: &mut usize) -> Result<Part> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut part = Part::default();
    let mut colors = Colors::new();
    let mut group = None;
    let mut current = None;
    let mut object = Object::default();
    let mut tint = UNCOLORED_MESH;
    let mut depth = 0usize;
    loop {
        match reader.read_event()? {
            Event::Start(tag) => {
                depth += 1;
                let local = tag.local_name();
                let kind = local.as_ref();
                ensure!(
                    depth <= 64 && (depth > 1 || kind == b"model"),
                    "Invalid 3MF root"
                );
                match kind {
                    b"basematerials" | b"colorgroup" => group = Some(id(&tag)?),
                    b"base" | b"color" => {
                        if let Some(g) = group {
                            let key = if kind == b"base" {
                                "displaycolor"
                            } else {
                                "color"
                            };
                            if let Some(attr) = tag.try_get_attribute(key)? {
                                colors.entry(g).or_default().push(color(&attr.value)?);
                            }
                        }
                    }
                    b"object" => {
                        ensure!(current.is_none(), "Nested 3MF object");
                        current = Some(id(&tag)?);
                        if let Some(a) = tag.try_get_attribute("pid")? {
                            object.pid = Some(number(&a.value)?);
                        }
                        if let Some(a) = tag.try_get_attribute("pindex")? {
                            object.index = number(&a.value)?;
                        }
                        tint = object
                            .pid
                            .and_then(|g| colors.get(&g))
                            .and_then(|c| c.get(object.index as usize))
                            .copied()
                            .unwrap_or(UNCOLORED_MESH);
                    }
                    b"vertex" => {
                        ensure!(
                            current.is_some()
                                && object.original < budget.vertices
                                && object.geometry.indices.is_empty(),
                            "Invalid 3MF vertex list"
                        );
                        object.geometry.vertices.push(vertex(&tag, tint)?);
                        object.original += 1;
                    }
                    b"triangle" => object.face(&tag, &colors, budget)?,
                    b"component" | b"item" => {
                        ensure!(*refs > 0, "Too many 3MF references");
                        *refs -= 1;
                        let instance = Instance::read(&tag, name)?;
                        if kind == b"component" {
                            ensure!(current.is_some(), "Orphan 3MF component");
                            object.children.push(instance);
                        } else {
                            part.build.push(instance);
                        }
                    }
                    _ => {}
                }
            }
            Event::End(tag) => {
                depth = depth.checked_sub(1).context("Invalid 3MF structure")?;
                match tag.local_name().as_ref() {
                    b"object" => {
                        let key = current.take().context("Invalid 3MF object")?;
                        budget.take(
                            object.geometry.vertices.len(),
                            object.geometry.indices.len() / 3,
                        )?;
                        object.geometry.normals();
                        object.colors = HashMap::new();
                        ensure!(
                            part.objects
                                .insert(key, std::mem::take(&mut object))
                                .is_none(),
                            "Duplicate 3MF ID"
                        );
                    }
                    b"basematerials" | b"colorgroup" => group = None,
                    _ => {}
                }
            }
            Event::DocType(_) => bail!("Unsupported 3MF DTD"),
            Event::Eof => break,
            _ => {}
        }
    }
    ensure!(depth == 0, "Truncated 3MF part");
    Ok(part)
}

pub(super) fn load(bytes: &[u8], thumbnail: bool) -> Result<Model> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= 8192, "Too many 3MF package entries");
    let mut remaining = if thumbnail { 32 << 20 } else { 512 << 20 };
    let root = root(&mut zip)?;
    let mut parts = HashMap::new();
    let mut pending = vec![root.clone()];
    let mut budget = Budget::new(thumbnail);
    let mut refs = budget.meshes * 2;
    while let Some(name) = pending.pop() {
        if parts.contains_key(&name) {
            continue;
        }
        ensure!(parts.len() < 256, "Too many 3MF model parts");
        let data = read_part(&mut zip, &name, &mut remaining)?;
        let part = parse(&data, &name, &mut budget, &mut refs)?;
        for item in part
            .build
            .iter()
            .chain(part.objects.values().flat_map(|o| &o.children))
        {
            if let Some(path) = &item.part {
                pending.push(path.clone());
            }
        }
        parts.insert(name, part);
    }
    let mut scene = Scene::new(None);
    scene.budget = Budget::new(thumbnail);
    let white = scene.material([1.; 4], None);
    // Resolve the build only, with separate limits on definitions and their expanded instances.
    let mut jobs = Vec::new();
    let mut remaining = scene.budget.meshes * 2;
    for item in &parts[&root].build {
        jobs.push((root.as_str(), item, z_up(), 0));
    }
    while let Some((parent, item, transform, depth)) = jobs.pop() {
        ensure!(
            depth < 48 && remaining > 0,
            "Cyclic or excessive 3MF components"
        );
        remaining -= 1;
        let name = item.part.as_deref().unwrap_or(parent);
        let object = parts
            .get(name)
            .and_then(|p| p.objects.get(&item.id))
            .context("Missing 3MF component")?;
        let world = transform * item.matrix;
        let g = &object.geometry;
        if !g.indices.is_empty() {
            ensure!(
                g.vertices.len() <= scene.budget.vertices
                    && g.indices.len() / 3 <= scene.budget.triangles,
                "3MF build exceeds preview limit"
            );
            scene.add(g.clone(), world, white)?;
        }
        ensure!(
            object.children.len() + jobs.len() <= remaining,
            "Excessive 3MF references"
        );
        for child in &object.children {
            jobs.push((name, child, world, depth + 1));
        }
    }
    Ok(scene.model)
}
