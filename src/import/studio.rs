//! Static 3D Studio meshes. Vertex positions are already in world space.
use super::{
    Resources,
    scene::{Geometry, Scene, z_up},
};
use crate::model::{Model, Vertex};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, HashMap};

struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n).context("Truncated 3DS chunk")?;
        self.0 = tail;
        Ok(head)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }

    fn float(&mut self) -> Result<f32> {
        let n = f32::from_le_bytes(self.take(4)?.try_into()?);
        ensure!(n.is_finite(), "Invalid 3DS coordinate");
        Ok(n)
    }

    fn name(&mut self) -> Result<&'a [u8]> {
        let n = self
            .0
            .iter()
            .position(|&v| v == 0)
            .context("Invalid 3DS name")?;
        Ok(&self.take(n + 1)?[..n])
    }

    fn chunk(&mut self) -> Result<Option<(u16, Self)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let id = self.u16()?;
        let len = u32::from_le_bytes(self.take(4)?.try_into()?);
        ensure!(len >= 6, "Invalid 3DS chunk size");
        Ok(Some((id, Self(self.take(len as usize - 6)?))))
    }
}

fn material<'a>(scene: &mut Scene, mut data: Data<'a>) -> Result<(&'a [u8], usize)> {
    let mut name = &[][..];
    let mut diffuse = [1.; 4];
    let mut texture = None;
    while let Some((id, mut part)) = data.chunk()? {
        match id {
            0xa000 => name = part.name()?,
            0xa020 => {
                while let Some((kind, mut rgb)) = part.chunk()? {
                    match kind {
                        0x10 | 0x13 => diffuse = [rgb.float()?, rgb.float()?, rgb.float()?, 1.],
                        0x11 | 0x12 => {
                            for (out, &v) in diffuse.iter_mut().zip(rgb.take(3)?) {
                                *out = v as f32 / 255.;
                            }
                        }
                        _ => {}
                    }
                }
            }
            0xa200 => {
                while let Some((kind, mut map)) = part.chunk()? {
                    if kind == 0xa300 {
                        texture = Some(String::from_utf8_lossy(map.name()?));
                    }
                }
            }
            _ => {}
        }
    }
    Ok((name, scene.material(diffuse, texture.as_deref())))
}

fn mesh(scene: &mut Scene, mut data: Data, materials: &HashMap<&[u8], usize>) -> Result<()> {
    let mut points = Vec::new();
    let mut uvs = Vec::new();
    let mut faces = Vec::new();
    while let Some((id, mut part)) = data.chunk()? {
        match id {
            0x4110 => {
                ensure!(points.is_empty(), "Duplicate 3DS vertices");
                for _ in 0..part.u16()? {
                    points.push([part.float()?, part.float()?, part.float()?]);
                }
            }
            0x4140 => {
                for _ in 0..part.u16()? {
                    uvs.push([part.float()?, 1. - part.float()?]);
                }
            }
            0x4120 => {
                ensure!(faces.is_empty(), "Duplicate 3DS faces");
                for _ in 0..part.u16()? {
                    faces.push(([part.u16()?, part.u16()?, part.u16()?], 0));
                    part.u16()?; // edge flags
                }
                while let Some((kind, mut group)) = part.chunk()? {
                    if kind != 0x4130 {
                        continue;
                    }
                    let mat = materials.get(group.name()?).copied().unwrap_or(0);
                    for _ in 0..group.u16()? {
                        faces
                            .get_mut(group.u16()? as usize)
                            .context("Invalid 3DS face index")?
                            .1 = mat;
                    }
                }
            }
            _ => {}
        }
    }
    let mut groups = BTreeMap::<usize, Geometry>::new();
    let mut lookup = HashMap::new();
    for (face, mat) in faces {
        let g = groups.entry(mat).or_default();
        for i in face {
            let position = *points.get(i as usize).context("Invalid 3DS vertex index")?;
            let index = *lookup.entry((mat, i)).or_insert_with(|| {
                let index = g.vertices.len() as u32;
                g.vertices.push(Vertex {
                    position,
                    uv: uvs.get(i as usize).copied().unwrap_or_default(),
                    color: [1.; 4],
                    ..Default::default()
                });
                index
            });
            g.indices.push(index);
        }
    }
    for (mat, mut g) in groups {
        g.normals();
        scene.add(g, z_up(), mat)?;
    }
    Ok(())
}

pub(super) fn load(bytes: &[u8], resources: Option<&Resources>) -> Result<Model> {
    let (id, mut root) = Data(bytes).chunk()?.context("Missing 3DS header")?;
    ensure!(id == 0x4d4d, "Invalid 3DS header");
    let mut scene = Scene::new(resources);
    let mut materials = HashMap::new();
    let mut meshes = Vec::new();
    while let Some((kind, mut editor)) = root.chunk()? {
        if kind != 0x3d3d {
            continue;
        }
        while let Some((id, mut object)) = editor.chunk()? {
            match id {
                0xafff => {
                    ensure!(
                        scene.model.materials.len() <= scene.budget.meshes,
                        "Too many 3DS materials"
                    );
                    let (name, index) = material(&mut scene, object)?;
                    materials.insert(name, index);
                }
                0x4000 => {
                    object.name()?;
                    while let Some((kind, data)) = object.chunk()? {
                        if kind == 0x4100 {
                            ensure!(meshes.len() < scene.budget.meshes, "Too many 3DS meshes");
                            meshes.push(data);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for data in meshes {
        mesh(&mut scene, data, &materials)?;
    }
    Ok(scene.model)
}
