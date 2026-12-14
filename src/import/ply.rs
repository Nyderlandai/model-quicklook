use anyhow::{Context, Result, bail, ensure};
use glam::Vec3;

use crate::model::{Model, Vertex, smooth_normals};

#[derive(Clone, Copy)]
enum Scalar {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Scalar {
    fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => bail!("不支持的 PLY 属性类型 {name}"),
        })
    }

    fn color(self, value: f32) -> f32 {
        let max = match self {
            Self::U16 => 65535.0,
            Self::F32 | Self::F64 if value <= 1.0 => 1.0,
            _ => 255.0,
        };
        (value / max).clamp(0.0, 1.0)
    }
}

struct Property<'a> {
    name: &'a str,
    kind: Scalar,
    list: Option<Scalar>,
}

struct Element<'a> {
    name: &'a str,
    count: usize,
    properties: Vec<Property<'a>>,
}

enum Data<'a> {
    Text(std::str::SplitAsciiWhitespace<'a>),
    Binary {
        remaining: &'a [u8],
        little_endian: bool,
    },
}

impl Data<'_> {
    fn number(&mut self, kind: Scalar) -> Result<f64> {
        match self {
            Self::Text(values) => Ok(values.next().context("PLY 文本数据不完整")?.parse()?),
            Self::Binary {
                remaining,
                little_endian,
            } => {
                macro_rules! read {
                    ($ty:ty) => {{
                        let (bytes, rest) = remaining
                            .split_first_chunk::<{ size_of::<$ty>() }>()
                            .context("PLY 二进制数据不完整")?;
                        *remaining = rest;
                        if *little_endian {
                            <$ty>::from_le_bytes(*bytes) as f64
                        } else {
                            <$ty>::from_be_bytes(*bytes) as f64
                        }
                    }};
                }
                Ok(match kind {
                    Scalar::I8 => read!(i8),
                    Scalar::U8 => read!(u8),
                    Scalar::I16 => read!(i16),
                    Scalar::U16 => read!(u16),
                    Scalar::I32 => read!(i32),
                    Scalar::U32 => read!(u32),
                    Scalar::F32 => read!(f32),
                    Scalar::F64 => read!(f64),
                })
            }
        }
    }

    fn integer(&mut self, kind: Scalar) -> Result<usize> {
        let number = self.number(kind)?;
        ensure!(
            (0.0..=u32::MAX as f64).contains(&number) && number.fract() == 0.0,
            "PLY 列表索引或长度无效"
        );
        Ok(number as usize)
    }
}

fn header(bytes: &[u8]) -> Result<(Vec<Element<'_>>, Data<'_>)> {
    let mut tail = bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(bytes)
        .trim_ascii_start();
    let mut elements: Vec<Element<'_>> = Vec::new();
    let mut encoding = None;
    for line_number in 0..4096 {
        let end = tail
            .iter()
            .take(65536)
            .position(|&b| b == b'\n')
            .context("PLY 头部不完整")?;
        let line = std::str::from_utf8(&tail[..end])?.trim();
        tail = &tail[end + 1..];
        if line_number == 0 {
            ensure!(line == "ply", "PLY 文件头无效");
            continue;
        }
        let tokens: Vec<_> = line.split_ascii_whitespace().collect();
        match tokens.as_slice() {
            ["format", format, "1.0"] => encoding = Some(*format),
            ["element", name, count] => {
                let count = count.parse::<usize>()?;
                ensure!(count <= bytes.len(), "PLY 元素数量超过文件大小");
                elements.push(Element {
                    name,
                    count,
                    properties: Vec::new(),
                });
            }
            ["property", props @ ..] => {
                let element = elements.last_mut().context("PLY 属性缺少所属元素")?;
                let (list, ty, name) = match props {
                    [ty, name] => (None, ty, name),
                    ["list", len, ty, name] => (Some(Scalar::parse(len)?), ty, name),
                    _ => bail!("PLY 属性声明无效"),
                };
                element.properties.push(Property {
                    name,
                    kind: Scalar::parse(ty)?,
                    list,
                });
            }
            ["end_header"] => {
                let data = match encoding {
                    Some("ascii") => {
                        Data::Text(std::str::from_utf8(tail)?.split_ascii_whitespace())
                    }
                    Some(format @ ("binary_little_endian" | "binary_big_endian")) => Data::Binary {
                        remaining: tail,
                        little_endian: format == "binary_little_endian",
                    },
                    _ => bail!("不支持的 PLY 编码"),
                };
                return Ok((elements, data));
            }
            ["comment" | "obj_info", ..] | [] => {}
            _ => bail!("PLY 文件头无效"),
        }
    }
    bail!("PLY 头部过长")
}

pub(super) fn load(bytes: &[u8], thumbnail: bool) -> Result<Model> {
    let (elements, mut data) = header(bytes)?;
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut face_ends = Vec::new();
    let mut has_normals = false;
    let mut vertex_color = super::UNCOLORED_MESH;
    let max_vertices = if thumbnail { 550_000 } else { 8_000_000 };
    let max_triangles = if thumbnail { 450_000 } else { 16_000_000 };
    let mut triangle_count = 0;
    for element in elements {
        ensure!(
            !element.properties.is_empty() || element.count == 0,
            "PLY 元素缺少属性"
        );
        if element.name == "vertex" {
            ensure!(
                vertices.is_empty() && element.count <= max_vertices,
                "PLY 顶点声明无效或数量超限"
            );
            let has_all = |names: [&str; 3]| {
                names.iter().all(|name| {
                    element
                        .properties
                        .iter()
                        .any(|p| p.list.is_none() && p.name == *name)
                })
            };
            ensure!(has_all(["x", "y", "z"]), "PLY 缺少三维顶点坐标");
            has_normals = has_all(["nx", "ny", "nz"]);
            if has_all(["red", "green", "blue"]) || has_all(["r", "g", "b"]) {
                vertex_color = [1.0; 4];
            }
            vertices.try_reserve(element.count.min(bytes.len() / 6))?;
        }
        for _ in 0..element.count {
            let mut vertex = Vertex {
                color: vertex_color,
                ..Default::default()
            };
            for property in &element.properties {
                if let Some(length_type) = property.list {
                    let length = data.integer(length_type)?;
                    ensure!(length <= bytes.len(), "PLY 列表过长");
                    if element.name == "face"
                        && matches!(property.name, "vertex_indices" | "vertex_index")
                    {
                        ensure!(
                            (3..=if thumbnail { 256 } else { 65536 }).contains(&length),
                            "PLY 面的顶点数量无效"
                        );
                        triangle_count += length - 2;
                        ensure!(triangle_count <= max_triangles, "PLY 三角面过多");
                        for _ in 0..length {
                            faces.push(data.integer(property.kind)? as u32);
                        }
                        face_ends.push(faces.len());
                    } else {
                        for _ in 0..length {
                            data.number(property.kind)?;
                        }
                    }
                    continue;
                }
                let value = data.number(property.kind)? as f32;
                if element.name == "vertex" {
                    match property.name {
                        "x" => vertex.position[0] = value,
                        "y" => vertex.position[1] = value,
                        "z" => vertex.position[2] = value,
                        "nx" => vertex.normal[0] = value,
                        "ny" => vertex.normal[1] = value,
                        "nz" => vertex.normal[2] = value,
                        "red" | "r" => vertex.color[0] = property.kind.color(value),
                        "green" | "g" => vertex.color[1] = property.kind.color(value),
                        "blue" | "b" => vertex.color[2] = property.kind.color(value),
                        _ => {}
                    }
                }
            }
            if element.name == "vertex" {
                ensure!(
                    vertex
                        .position
                        .iter()
                        .chain(vertex.color.iter())
                        .all(|v| v.is_finite()),
                    "PLY 顶点坐标或颜色无效"
                );
                if let Some(n) = Vec3::from_array(vertex.normal).try_normalize() {
                    vertex.normal = n.to_array();
                } else {
                    has_normals = false;
                }
                vertices.push(vertex);
            }
        }
    }
    ensure!(!faces.is_empty(), "此 PLY 没有多边形面，当前支持网格模型");
    ensure!(
        faces.iter().all(|&i| (i as usize) < vertices.len()),
        "PLY 面索引超出顶点范围"
    );
    let mut indices = Vec::with_capacity(triangle_count * 3);
    let mut positions = None;
    let mut start = 0;
    for end in face_ends {
        let face = &faces[start..end];
        if face.len() == 3 {
            indices.extend_from_slice(face);
        } else {
            let positions = positions.get_or_insert_with(|| {
                vertices
                    .iter()
                    .map(|v| Vec3::from_array(v.position))
                    .collect::<Vec<_>>()
            });
            super::obj::triangulate(face, positions, |i| indices.push(face[i]))?;
        }
        start = end;
    }
    if !has_normals && !thumbnail {
        for vertex in &mut vertices {
            vertex.normal = [0.0; 3];
        }
        smooth_normals(&mut vertices, &indices);
    }
    super::static_mesh(vertices, indices)
}
