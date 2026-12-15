//! Shared limits and material handling for static scene formats.
use super::{Resources, UNCOLORED_MESH};
use crate::model::{Map, Material, Mesh, Model, Node, Vertex, smooth_normals};
use anyhow::{Result, ensure};
use glam::{Mat4, Vec3};
use std::{borrow::Cow, collections::HashMap};

pub(super) fn z_up() -> Mat4 {
    Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

#[derive(Clone, Copy)]
pub(super) struct Budget {
    pub vertices: usize,
    pub triangles: usize,
    pub meshes: usize,
}

impl Budget {
    pub fn new(thumbnail: bool) -> Self {
        if thumbnail {
            Self {
                vertices: 750_000,
                triangles: 450_000,
                meshes: 4096,
            }
        } else {
            Self {
                vertices: 8_000_000,
                triangles: 16_000_000,
                meshes: 65_536,
            }
        }
    }

    pub fn take(&mut self, vertices: usize, triangles: usize) -> Result<()> {
        ensure!(
            self.vertices >= vertices && self.triangles >= triangles && self.meshes > 0,
            "Mesh exceeds the preview limit"
        );
        self.vertices -= vertices;
        self.triangles -= triangles;
        self.meshes -= 1;
        Ok(())
    }
}

#[derive(Default, Clone)]
pub(super) struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Geometry {
    pub fn normals(&mut self) {
        smooth_normals(&mut self.vertices, &self.indices);
    }
}

pub(super) struct Scene<'a> {
    pub model: Model,
    pub budget: Budget,
    resources: Option<&'a Resources<'a>>,
    images: HashMap<String, usize>,
}

impl<'a> Scene<'a> {
    pub fn new(resources: Option<&'a Resources<'a>>) -> Self {
        let mut model = Model::new();
        model.nodes.push(Node::new(None, Mat4::IDENTITY));
        model.materials.push(Material {
            color: UNCOLORED_MESH,
            double_sided: true,
            ..Default::default()
        });
        Self {
            model,
            budget: Budget::new(resources.is_none()),
            resources,
            images: HashMap::new(),
        }
    }

    pub fn material(&mut self, color: [f32; 4], texture: Option<&str>) -> usize {
        let mut material = Material {
            color,
            double_sided: true,
            ..Default::default()
        };
        if let (Some(resources), Some(name)) = (self.resources, texture.filter(|s| !s.is_empty())) {
            let image = *self.images.entry(name.to_owned()).or_insert_with(|| {
                super::add_image(
                    &mut self.model,
                    name,
                    resources.read_uri(name).map(Cow::Owned),
                    resources.cache,
                )
            });
            material.maps[0] = Some(Map::new(image, 0));
        }
        self.model.materials.push(material);
        self.model.materials.len() - 1
    }

    pub fn add(&mut self, geometry: Geometry, transform: Mat4, material: usize) -> Result<()> {
        ensure!(transform.is_finite(), "Invalid mesh transform");
        if geometry.indices.is_empty() {
            return Ok(());
        }
        self.budget
            .take(geometry.vertices.len(), geometry.indices.len() / 3)?;
        self.model.meshes.push(Mesh {
            vertices: geometry.vertices,
            indices: geometry.indices,
            material,
            node: 0,
            geometry_to_node: transform,
            joints: Vec::new(),
            center: Vec3::ZERO,
        });
        Ok(())
    }
}
