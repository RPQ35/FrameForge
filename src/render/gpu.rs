use crate::project::model::BlendMode;
use crate::render::{CompositeRequest, CompositedFrame, Compositor, CpuCompositor};
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompositeUniforms {
    dims: [f32; 4],
    translate_scale: [f32; 4],
    rot_anchor_opacity: [f32; 4],
    flags: [f32; 4],
    chroma_color: [f32; 4],
    chroma_params: [f32; 4],
}

struct WgpuBackend {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl WgpuBackend {
    fn try_init() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;

        let (device, queue) = block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("FrameForge GPU Compositor"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
            },
            None,
        ))
        .ok()?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/composite.wgsl"))),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("composite_pl"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("composite_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Some(Self {
            device,
            queue,
            pipeline,
            bind_group_layout,
            sampler,
        })
    }

    fn render(&self, request: &CompositeRequest) -> Result<CompositedFrame, String> {
        let out_w = request.width.max(2);
        let out_h = request.height.max(2);

        fn tex_desc<'a>(label: &'a str, w: u32, h: u32) -> wgpu::TextureDescriptor<'a> {
            wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }
        }

        let mut tex_a = self.device.create_texture(&tex_desc("ping_a", out_w, out_h));
        let mut tex_b = self.device.create_texture(&tex_desc("ping_b", out_w, out_h));

        // Clear tex_a with project background color
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("clear_enc") });
        {
            let view_a = tex_a.create_view(&wgpu::TextureViewDescriptor::default());
            let _rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_a,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: request.background_color[0] as f64,
                            g: request.background_color[1] as f64,
                            b: request.background_color[2] as f64,
                            a: request.background_color[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }
        self.queue.submit(Some(encoder.finish()));

        // Render each layer ping-ponging tex_a (dst read) -> tex_b (render target)
        for layer in &request.layers {
            let opacity = layer.opacity.clamp(0.0, 1.0);
            if opacity <= 0.001 || layer.frame.width == 0 || layer.frame.height == 0 {
                continue;
            }

            let src_tex = self.device.create_texture(&tex_desc(
                "layer_src",
                layer.frame.width,
                layer.frame.height,
            ));
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &src_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &layer.frame.data,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(layer.frame.width * 4),
                    rows_per_image: Some(layer.frame.height),
                },
                wgpu::Extent3d {
                    width: layer.frame.width,
                    height: layer.frame.height,
                    depth_or_array_layers: 1,
                },
            );

            let uniforms = CompositeUniforms {
                dims: [
                    out_w as f32,
                    out_h as f32,
                    layer.frame.width as f32,
                    layer.frame.height as f32,
                ],
                translate_scale: [
                    layer.transform.x,
                    layer.transform.y,
                    layer.transform.scale_x,
                    layer.transform.scale_y,
                ],
                rot_anchor_opacity: [
                    -layer.transform.rotation_deg.to_radians(),
                    layer.transform.anchor_x,
                    layer.transform.anchor_y,
                    opacity,
                ],
                flags: [
                    if layer.transform.flip_h { 1.0 } else { 0.0 },
                    if layer.transform.flip_v { 1.0 } else { 0.0 },
                    blend_mode_to_f32(layer.blend_mode),
                    0.0,
                ],
                chroma_color: [
                    layer.chroma_key.key_color[0],
                    layer.chroma_key.key_color[1],
                    layer.chroma_key.key_color[2],
                    if layer.chroma_key.enabled { 1.0 } else { 0.0 },
                ],
                chroma_params: [
                    layer.chroma_key.tolerance,
                    layer.chroma_key.softness,
                    layer.chroma_key.spill_suppression,
                    if layer.chroma_key.matte_view { 1.0 } else { 0.0 },
                ],
            };

            let u_buf = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("composite_uniforms"),
                    contents: bytemuck::bytes_of(&uniforms),
                    usage: wgpu::BufferUsages::UNIFORM,
                });

            let src_view = src_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let dst_read_view = tex_a.create_view(&wgpu::TextureViewDescriptor::default());
            let target_view = tex_b.create_view(&wgpu::TextureViewDescriptor::default());

            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("composite_bg"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: u_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&src_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&dst_read_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });

            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("layer_enc") });
            {
                let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("layer_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                rp.set_pipeline(&self.pipeline);
                rp.set_bind_group(0, &bind_group, &[]);
                rp.draw(0..3, 0..1);
            }
            self.queue.submit(Some(enc.finish()));
            std::mem::swap(&mut tex_a, &mut tex_b);
        }

        // Read back tex_a into RGBA buffer with 256-byte row alignment
        let unpadded_row = out_w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let buf_size = (padded_row * out_h) as u64;

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_staging"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback_enc") });
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &tex_a,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &staging,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(out_h),
                },
            },
            wgpu::Extent3d {
                width: out_w,
                height: out_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = crossbeam_channel::bounded(1);
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "GPU readback channel error".to_string())?
            .map_err(|e| format!("GPU buffer map failed: {:?}", e))?;

        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded_row * out_h) as usize);
        for row in 0..out_h as usize {
            let start = row * padded_row as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded_row as usize]);
        }
        drop(mapped);
        staging.unmap();

        Ok(CompositedFrame {
            width: out_w,
            height: out_h,
            time_us: request.time_us,
            rgba_data: rgba,
        })
    }
}

pub struct GpuCompositor {
    backend: Option<WgpuBackend>,
    pub cpu_fallback: CpuCompositor,
}

impl Default for GpuCompositor {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuCompositor {
    pub fn new() -> Self {
        let backend = WgpuBackend::try_init();
        if backend.is_none() {
            log::warn!("wgpu GPU adapter unavailable; using safe CpuCompositor fallback");
        } else {
            log::info!("wgpu GpuCompositor initialized cleanly");
        }
        Self {
            backend,
            cpu_fallback: CpuCompositor::new(),
        }
    }

    pub fn is_gpu_active(&self) -> bool {
        self.backend.is_some()
    }
}

impl Compositor for GpuCompositor {
    fn composite(&mut self, request: &CompositeRequest) -> Result<CompositedFrame, String> {
        if let Some(ref backend) = self.backend {
            if let Ok(frame) = backend.render(request) {
                return Ok(frame);
            }
        }
        self.cpu_fallback.composite(request)
    }

    fn name(&self) -> &'static str {
        if self.backend.is_some() {
            "GpuCompositor (wgpu + WGSL)"
        } else {
            "GpuCompositor -> CpuCompositor Fallback"
        }
    }
}

fn blend_mode_to_f32(mode: BlendMode) -> f32 {
    match mode {
        BlendMode::Normal => 0.0,
        BlendMode::Multiply => 1.0,
        BlendMode::Screen => 2.0,
        BlendMode::Overlay => 3.0,
        BlendMode::SoftLight => 4.0,
        BlendMode::HardLight => 5.0,
        BlendMode::Lighten => 6.0,
        BlendMode::Darken => 7.0,
        BlendMode::Add => 8.0,
        BlendMode::Difference => 9.0,
    }
}

fn block_on<F: Future>(fut: F) -> F::Output {
    fn noop_clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    fn noop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(noop_clone, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let mut pinned = std::pin::pin!(fut);
    loop {
        match Pin::as_mut(&mut pinned).poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
