use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    pub color: [f32; 4],
}

#[derive(Clone, Copy)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }
}

impl Bounds {
    pub fn include(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    pub fn corners(self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            )
        })
    }

    pub fn valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite() && self.min.cmple(self.max).all()
    }

    pub fn center(self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
    pub fn diameter(self) -> f32 {
        self.min.distance(self.max).max(1e-6)
    }
}

#[derive(Clone, Copy)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    pub fn from_matrix(matrix: Mat4) -> Self {
        let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
        Self {
            translation,
            rotation,
            scale,
        }
    }

    pub fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

pub struct Node {
    pub parent: Option<usize>,
    pub local: Mat4,
    pub transform: Transform,
}

impl Node {
    pub fn new(parent: Option<usize>, local: Mat4) -> Self {
        Self {
            parent,
            local,
            transform: Transform::from_matrix(local),
        }
    }
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub node: usize,
    pub geometry_to_node: Mat4,
    pub joints: Vec<(usize, Mat4)>,
    pub material: usize,
    pub center: Vec3,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Wrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Filter {
    Nearest,
    #[default]
    Linear,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Sampling {
    pub u: Wrap,
    pub v: Wrap,
    pub mag: Filter,
    pub min: Filter,
    pub mip: Option<Filter>,
}

#[derive(Clone, Copy)]
pub struct Map {
    pub image: usize,
    pub uv_set: u32,
    pub scale: Vec2,
    pub offset: Vec2,
    pub rotation: f32,
    pub sampling: Sampling,
}

impl Map {
    pub fn new(image: usize, uv_set: u32) -> Self {
        Self {
            image,
            uv_set,
            scale: Vec2::ONE,
            offset: Vec2::ZERO,
            rotation: 0.0,
            sampling: Sampling::default(),
        }
    }
}

pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct MissingTexture {
    pub image: usize,
    pub name: String,
    pub problem: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Alpha {
    #[default]
    Opaque,
    Mask,
    Blend,
}

pub struct Material {
    pub color: [f32; 4],
    pub emissive: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha: Alpha,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
    pub maps: [Option<Map>; 5],
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: [0.76, 0.79, 0.82, 1.0],
            emissive: [0.0; 3],
            metallic: 0.0,
            roughness: 0.65,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha: Alpha::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            maps: [None; 5],
        }
    }
}

#[derive(Clone, Copy)]
pub enum Channel {
    Translation,
    Rotation,
    Scale,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Interpolation {
    Step,
    Linear,
    Cubic,
}

pub struct Track {
    pub node: usize,
    pub channel: Channel,
    pub interpolation: Interpolation,
    pub times: Vec<f32>,
    pub values: Vec<Vec4>,
}

impl Track {
    fn sample(&self, time: f32) -> Vec4 {
        let span = if self.interpolation == Interpolation::Cubic {
            3
        } else {
            1
        };
        let middle = span / 2;
        let upper = self.times.partition_point(|key| *key <= time);
        if upper == 0 {
            return self.values[middle];
        }
        let low = upper - 1;
        let from = self.values[low * span + middle];
        if upper == self.times.len() || self.interpolation == Interpolation::Step {
            return from;
        }
        let duration = self.times[upper] - self.times[low];
        let t = ((time - self.times[low]) / duration).clamp(0.0, 1.0);
        let to = self.values[upper * span + middle];
        match (self.interpolation, self.channel) {
            (Interpolation::Cubic, _) => {
                let (t2, t3) = (t * t, t * t * t);
                let outgoing = self.values[low * 3 + 2] * duration;
                let incoming = self.values[upper * 3] * duration;
                from * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + outgoing * (t3 - 2.0 * t2 + t)
                    + to * (3.0 * t2 - 2.0 * t3)
                    + incoming * (t3 - t2)
            }
            (_, Channel::Rotation) => Vec4::from_array(
                Quat::from_array(from.to_array())
                    .normalize()
                    .slerp(Quat::from_array(to.to_array()).normalize(), t)
                    .to_array(),
            ),
            _ => from.lerp(to, t),
        }
    }
}

pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

#[derive(Default)]
pub struct Pose {
    transforms: Vec<Option<Transform>>,
    pub world: Vec<Mat4>,
}

pub struct Model {
    pub meshes: Vec<Mesh>,
    pub nodes: Vec<Node>,
    pub order: Vec<usize>,
    pub materials: Vec<Material>,
    pub textures: Vec<Option<std::sync::Arc<Texture>>>,
    pub missing_textures: Vec<MissingTexture>,
    pub clips: Vec<Clip>,
    pub bounds: Bounds,
    pub warnings: Vec<String>,
}

impl Model {
    pub fn new() -> Self {
        Self {
            meshes: Vec::new(),
            nodes: Vec::new(),
            order: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            missing_textures: Vec::new(),
            clips: Vec::new(),
            bounds: Bounds::default(),
            warnings: Vec::new(),
        }
    }

    pub fn finish(&mut self) -> Result<()> {
        ensure!(!self.meshes.is_empty(), "模型中没有可预览的三角网格");
        let mut children = vec![Vec::new(); self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                children[parent].push(i);
            } else {
                self.order.push(i);
            }
        }
        let mut next = 0;
        while next < self.order.len() {
            self.order.extend_from_slice(&children[self.order[next]]);
            next += 1;
        }
        ensure!(self.order.len() == self.nodes.len(), "模型节点存在循环引用");
        let mut pose = Pose::default();
        self.sample(None, 0.0, &mut pose);
        for mesh in &mut self.meshes {
            let mut local = Bounds::default();
            for v in &mesh.vertices {
                local.include(Vec3::from_array(v.position));
            }
            mesh.center = local.center();
            let transform = pose.world[mesh.node] * mesh.geometry_to_node;
            for corner in local.corners() {
                self.bounds.include(transform.transform_point3(corner));
            }
        }
        ensure!(self.bounds.valid(), "模型顶点坐标无效");
        Ok(())
    }

    pub fn sample(&self, clip: Option<usize>, time: f32, pose: &mut Pose) {
        pose.transforms.resize(self.nodes.len(), None);
        pose.transforms.fill(None);
        pose.world.resize(self.nodes.len(), Mat4::IDENTITY);
        if let Some(clip) = clip.and_then(|i| self.clips.get(i)) {
            for track in &clip.tracks {
                let transform =
                    pose.transforms[track.node].get_or_insert(self.nodes[track.node].transform);
                let value = track.sample(time);
                match track.channel {
                    Channel::Translation => transform.translation = value.truncate(),
                    Channel::Rotation => {
                        transform.rotation = Quat::from_array(value.to_array()).normalize()
                    }
                    Channel::Scale => transform.scale = value.truncate(),
                }
            }
        }
        for &i in &self.order {
            let node = &self.nodes[i];
            let local = pose.transforms[i]
                .map(Transform::matrix)
                .unwrap_or(node.local);
            pose.world[i] = node
                .parent
                .map(|parent| pose.world[parent] * local)
                .unwrap_or(local);
        }
    }

    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(|mesh| mesh.indices.len() / 3).sum()
    }
}

pub fn smooth_normals(vertices: &mut [Vertex], indices: &[u32]) {
    for tri in indices.chunks_exact(3) {
        let p = [tri[0], tri[1], tri[2]].map(|i| Vec3::from_array(vertices[i as usize].position));
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        for &i in tri {
            let v = &mut vertices[i as usize];
            v.normal = (Vec3::from_array(v.normal) + n).to_array();
        }
    }
    for v in vertices {
        v.normal = Vec3::from_array(v.normal)
            .try_normalize()
            .unwrap_or(Vec3::Y)
            .to_array();
    }
}
