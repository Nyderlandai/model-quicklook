use wgpu as gpu;

#[derive(Clone)]
struct Downsample {
    pipeline: gpu::RenderPipeline,
    layout: gpu::BindGroupLayout,
}

#[derive(Clone)]
pub(super) struct Mipmaps([Downsample; 2]);

pub(super) const IMAGE_FORMATS: [gpu::TextureFormat; 2] = [
    gpu::TextureFormat::Rgba8Unorm,
    gpu::TextureFormat::Rgba8UnormSrgb,
];

impl Mipmaps {
    pub(super) fn new(device: &gpu::Device) -> Self {
        let shader = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("texture mipmaps"),
            source: gpu::ShaderSource::Wgsl(include_str!("mipmaps.wgsl").into()),
        });
        Self(IMAGE_FORMATS.map(|format| {
            let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: Some("texture mipmaps"),
                layout: None,
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
            let layout = pipeline.get_bind_group_layout(0);
            Downsample { pipeline, layout }
        }))
    }

    pub(super) fn generate(
        &self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        texture: &gpu::Texture,
        levels: u32,
        format: usize,
    ) {
        let downsample = &self.0[format];
        let view = |level| {
            texture.create_view(&gpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut source = view(0);
        let mut encoder = device.create_command_encoder(&Default::default());
        for level in 1..levels {
            let dest = view(level);
            let group = device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("texture mipmap inputs"),
                layout: &downsample.layout,
                entries: &[gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&source),
                }],
            });
            {
                let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                    label: Some("texture mipmap"),
                    color_attachments: &[Some(gpu::RenderPassColorAttachment {
                        view: &dest,
                        depth_slice: None,
                        resolve_target: None,
                        ops: gpu::Operations {
                            load: gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
                            store: gpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&downsample.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            source = dest;
        }
        queue.submit([encoder.finish()]);
    }
}
