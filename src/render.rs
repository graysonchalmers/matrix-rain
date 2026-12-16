use crate::sim::Instance;
use egui::PaintCallbackInfo;
use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use wgpu::{
    BindGroup, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType,
    BlendComponent, BlendFactor, BlendOperation, BlendState, Buffer, BufferAddress,
    BufferBindingType, BufferUsages, ColorTargetState, ColorWrites, Device, Extent3d, FilterMode,
    FragmentState, MipmapFilterMode, MultisampleState, PipelineCompilationOptions, PrimitiveState,
    PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    SamplerDescriptor, ShaderStages, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension, VertexBufferLayout, VertexState, VertexStepMode,
};

pub const ATLAS_COLS: u32 = 8;
pub const ATLAS_ROWS: u32 = 7;
/// Glyph occupies 64 px of a 128 px tile, padded by 32 px on every side.
pub const GLYPH_SCALE: f32 = 64.0 / 128.0;
pub const GLYPH_INSET: f32 = 32.0 / 128.0;
/// 6 mips: levels 0-2 sharpen the body text, levels 3-5 are the soft glow/bloom blobs.
const ATLAS_MIPS: u32 = 6;

const ATLAS_PNG: &[u8] = include_bytes!("../assets/atlas.png");

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    grid: [f32; 2],
    screen: [f32; 2],
    atlas_grid: [f32; 2],
    glyph_inset: f32,
    glyph_scale: f32,
    _pad: [f32; 2],
}

pub struct RenderResources {
    pipeline_body: RenderPipeline,
    pipeline_glow: RenderPipeline,
    uniform: Buffer,
    bind_group: BindGroup,
    body_buf: Buffer,
    glow_buf: Buffer,
    bloom_buf: Buffer,
    body_cap: u64,
    glow_cap: u64,
    bloom_cap: u64,
}

const UNIFORM_SIZE: u64 = 256;
const INITIAL_CAP: u64 = 128 * 1024;

const SHADER: &str = r#"
struct Uniforms {
    grid: vec2<f32>,
    screen: vec2<f32>,
    atlas_grid: vec2<f32>,
    glyph_inset: f32,
    glyph_scale: f32,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_samp: sampler;

struct Instance {
    @location(0) pos: vec2<f32>,
    @location(1) glyph: u32,
    @location(2) rgb: vec3<f32>,
    @location(3) alpha: f32,
    @location(4) spread: f32,
    @location(5) lod: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) lod: f32,
};

fn corner(vi: u32) -> vec2<f32> {
    switch vi {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(0.0, 0.0); }
        case 4u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(0.0, 1.0); }
    }
}

fn glyph_origin(glyph: u32) -> vec2<f32> {
    let acols = u32(u.atlas_grid.x);
    return vec2<f32>(f32(glyph % acols), f32(glyph / acols));
}

@vertex
fn vs_main(in: Instance, @builtin(vertex_index) vi: u32) -> VOut {
    let c = corner(vi);
    let local = (c - vec2<f32>(0.5, 0.5)) * in.spread + vec2<f32>(0.5, 0.5);
    let cell = u.screen / u.grid;
    let px = (in.pos + local) * cell;
    var o: VOut;
    o.clip = vec4<f32>(px.x / u.screen.x * 2.0 - 1.0, 1.0 - px.y / u.screen.y * 2.0, 0.0, 1.0);
    let g = glyph_origin(in.glyph);
    o.uv = (g + vec2<f32>(u.glyph_inset, u.glyph_inset) + local * u.glyph_scale) / u.atlas_grid;
    o.color = vec4<f32>(in.rgb, in.alpha);
    o.lod = in.lod;
    return o;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(atlas_tex, atlas_samp, v.uv, v.lod).a * v.color.a;
    return vec4<f32>(v.color.rgb * a, a);
}
"#;

fn downsample(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            for ch in 0..4usize {
                let mut sum = 0u32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        sum += src[((sy * w + sx) * 4) as usize + ch] as u32;
                    }
                }
                out[((y * nw + x) * 4) as usize + ch] = (sum / 4) as u8;
            }
        }
    }
    out
}

pub fn create_resources(device: &Device, queue: &Queue, target_format: TextureFormat) -> RenderResources {
    let img = image::load_from_memory(ATLAS_PNG).expect("atlas png").to_rgba8();
    let (aw, ah) = (img.width(), img.height());
    let tex = device.create_texture(&TextureDescriptor {
        label: Some("glyph_atlas"),
        size: Extent3d { width: aw, height: ah, depth_or_array_layers: 1 },
        mip_level_count: ATLAS_MIPS,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut level_bytes = img.into_raw();
    let (mut lw, mut lh) = (aw, ah);
    for level in 0..ATLAS_MIPS {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &level_bytes,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
            Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
        );
        if level + 1 < ATLAS_MIPS {
            level_bytes = downsample(&level_bytes, lw, lh);
            lw /= 2;
            lh /= 2;
        }
    }
    let tex_view = tex.create_view(&TextureViewDescriptor::default());
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("atlas_sampler"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..Default::default()
    });

    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("uniforms"),
        size: UNIFORM_SIZE,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("glyph_bind_layout"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    multisampled: false,
                    view_dimension: TextureViewDimension::D2,
                    sample_type: TextureSampleType::Float { filterable: true },
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glyph_bind_group"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glyph_shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glyph_pipeline_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });

    let vertex_layout = VertexBufferLayout {
        array_stride: std::mem::size_of::<Instance>() as BufferAddress,
        step_mode: VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Uint32,
            2 => Float32x3,
            3 => Float32,
            4 => Float32,
            5 => Float32
        ],
    };

    let make_pipeline = |blend: BlendState, label: &str| {
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone())],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: target_format,
                    blend: Some(blend),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };

    let body_blend = BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
    };
    let glow_blend = BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
    };

    let pipeline_body = make_pipeline(body_blend, "glyph_body_pipeline");
    let pipeline_glow = make_pipeline(glow_blend, "glyph_glow_pipeline");

    let new_buf = |label: &str| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: INITIAL_CAP,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };

    RenderResources {
        pipeline_body,
        pipeline_glow,
        uniform,
        bind_group,
        body_buf: new_buf("instances_body"),
        glow_buf: new_buf("instances_glow"),
        bloom_buf: new_buf("instances_bloom"),
        body_cap: INITIAL_CAP,
        glow_cap: INITIAL_CAP,
        bloom_cap: INITIAL_CAP,
    }
}

fn upload(
    device: &Device,
    queue: &Queue,
    buf: &mut Buffer,
    cap: &mut u64,
    label: &str,
    data: &[Instance],
) {
    let bytes: &[u8] = bytemuck::cast_slice(data);
    let needed = (bytes.len() as u64).max(64).next_power_of_two();
    if needed > *cap {
        *cap = needed;
        *buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: needed,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    if !bytes.is_empty() {
        queue.write_buffer(buf, 0, bytes);
    }
}

pub struct PaintCb {
    pub body: Vec<Instance>,
    pub glow: Vec<Instance>,
    pub bloom: Vec<Instance>,
    pub cols: u32,
    pub rows: u32,
}

impl CallbackTrait for PaintCb {
    fn prepare(
        &self,
        device: &Device,
        queue: &Queue,
        screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(res) = resources.get_mut::<RenderResources>() else {
            return Vec::new();
        };
        let u = Uniforms {
            grid: [self.cols as f32, self.rows as f32],
            screen: [
                screen_descriptor.size_in_pixels[0] as f32,
                screen_descriptor.size_in_pixels[1] as f32,
            ],
            atlas_grid: [ATLAS_COLS as f32, ATLAS_ROWS as f32],
            glyph_inset: GLYPH_INSET,
            glyph_scale: GLYPH_SCALE,
            _pad: [0.0, 0.0],
        };
        queue.write_buffer(&res.uniform, 0, bytemuck::bytes_of(&u));

        upload(device, queue, &mut res.body_buf, &mut res.body_cap, "instances_body_grow", &self.body);
        upload(device, queue, &mut res.glow_buf, &mut res.glow_cap, "instances_glow_grow", &self.glow);
        upload(device, queue, &mut res.bloom_buf, &mut res.bloom_cap, "instances_bloom_grow", &self.bloom);
        Vec::new()
    }

    fn paint(&self, _info: PaintCallbackInfo, pass: &mut RenderPass<'static>, resources: &CallbackResources) {
        let Some(res) = resources.get::<RenderResources>() else {
            return;
        };
        // Additive passes first (glow + bloom), then the solid body on top.
        pass.set_pipeline(&res.pipeline_glow);
        pass.set_bind_group(0, &res.bind_group, &[]);
        if !self.glow.is_empty() {
            pass.set_vertex_buffer(0, res.glow_buf.slice(..));
            pass.draw(0..6, 0..self.glow.len() as u32);
        }
        if !self.bloom.is_empty() {
            pass.set_vertex_buffer(0, res.bloom_buf.slice(..));
            pass.draw(0..6, 0..self.bloom.len() as u32);
        }
        pass.set_pipeline(&res.pipeline_body);
        pass.set_bind_group(0, &res.bind_group, &[]);
        if !self.body.is_empty() {
            pass.set_vertex_buffer(0, res.body_buf.slice(..));
            pass.draw(0..6, 0..self.body.len() as u32);
        }
    }
}
