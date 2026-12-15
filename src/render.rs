mod mipmaps;

use std::{
    borrow::Cow,
    collections::HashMap,
    num::NonZeroU64,
    sync::{
        Arc, LazyLock, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use eframe::{egui, egui_wgpu};
use glam::Mat4;
use wgpu::{self as gpu, util::DeviceExt};

use crate::appearance::ViewportColors;
use model_preview::{
    camera::{Camera, View},
    model::{Alpha, Bounds, Filter, Material, Model, Pose, Sampling, Texture, Vertex, Wrap},
};

use mipmaps::{IMAGE_FORMATS, Mipmaps};

// Keep the egui swapchain and the viewport pipelines at the same sample count.
pub fn samples(software: bool) -> u16 {
    if software { 1 } else { 4 }
}
const DEPTH: gpu::TextureFormat = gpu::TextureFormat::Depth24Plus;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DisplayMode {
    #[default]
    Material,
    Solid,
    Wire,
    Overlay,
}

impl DisplayMode {
    fn material(self) -> bool {
        matches!(self, Self::Material | Self::Overlay)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Frame {
    view_projection: Mat4,
    inverse_projection: Mat4,
    eye: [f32; 4],
    grid: [f32; 4],
    flags: [f32; 4],
    backdrop_center: [f32; 4],
    backdrop_edge: [f32; 4],
    grid_color: [f32; 4],
    wire_color: [f32; 4],
}

impl Frame {
    /// Move the projected scene into the free space without changing the saved camera.
    pub fn reserve_bottom(mut self, fraction: f32) -> Self {
        if fraction > 0. {
            let offset = fraction.min(0.45);
            let s = 1. - offset;
            let adjust = Mat4::from_translation(glam::vec3(0., offset, 0.))
                * Mat4::from_scale(glam::vec3(s, s, 1.));
            self.view_projection = adjust * self.view_projection;
            self.inverse_projection = self.view_projection.inverse();
        }
        self
    }

    pub fn new(
        camera: &Camera,
        aspect: f32,
        bounds: Option<Bounds>,
        grid: bool,
        srgb: bool,
        colors: &ViewportColors,
    ) -> Self {
        let matrix = camera.matrix(aspect);
        let rgb = |color: egui::Color32| color.to_array().map(|c| f32::from(c) / 255.0);
        let grid_plane = bounds.map_or([0.0, 1.0, 0.0, 0.0], |bounds| {
            let center = bounds.center();
            let step = 10.0_f32.powf((bounds.diameter() / 2.0).log10().floor());
            [
                bounds.min.y - bounds.diameter() * 0.001,
                step,
                center.x,
                center.z,
            ]
        });
        Self {
            view_projection: matrix,
            inverse_projection: matrix.inverse(),
            eye: camera.position().extend(1.0).to_array(),
            grid: grid_plane,
            flags: [
                flag(grid && camera.view != View::Bottom),
                flag(srgb),
                camera.target.distance(camera.position()).max(1e-6),
                0.0,
            ],
            backdrop_center: rgb(colors.center),
            backdrop_edge: rgb(colors.edge),
            grid_color: rgb(colors.grid),
            wire_color: rgb(colors.wire),
        }
    }
}

fn flag(value: bool) -> f32 {
    u8::from(value) as f32
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Surface {
    color: [f32; 4],
    emissive: [f32; 4],
    surface: [f32; 4],
    flags: [f32; 4],
    sidedness: [f32; 4],
    uv_scale_offset: [[f32; 4]; 5],
    uv_rotation_set: [[f32; 4]; 5],
}

impl Surface {
    fn new(mat: &Material, has_normal_map: bool) -> Self {
        let mut out = Self {
            color: mat.color,
            emissive: [mat.emissive[0], mat.emissive[1], mat.emissive[2], 0.0],
            surface: [
                mat.metallic,
                mat.roughness,
                mat.normal_scale,
                mat.occlusion_strength,
            ],
            flags: [
                match mat.alpha {
                    Alpha::Opaque => 0.0,
                    Alpha::Mask => 1.0,
                    Alpha::Blend => 2.0,
                },
                mat.alpha_cutoff,
                flag(mat.unlit),
                flag(has_normal_map),
            ],
            sidedness: [flag(mat.double_sided), 0.0, 0.0, 0.0],
            uv_scale_offset: [[1.0, 1.0, 0.0, 0.0]; 5],
            uv_rotation_set: [[1.0, 0.0, 0.0, 0.0]; 5],
        };
        for (i, map) in mat.maps.iter().enumerate() {
            let Some(map) = map else {
                continue;
            };
            out.uv_scale_offset[i] = [map.scale.x, map.scale.y, map.offset.x, map.offset.y];
            out.uv_rotation_set[i] = [
                map.rotation.cos(),
                map.rotation.sin(),
                map.uv_set as f32,
                0.0,
            ];
        }
        out
    }
}

#[derive(Clone)]
pub struct Upload {
    pub device: gpu::Device,
    pub queue: gpu::Queue,
    mesh_layout: gpu::BindGroupLayout,
    material_layout: gpu::BindGroupLayout,
    default_tex: gpu::TextureView,
    mipmaps: Arc<OnceLock<Mipmaps>>,
    polygon_line: bool,
}

struct GpuMesh {
    vertices: gpu::Buffer,
    triangles: gpu::Buffer,
    triangle_indices: u32,
    wire: Option<(gpu::Buffer, u32)>,
    matrices: gpu::Buffer,
    bones: gpu::Buffer,
    group: gpu::BindGroup,
    material: usize,
    center: glam::Vec3,
    mirrored: bool,
    mixed_winding: bool,
    has_rigid_vertices: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ObjectTransform {
    world: Mat4,
    normal: Mat4,
    facing: [f32; 4],
}

struct GpuMaterial {
    group: gpu::BindGroup,
    alpha: Alpha,
    two_sided: bool,
}

pub struct GpuImage {
    base: [gpu::TextureView; 2],
    mipmapped: [Option<gpu::TextureView>; 2],
}

#[derive(Clone, Copy, Default)]
pub struct ImageMips([bool; 2]);

impl ImageMips {
    pub fn for_replacement(model: &Model, image: usize) -> Self {
        let mut mips = Self::default();
        for material in &model.materials {
            for (slot, map) in material.maps.iter().enumerate() {
                if let Some(map) = map.filter(|map| map.image == image) {
                    mips.0[image_kind(slot)] |= map.sampling.mip.is_some();
                }
            }
        }
        mips
    }
}

fn image_kind(material_slot: usize) -> usize {
    usize::from(matches!(material_slot, 0 | 4))
}

pub struct GpuModel {
    meshes: Vec<GpuMesh>,
    materials: Vec<GpuMaterial>,
    images: Vec<Option<GpuImage>>,
    samplers: HashMap<Sampling, gpu::Sampler>,
    opaque: Vec<usize>,
    blended: Vec<usize>,
    joint_scratch: Vec<Mat4>,
}

impl GpuModel {
    pub fn replace_image(&mut self, upload: &Upload, model: &Model, slot: usize, view: GpuImage) {
        self.images[slot] = Some(view);
        for (gpu, material) in self.materials.iter_mut().zip(&model.materials) {
            if material.maps.iter().flatten().any(|map| map.image == slot) {
                *gpu = upload.material(material, &self.images, &mut self.samplers);
            }
        }
    }

    pub fn update_pose(&mut self, model: &Model, pose: &Pose, queue: &gpu::Queue) {
        for (gpu, mesh) in self.meshes.iter_mut().zip(&model.meshes) {
            let world = pose.world[mesh.node] * mesh.geometry_to_node;
            let determinant = world.determinant();
            let normal = if determinant.abs() > 1e-20 {
                world.inverse().transpose()
            } else {
                world
            };
            gpu.mirrored = determinant < 0.0;
            gpu.mixed_winding = false;
            if !mesh.joints.is_empty() {
                self.joint_scratch.clear();
                self.joint_scratch.extend(
                    mesh.joints
                        .iter()
                        .map(|&(node, bind)| pose.world[node] * bind),
                );
                queue.write_buffer(&gpu.bones, 0, cast_slice(&self.joint_scratch));
                if !gpu.has_rigid_vertices {
                    gpu.mirrored = self.joint_scratch[0].determinant() < 0.0;
                }
                gpu.mixed_winding = self
                    .joint_scratch
                    .iter()
                    .any(|joint| (joint.determinant() < 0.0) != gpu.mirrored);
            }
            let object = ObjectTransform {
                world,
                normal,
                facing: [flag(gpu.mirrored), 0.0, 0.0, 0.0],
            };
            queue.write_buffer(&gpu.matrices, 0, bytes_of(&object));
            gpu.center = world.transform_point3(mesh.center);
        }
    }
}

impl Upload {
    pub fn image(&self, image: &Texture, mips: ImageMips) -> Result<GpuImage> {
        ensure!(image.width > 0 && image.height > 0, "贴图尺寸无效");
        let limit = self.device.limits().max_texture_dimension_2d;
        ensure!(
            image.width <= limit && image.height <= limit,
            "贴图尺寸超过显卡限制（{limit} 像素）"
        );
        Ok(texture_view(
            &self.device,
            &self.queue,
            image,
            &self.mipmaps,
            mips,
        ))
    }

    fn material(
        &self,
        material: &Material,
        images: &[Option<GpuImage>],
        samplers: &mut HashMap<Sampling, gpu::Sampler>,
    ) -> GpuMaterial {
        let views: [Option<&gpu::TextureView>; 5] = std::array::from_fn(|slot| {
            let map = material.maps[slot]?;
            let image = images.get(map.image)?.as_ref()?;
            let kind = image_kind(slot);
            Some(if map.sampling.mip.is_some() {
                image.mipmapped[kind].as_ref().unwrap_or(&image.base[kind])
            } else {
                &image.base[kind]
            })
        });
        let data = buffer(
            &self.device,
            "material constants",
            gpu::BufferUsages::UNIFORM,
            bytes_of(&Surface::new(material, views[2].is_some())),
        );
        let bindings = material.maps.map(|map| {
            let sampling = map.map_or(Sampling::default(), |map| map.sampling);
            samplers
                .entry(sampling)
                .or_insert_with(|| self.device.create_sampler(&sampler_descriptor(sampling)))
                .clone()
        });
        let mut entries = Vec::with_capacity(11);
        entries.push(gpu::BindGroupEntry {
            binding: 0,
            resource: data.as_entire_binding(),
        });
        for (i, view) in views.into_iter().enumerate() {
            entries.push(gpu::BindGroupEntry {
                binding: i as u32 + 1,
                resource: gpu::BindingResource::TextureView(view.unwrap_or(&self.default_tex)),
            });
            entries.push(gpu::BindGroupEntry {
                binding: i as u32 + 6,
                resource: gpu::BindingResource::Sampler(&bindings[i]),
            });
        }
        let group = self.device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("material"),
            layout: &self.material_layout,
            entries: &entries,
        });
        GpuMaterial {
            group,
            alpha: material.alpha,
            two_sided: material.double_sided,
        }
    }

    pub fn model(&self, model: &Model) -> Result<GpuModel> {
        let device = &self.device;
        let limits = device.limits();
        let mut mipmapped = vec![ImageMips::default(); model.textures.len()];
        for material in &model.materials {
            for (slot, map) in material.maps.iter().enumerate() {
                if let Some(map) = map {
                    mipmapped[map.image].0[image_kind(slot)] |= map.sampling.mip.is_some();
                }
            }
        }
        let images = model
            .textures
            .iter()
            .zip(mipmapped)
            .map(|(texture, mip)| {
                texture
                    .as_ref()
                    .map(|texture| self.image(texture, mip))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut samplers = HashMap::new();
        let materials: Vec<_> = model
            .materials
            .iter()
            .map(|material| self.material(material, &images, &mut samplers))
            .collect();
        let mut meshes = Vec::with_capacity(model.meshes.len());
        let mut opaque = Vec::new();
        let mut blended = Vec::new();
        for mesh in &model.meshes {
            let vertices: &[u8] = cast_slice(&mesh.vertices);
            let indices: &[u8] = cast_slice(&mesh.indices);
            ensure!(
                vertices.len() as u64 <= limits.max_buffer_size
                    && indices.len() as u64 <= limits.max_buffer_size,
                "网格尺寸超过单个显存缓冲区限制"
            );
            let vertices = buffer(device, "vertices", gpu::BufferUsages::VERTEX, vertices);
            let triangles = buffer(device, "triangles", gpu::BufferUsages::INDEX, indices);
            let wire = if self.polygon_line {
                None
            } else {
                ensure!(
                    indices.len() as u64 * 2 <= limits.max_buffer_size,
                    "线框网格超过单个显存缓冲区限制"
                );
                let lines: Vec<_> = mesh
                    .indices
                    .chunks_exact(3)
                    .flat_map(|tri| [tri[0], tri[1], tri[1], tri[2], tri[2], tri[0]])
                    .collect();
                Some((
                    buffer(
                        device,
                        "wire edges",
                        gpu::BufferUsages::INDEX,
                        cast_slice(&lines),
                    ),
                    lines.len() as u32,
                ))
            };
            let matrices = buffer(
                device,
                "object transform",
                gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
                bytes_of(&ObjectTransform {
                    world: Mat4::IDENTITY,
                    normal: Mat4::IDENTITY,
                    facing: [0.0; 4],
                }),
            );
            let bones = device.create_buffer(&gpu::BufferDescriptor {
                label: Some("skin matrices"),
                size: (mesh.joints.len().max(1) * size_of::<Mat4>()) as u64,
                usage: gpu::BufferUsages::STORAGE | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("object transform and skin"),
                layout: &self.mesh_layout,
                entries: &[
                    gpu::BindGroupEntry {
                        binding: 0,
                        resource: matrices.as_entire_binding(),
                    },
                    gpu::BindGroupEntry {
                        binding: 1,
                        resource: bones.as_entire_binding(),
                    },
                ],
            });
            let list = if materials[mesh.material].alpha == Alpha::Blend {
                &mut blended
            } else {
                &mut opaque
            };
            list.push(meshes.len());
            meshes.push(GpuMesh {
                vertices,
                triangles,
                triangle_indices: mesh.indices.len() as u32,
                wire,
                matrices,
                bones,
                group,
                material: mesh.material,
                center: glam::Vec3::ZERO,
                mirrored: false,
                mixed_winding: false,
                has_rigid_vertices: mesh
                    .vertices
                    .iter()
                    .any(|vertex| vertex.weights.iter().sum::<f32>() <= 0.0001),
            });
        }
        Ok(GpuModel {
            meshes,
            materials,
            images,
            samplers,
            opaque,
            blended,
            joint_scratch: Vec::new(),
        })
    }
}

// Each variant is compiled on its first draw and reused for the lifetime of the
// device. An opaque model no longer waits for blend, overlay and wire shaders.
type Pipeline =
    LazyLock<gpu::RenderPipeline, Box<dyn FnOnce() -> gpu::RenderPipeline + Send + Sync>>;

pub struct Renderer {
    pub model: Option<GpuModel>,
    frame_buffer: gpu::Buffer,
    frame_group: gpu::BindGroup,
    backdrop: Pipeline,
    paint: [[Pipeline; 4]; 2],
    solid: [Pipeline; 2],
    wire: Pipeline,
    overlay: [Pipeline; 2],
}

fn buffer(device: &gpu::Device, label: &str, usage: gpu::BufferUsages, data: &[u8]) -> gpu::Buffer {
    device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: data,
        usage,
    })
}

fn texture_view(
    device: &gpu::Device,
    queue: &gpu::Queue,
    source: &Texture,
    mipmaps: &OnceLock<Mipmaps>,
    mips: ImageMips,
) -> GpuImage {
    let size = gpu::Extent3d {
        width: source.width,
        height: source.height,
        depth_or_array_layers: 1,
    };
    let levels = mips.0.map(|mip| {
        if mip {
            source.width.max(source.height).ilog2() + 1
        } else {
            1
        }
    });
    let create = |kind: usize| {
        let mut usage = gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST;
        if levels[kind] > 1 {
            usage |= gpu::TextureUsages::RENDER_ATTACHMENT;
        }
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("model image"),
            size,
            mip_level_count: levels[kind],
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: IMAGE_FORMATS[kind],
            usage,
            view_formats: &[IMAGE_FORMATS[1 - kind]],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &source.rgba,
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(source.width * 4),
                rows_per_image: None,
            },
            size,
        );
        if levels[kind] > 1 {
            mipmaps.get_or_init(|| Mipmaps::new(device)).generate(
                device,
                queue,
                &texture,
                levels[kind],
                kind,
            );
        }
        texture
    };
    let primary = usize::from(levels[0] == 1 && levels[1] > 1);
    let shared = create(primary);
    let base = IMAGE_FORMATS.map(|format| {
        shared.create_view(&gpu::TextureViewDescriptor {
            format: Some(format),
            mip_level_count: Some(1),
            ..Default::default()
        })
    });
    // Color and data views share level zero. Their mip chains need different averages.
    let mipmapped = std::array::from_fn(|kind| {
        (levels[kind] > 1).then(|| {
            if kind == primary {
                shared.create_view(&Default::default())
            } else {
                create(kind).create_view(&Default::default())
            }
        })
    });
    GpuImage { base, mipmapped }
}

fn sampler_descriptor(sampling: Sampling) -> gpu::SamplerDescriptor<'static> {
    let address = |wrap| match wrap {
        Wrap::Repeat => gpu::AddressMode::Repeat,
        Wrap::Clamp => gpu::AddressMode::ClampToEdge,
        Wrap::Mirror => gpu::AddressMode::MirrorRepeat,
    };
    let filter = |filter| match filter {
        Filter::Nearest => gpu::FilterMode::Nearest,
        Filter::Linear => gpu::FilterMode::Linear,
    };
    gpu::SamplerDescriptor {
        address_mode_u: address(sampling.u),
        address_mode_v: address(sampling.v),
        mag_filter: filter(sampling.mag),
        min_filter: filter(sampling.min),
        mipmap_filter: filter(sampling.mip.unwrap_or(Filter::Nearest)),
        ..Default::default()
    }
}

fn uniform(binding: u32, visibility: gpu::ShaderStages, size: usize) -> gpu::BindGroupLayoutEntry {
    gpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: gpu::BindingType::Buffer {
            ty: gpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(size as u64),
        },
        count: None,
    }
}

impl Renderer {
    pub fn new(state: &egui_wgpu::RenderState) -> (Self, Upload) {
        let device = &state.device;
        let shader = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("model viewport shaders"),
            source: gpu::ShaderSource::Wgsl(include_str!("viewport.wgsl").into()),
        });
        let frame_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("viewport camera"),
            entries: &[uniform(
                0,
                gpu::ShaderStages::VERTEX_FRAGMENT,
                size_of::<Frame>(),
            )],
        });
        let mesh_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("mesh and skin"),
            entries: &[
                uniform(0, gpu::ShaderStages::VERTEX, size_of::<ObjectTransform>()),
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::VERTEX,
                    count: None,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(64),
                    },
                },
            ],
        });
        let mut material_entries = vec![uniform(
            0,
            gpu::ShaderStages::FRAGMENT,
            size_of::<Surface>(),
        )];
        for binding in 1..=5 {
            material_entries.push(gpu::BindGroupLayoutEntry {
                binding,
                visibility: gpu::ShaderStages::FRAGMENT,
                count: None,
                ty: gpu::BindingType::Texture {
                    sample_type: gpu::TextureSampleType::Float { filterable: true },
                    view_dimension: gpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            });
        }
        for binding in 6..=10 {
            material_entries.push(gpu::BindGroupLayoutEntry {
                binding,
                visibility: gpu::ShaderStages::FRAGMENT,
                count: None,
                ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
            });
        }
        let material_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("material maps"),
            entries: &material_entries,
        });
        let background_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("viewport backdrop"),
            bind_group_layouts: &[&frame_layout],
            push_constant_ranges: &[],
        });
        let draw_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("model draw"),
            bind_group_layouts: &[&frame_layout, &mesh_layout, &material_layout],
            push_constant_ranges: &[],
        });
        let frame_buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("frame constants"),
            size: size_of::<Frame>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_group = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &frame_layout,
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: frame_buffer.as_entire_binding(),
            }],
        });
        const ATTRIBUTES: [gpu::VertexAttribute; 7] = gpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2,
                3 => Float32x2, 4 => Uint32x4, 5 => Float32x4, 6 => Float32x4];
        let vertex = gpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: gpu::VertexStepMode::Vertex,
            attributes: &ATTRIBUTES,
        };
        let format = state.target_format;
        let sample_count = samples(state.adapter.get_info().device_type == gpu::DeviceType::Cpu);
        let pipeline = |fragment: &'static str,
                        background: bool,
                        blend: bool,
                        cull: bool,
                        facing: gpu::FrontFace,
                        wire: bool,
                        polygon_line: bool|
         -> Pipeline {
            let device = device.clone();
            let shader = shader.clone();
            let vertex = vertex.clone();
            let layout = if background {
                background_layout.clone()
            } else {
                draw_layout.clone()
            };
            LazyLock::new(Box::new(move || {
                let overlay = fragment.starts_with("overlay_");
                let (vs, buffers) = if background {
                    ("background_vertex", &[][..])
                } else if overlay {
                    ("overlay_vertex", std::slice::from_ref(&vertex))
                } else {
                    ("model_vertex", std::slice::from_ref(&vertex))
                };
                device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                    label: Some(fragment),
                    layout: Some(&layout),
                    vertex: gpu::VertexState {
                        module: &shader,
                        entry_point: Some(vs),
                        buffers,
                        compilation_options: Default::default(),
                    },
                    fragment: Some(gpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(gpu::ColorTargetState {
                            format,
                            blend: blend.then_some(gpu::BlendState::ALPHA_BLENDING),
                            write_mask: gpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: gpu::PrimitiveState {
                        front_face: facing,
                        cull_mode: cull.then_some(gpu::Face::Back),
                        topology: if wire && !polygon_line {
                            gpu::PrimitiveTopology::LineList
                        } else {
                            gpu::PrimitiveTopology::TriangleList
                        },
                        polygon_mode: if wire && polygon_line {
                            gpu::PolygonMode::Line
                        } else {
                            gpu::PolygonMode::Fill
                        },
                        ..Default::default()
                    },
                    depth_stencil: Some(gpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: !background && !blend,
                        depth_compare: if background {
                            gpu::CompareFunction::Always
                        } else {
                            gpu::CompareFunction::LessEqual
                        },
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: gpu::MultisampleState {
                        count: sample_count.into(),
                        ..Default::default()
                    },
                    multiview: None,
                    cache: None,
                })
            }))
        };
        let polygon_line = device.features().contains(gpu::Features::POLYGON_MODE_LINE);
        let front = [gpu::FrontFace::Ccw, gpu::FrontFace::Cw];
        let backdrop = pipeline(
            "background_fragment",
            true,
            false,
            false,
            front[0],
            false,
            false,
        );
        let paint = front.map(|front| {
            std::array::from_fn(|i| {
                pipeline(
                    "model_fragment",
                    false,
                    i >= 2,
                    i % 2 == 0,
                    front,
                    false,
                    false,
                )
            })
        });
        let solid =
            front.map(|front| pipeline("solid_fragment", false, false, false, front, false, false));
        let wire = pipeline(
            "wire_fragment",
            false,
            false,
            false,
            front[0],
            true,
            polygon_line,
        );
        let overlay = front.map(|facing| {
            let fragment = if polygon_line {
                "overlay_face_fragment"
            } else {
                "overlay_edge_fragment"
            };
            pipeline(fragment, false, true, false, facing, true, polygon_line)
        });
        let mipmaps = Arc::new(OnceLock::new());
        let default_tex = texture_view(
            device,
            &state.queue,
            &Texture {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            },
            &mipmaps,
            ImageMips::default(),
        )
        .base[0]
            .clone();
        let renderer = Self {
            model: None,
            frame_buffer,
            frame_group,
            backdrop,
            paint,
            solid,
            wire,
            overlay,
        };
        let upload = Upload {
            device: device.clone(),
            queue: state.queue.clone(),
            mesh_layout,
            material_layout,
            default_tex,
            mipmaps,
            polygon_line,
        };
        (renderer, upload)
    }
}

pub struct ViewportCallback {
    pub frame: Frame,
    pub mode: DisplayMode,
    pub first_frame: Option<(Instant, Arc<AtomicU64>)>,
}

impl egui_wgpu::CallbackTrait for ViewportCallback {
    fn prepare(
        &self,
        _: &gpu::Device,
        queue: &gpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut gpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<gpu::CommandBuffer> {
        if let Some(renderer) = resources.get::<Renderer>() {
            queue.write_buffer(&renderer.frame_buffer, 0, bytes_of(&self.frame));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut gpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(renderer) = resources.get::<Renderer>() else {
            return;
        };
        pass.set_pipeline(&renderer.backdrop);
        pass.set_bind_group(0, &renderer.frame_group, &[]);
        pass.draw(0..3, 0..1);
        let Some(model) = &renderer.model else {
            return;
        };
        let draw_mesh = |pass: &mut gpu::RenderPass<'static>, index: usize, overlay: bool| {
            let mesh = &model.meshes[index];
            let mat = &model.materials[mesh.material];
            let facing = usize::from(mesh.mirrored);
            let pipeline = if overlay {
                &renderer.overlay[facing]
            } else {
                match self.mode {
                    DisplayMode::Material | DisplayMode::Overlay => {
                        let index = if mat.alpha == Alpha::Blend { 2 } else { 0 }
                            + usize::from(mat.two_sided || mesh.mixed_winding);
                        &renderer.paint[facing][index]
                    }
                    DisplayMode::Solid => &renderer.solid[facing],
                    DisplayMode::Wire => &renderer.wire,
                }
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &mesh.group, &[]);
            pass.set_bind_group(2, &mat.group, &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            let (indices, count) = match (&mesh.wire, overlay || self.mode == DisplayMode::Wire) {
                (Some((buffer, count)), true) => (buffer, *count),
                _ => (&mesh.triangles, mesh.triangle_indices),
            };
            pass.set_index_buffer(indices.slice(..), gpu::IndexFormat::Uint32);
            pass.draw_indexed(0..count, 0, 0..1);
        };
        for &index in &model.opaque {
            draw_mesh(pass, index, false);
        }
        let blended: Cow<'_, [usize]> = if self.mode.material() && model.blended.len() > 1 {
            let eye = glam::Vec3::from_slice(&self.frame.eye);
            let mut order = model.blended.clone();
            order.sort_by(|a, b| {
                model.meshes[*b]
                    .center
                    .distance_squared(eye)
                    .total_cmp(&model.meshes[*a].center.distance_squared(eye))
            });
            Cow::Owned(order)
        } else {
            Cow::Borrowed(&model.blended)
        };
        for &index in blended.iter() {
            draw_mesh(pass, index, false);
        }
        if self.mode == DisplayMode::Overlay {
            for &index in model.opaque.iter().chain(blended.iter()) {
                draw_mesh(pass, index, true);
            }
        }
        if let Some((start, result)) = &self.first_frame {
            let _ = result.compare_exchange(
                0,
                start.elapsed().as_micros().max(1) as u64,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }
}
