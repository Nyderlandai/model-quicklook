//! Static COLLADA geometry, scene instances and common-profile diffuse materials.
use super::{
    Resources, obj,
    scene::{Geometry, Scene, z_up},
};
use crate::model::{Model, Vertex};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use roxmltree::{Document, ParsingOptions};
use std::collections::HashMap;

type Xml<'a> = roxmltree::Node<'a, 'a>;
type Ids<'a> = HashMap<&'a str, Xml<'a>>;

fn child<'a>(n: Xml<'a>, name: &str) -> Option<Xml<'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn link<'a>(node: Xml<'a>, key: &str) -> Option<&'a str> {
    node.attribute(key)?.strip_prefix('#')
}

fn attr(node: Xml, name: &str, default: usize) -> Result<usize> {
    Ok(node
        .attribute(name)
        .map(str::parse)
        .transpose()?
        .unwrap_or(default))
}

fn numbers<const N: usize>(node: Xml) -> Result<[f32; N]> {
    let mut data = node.text().unwrap_or_default().split_ascii_whitespace();
    let mut values = [0.; N];
    for v in &mut values {
        *v = data
            .next()
            .context("Missing COLLADA value")?
            .parse::<f32>()?;
        ensure!(v.is_finite(), "Invalid COLLADA number");
    }
    Ok(values)
}

fn local(node: Xml) -> Result<Mat4> {
    let mut mat = Mat4::IDENTITY;
    for c in node.children().filter(Xml::is_element) {
        mat *= match c.tag_name().name() {
            "matrix" => Mat4::from_cols_array(&numbers(c)?).transpose(),
            "translate" => Mat4::from_translation(Vec3::from_array(numbers(c)?)),
            "scale" => Mat4::from_scale(Vec3::from_array(numbers(c)?)),
            "rotate" => {
                let [x, y, z, degrees] = numbers(c)?;
                let axis = Vec3::new(x, y, z)
                    .try_normalize()
                    .context("Invalid rotation axis")?;
                Mat4::from_axis_angle(axis, degrees.to_radians())
            }
            _ => continue,
        };
    }
    Ok(mat)
}

struct Source {
    values: Vec<f32>,
    stride: usize,
    start: usize,
    count: usize,
}

impl Source {
    fn read(node: Xml) -> Result<Self> {
        let raw = child(node, "float_array").context("Missing COLLADA array")?;
        let values = raw
            .text()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            values.iter().all(|v| v.is_finite())
                && attr(raw, "count", values.len())? == values.len(),
            "Invalid COLLADA array"
        );
        let access = node
            .descendants()
            .find(|c| c.has_tag_name("accessor"))
            .context("Missing COLLADA accessor")?;
        let start = attr(access, "offset", 0)?;
        let stride = attr(access, "stride", 1)?;
        ensure!(
            stride > 0 && start <= values.len(),
            "Invalid COLLADA accessor"
        );
        let count = attr(access, "count", (values.len() - start) / stride)?;
        Ok(Self {
            values,
            start,
            stride,
            count,
        })
    }
    fn get<const N: usize>(&self, index: usize) -> Result<[f32; N]> {
        ensure!(
            self.stride >= N && index < self.count && index < self.values.len() / self.stride,
            "Invalid COLLADA index"
        );
        let start = self.start + self.stride * index;
        Ok(self
            .values
            .get(start..start + N)
            .context("Invalid COLLADA offset")?
            .try_into()?)
    }
}

fn primitive<'a>(
    node: Xml<'a>,
    ids: &Ids<'a>,
    sources: &HashMap<&str, Source>,
    scene: &Scene,
    thumbnail: bool,
) -> Result<Geometry> {
    let mut inputs = [None; 3];
    let mut width = 0;
    for input in node.children().filter(|n| n.has_tag_name("input")) {
        let offset = attr(input, "offset", 0)?;
        ensure!(offset < 64, "Invalid COLLADA index stride");
        width = width.max(offset + 1);
        let mut bind = |binding: Xml| -> Result<()> {
            let slot = match binding.attribute("semantic") {
                Some("POSITION") => 0,
                Some("NORMAL") => 1,
                Some("TEXCOORD")
                    if inputs[2].is_none() || binding.attribute("set") == Some("0") =>
                {
                    2
                }
                _ => return Ok(()),
            };
            let source = link(binding, "source")
                .and_then(|id| sources.get(id))
                .context("Missing COLLADA vertex data")?;
            inputs[slot] = Some((offset, source));
            Ok(())
        };
        if input.attribute("semantic") == Some("VERTEX") {
            let vertices = link(input, "source")
                .and_then(|id| ids.get(id))
                .context("Missing COLLADA vertices")?;
            for v in vertices.children().filter(|n| n.has_tag_name("input")) {
                bind(v)?;
            }
        } else {
            bind(input)?;
        }
    }
    let (_, pos) = inputs[0].context("Missing COLLADA positions")?;
    let mut counts = child(node, "vcount")
        .and_then(|c| c.text())
        .unwrap_or_default()
        .split_ascii_whitespace();
    let mut g = Geometry::default();
    let mut lookup = HashMap::new();
    let mut positions = Vec::new();
    let mut face = Vec::new();
    let mut faces = 0;
    for p in node.children().filter(|n| n.has_tag_name("p")) {
        let mut data = p
            .text()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .peekable();
        while data.peek().is_some() {
            let n = match node.tag_name().name() {
                "triangles" => 3,
                "polylist" => counts
                    .next()
                    .context("Missing COLLADA face size")?
                    .parse::<usize>()?,
                _ => data.clone().count() / width,
            };
            ensure!(
                (3..=if thumbnail { 256 } else { 65536 }).contains(&n)
                    && g.indices.len() / 3 + n - 2 <= scene.budget.triangles,
                "Invalid COLLADA polygon"
            );
            face.clear();
            for _ in 0..n {
                let mut row = [0usize; 64];
                for v in &mut row[..width] {
                    *v = data.next().context("Truncated COLLADA face")?.parse()?;
                }
                let key = inputs.map(|b| b.map_or(0, |(i, _)| row[i]));
                let index = if let Some(i) = lookup.get(&key) {
                    *i
                } else {
                    ensure!(
                        g.vertices.len() < scene.budget.vertices,
                        "Too many COLLADA vertices"
                    );
                    let position = pos.get(key[0])?;
                    let mut v = Vertex {
                        position,
                        color: [1.; 4],
                        ..Default::default()
                    };
                    if let Some((_, src)) = inputs[1] {
                        v.normal = Vec3::from_array(src.get(key[1])?)
                            .normalize_or_zero()
                            .to_array();
                    }
                    if let Some((_, src)) = inputs[2] {
                        let [u, t] = src.get(key[2])?;
                        v.uv = [u, 1. - t];
                    }
                    let i = g.vertices.len() as u32;
                    positions.push(Vec3::from_array(position));
                    g.vertices.push(v);
                    lookup.insert(key, i);
                    i
                };
                face.push(index);
            }
            if n == 3 {
                g.indices.extend_from_slice(&face);
            } else {
                obj::triangulate(&face, &positions, |i| g.indices.push(face[i]))?;
            }
            faces += 1;
        }
    }
    ensure!(
        attr(node, "count", faces)? == faces && counts.next().is_none(),
        "Incomplete COLLADA primitives"
    );
    if inputs[1].is_none() && !thumbnail {
        g.normals();
    }
    Ok(g)
}

fn diffuse<'a>(effect: Xml<'a>, ids: &Ids<'a>, scene: &mut Scene) -> Result<usize> {
    let Some(diffuse) = effect.descendants().find(|n| n.has_tag_name("diffuse")) else {
        return Ok(0);
    };
    if let Some(value) = child(diffuse, "color") {
        let [r, g, b] = numbers(value)?;
        return Ok(scene.material([r, g, b, 1.], None));
    }
    let Some(sampler) = child(diffuse, "texture").and_then(|t| t.attribute("texture")) else {
        return Ok(0);
    };
    let parameter = |sid: &str, tag: &str| {
        effect
            .descendants()
            .find(|p| p.has_tag_name("newparam") && p.attribute("sid") == Some(sid))?
            .descendants()
            .find(|n| n.has_tag_name(tag))?
            .text()
            .map(str::trim)
    };
    let image = parameter(sampler, "source")
        .and_then(|id| parameter(id, "init_from"))
        .unwrap_or(sampler);
    let uri = ids
        .get(image)
        .and_then(|n| child(*n, "init_from"))
        .and_then(|n| child(n, "ref").unwrap_or(n).text())
        .unwrap_or(image)
        .trim();
    Ok(scene.material([1.; 4], Some(uri)))
}

type Instances<'a> = HashMap<&'a str, Vec<(Mat4, Xml<'a>)>>;

fn visit<'a>(
    root: Xml<'a>,
    matrix: Mat4,
    ids: &Ids<'a>,
    list: &mut Instances<'a>,
    depth: usize,
    left: &mut usize,
) -> Result<()> {
    ensure!(depth < 64, "Cyclic or excessive COLLADA scene depth");
    for c in root.children().filter(Xml::is_element) {
        ensure!(*left > 0, "Too many COLLADA nodes");
        *left -= 1;
        match c.tag_name().name() {
            "node" | "instance_node" => {
                let node = if c.has_tag_name("node") {
                    c
                } else {
                    *link(c, "url")
                        .and_then(|id| ids.get(id))
                        .context("Missing local COLLADA node")?
                };
                visit(node, matrix * local(node)?, ids, list, depth + 1, left)?;
            }
            "instance_geometry" | "instance_controller" => {
                let mut id = link(c, "url").context("External COLLADA scenes are unsupported")?;
                if c.has_tag_name("instance_controller") {
                    id = ids
                        .get(id)
                        .and_then(|node| child(*node, "skin").or_else(|| child(*node, "morph")))
                        .and_then(|node| link(node, "source"))
                        .context("Invalid COLLADA controller")?;
                }
                list.entry(id).or_default().push((matrix, c));
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn load(bytes: &[u8], resources: Option<&Resources>) -> Result<Model> {
    let thumbnail = resources.is_none();
    let doc = Document::parse_with_options(
        std::str::from_utf8(bytes)?,
        ParsingOptions {
            nodes_limit: if thumbnail { 350_000 } else { 2_000_000 },
            allow_dtd: false,
            ..Default::default()
        },
    )?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("COLLADA"), "Invalid COLLADA document");
    let ids: Ids = root
        .descendants()
        .filter_map(|n| Some((n.attribute("id")?, n)))
        .collect();
    let base = match child(root, "asset")
        .and_then(|a| child(a, "up_axis"))
        .and_then(|n| n.text())
        .map(str::trim)
    {
        Some("Z_UP") => z_up(),
        Some("X_UP") => Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
        _ => Mat4::IDENTITY,
    };
    let mut scene = Scene::new(resources);
    let mut instances = Instances::new();
    let visual =
        if let Some(c) = child(root, "scene").and_then(|s| child(s, "instance_visual_scene")) {
            Some(
                *link(c, "url")
                    .and_then(|id| ids.get(id))
                    .context("Missing COLLADA visual scene")?,
            )
        } else {
            root.descendants().find(|n| n.has_tag_name("visual_scene"))
        };
    if let Some(visual) = visual {
        visit(
            visual,
            base,
            &ids,
            &mut instances,
            0,
            &mut (scene.budget.meshes * 16),
        )?;
    }
    let mut materials = HashMap::new();
    for geo in root.descendants().filter(|n| n.has_tag_name("geometry")) {
        let Some(mesh) = child(geo, "mesh") else {
            continue;
        };
        let fallback = [(base, geo)];
        let uses = match instances.get(geo.attribute("id").unwrap_or_default()) {
            Some(nodes) => nodes.as_slice(),
            None if visual.is_none() => &fallback,
            None => continue,
        };
        let mut sources = HashMap::new();
        for s in mesh.children().filter(|n| n.has_tag_name("source")) {
            if let Some(id) = s.attribute("id")
                && child(s, "float_array").is_some()
            {
                sources.insert(id, Source::read(s)?);
            }
        }
        for prim in mesh
            .children()
            .filter(|n| matches!(n.tag_name().name(), "triangles" | "polylist" | "polygons"))
        {
            let mut g = primitive(prim, &ids, &sources, &scene, thumbnail)?;
            if g.indices.is_empty() {
                continue;
            }
            ensure!(
                uses.len() <= scene.budget.meshes
                    && uses.len() * g.vertices.len() <= scene.budget.vertices
                    && uses.len() * (g.indices.len() / 3) <= scene.budget.triangles,
                "Too many COLLADA instances"
            );
            for (i, &(matrix, instance)) in uses.iter().enumerate() {
                let mut mat = 0;
                if let Some(symbol) = prim.attribute("material") {
                    let key = instance
                        .descendants()
                        .find(|n| {
                            n.has_tag_name("instance_material")
                                && n.attribute("symbol") == Some(symbol)
                        })
                        .and_then(|m| link(m, "target"))
                        .unwrap_or(symbol);
                    if let Some(effect) = ids
                        .get(key)
                        .and_then(|m| child(*m, "instance_effect"))
                        .and_then(|n| link(n, "url"))
                        .and_then(|id| ids.get(id))
                    {
                        mat = if let Some(&m) = materials.get(&effect.id()) {
                            m
                        } else {
                            let m = diffuse(*effect, &ids, &mut scene)?;
                            materials.insert(effect.id(), m);
                            m
                        };
                    }
                }
                let geometry = if i + 1 == uses.len() {
                    std::mem::take(&mut g)
                } else {
                    g.clone()
                };
                scene.add(geometry, matrix, mat)?;
            }
        }
    }
    Ok(scene.model)
}
