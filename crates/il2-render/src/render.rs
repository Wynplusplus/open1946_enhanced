//! Minimal wgpu renderer: textured, lit, alpha-tested triangle meshes.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// Index into the mesh's node transforms (0 for unanimated geometry).
    pub node: u32,
}

/// A vertex of the screen-space overlay: pixel position, atlas UV, RGBA colour.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct OverlayVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Per-instance transform of an instanced draw: the top three rows of an affine matrix.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct InstanceRaw {
    pub rows: [[f32; 4]; 3],
    /// Colour multiplying the texture (white for ordinary objects).
    pub color: [f32; 4],
}

impl InstanceRaw {
    pub fn from_mat4(m: Mat4) -> Self {
        Self::colored(m, [1.0; 4])
    }

    pub fn colored(m: Mat4, color: [f32; 4]) -> Self {
        let r = m.transpose().to_cols_array_2d();
        Self {
            rows: [r[0], r[1], r[2]],
            color,
        }
    }
}

/// Draws `mesh` batches `batches` whose LOD level is `level`, once per instance in `instances`
/// (a range of the buffer given to `Renderer::set_instances`).
#[derive(Clone)]
pub struct InstancedDraw<'a> {
    pub mesh: &'a GpuMesh,
    pub batches: std::ops::Range<usize>,
    pub level: u8,
    pub instances: std::ops::Range<u32>,
}

#[cfg(test)]
mod tests {
    use super::select_lod;

    #[test]
    fn lod_selection() {
        let l = [40.0, 100.0, 250.0];
        assert_eq!(select_lod(&l, 10.0), Some(0));
        assert_eq!(select_lod(&l, 40.0), Some(1));
        assert_eq!(select_lod(&l, 249.0), Some(2));
        assert_eq!(select_lod(&l, 300.0), None);
        assert_eq!(select_lod(&[], 1e6), Some(0));
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light_dir: [f32; 4],
    fog: [f32; 4],
    zenith: [f32; 4],
}

/// Lighting and sky colours of the scene.
#[derive(Clone, Copy, Debug)]
pub struct Environment {
    /// Unit vector towards the sun (world, z up).
    pub sun: Vec3,
    /// Brightness of lit surfaces, 0..1.
    pub light: f32,
    /// Horizon (and fog) colour.
    pub horizon: [f32; 3],
    pub zenith: [f32; 3],
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            sun: Vec3::new(0.4, 0.3, 1.0).normalize(),
            light: 1.0,
            horizon: [SKY[0] as f32, SKY[1] as f32, SKY[2] as f32],
            zenith: [0.16, 0.30, 0.62],
        }
    }
}

/// Sky/fog colour (linear) and fog density per metre.
pub const SKY: [f64; 3] = [0.42, 0.55, 0.70];
pub const FOG_DENSITY: f32 = 1.0 / 45_000.0;

/// CPU-side terrain: a grid mesh in world coordinates plus land-type data.
pub struct TerrainData {
    pub mesh: MeshData,
    pub cell: f32,
    /// Land-type bytes, row 0 at the north edge.
    pub types: (u32, u32, Vec<u8>),
    /// 32 field textures (same size), indexed by land-type slot.
    pub fields: Vec<Image>,
    /// Repeat length in metres per slot.
    pub tile: [f32; 32],
    /// Slots drawn as water: water-group slots (28..31) whose texture is a water texture.
    pub water: [bool; 32],
}

pub struct GpuTerrain {
    pub mesh: GpuMesh,
    bind: wgpu::BindGroup,
    /// Open sea around the camera beyond the map's edges (vertices with node 1), and the
    /// point it is centred on.
    sea: Option<(GpuMesh, f64, f64)>,
}

/// Half-size of the sea quad; past the fog anyway.
const SEA_HALF: f64 = 80_000.0;
/// The sea quad is rebuilt when the camera moves this far from its centre.
const SEA_RECENTRE: f64 = 20_000.0;

/// RGBA8 image, top row first.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn solid(rgba: [u8; 4]) -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
        }
    }
}

/// A draw call: a range of indices using one texture.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub first: u32,
    pub count: u32,
    pub texture: usize,
    /// Alpha-test cutoff; 0 disables the test.
    pub alpha_cutoff: f32,
    pub blend: BlendMode,
    /// Pull the surface towards the camera so decals win over coplanar skin.
    pub depth_offset: bool,
    /// Self-lit (material without ambient and diffuse light): not shaded by the sun.
    pub unlit: bool,
    /// `(LOD group, level)`; the batch is drawn only when that level is selected for the group.
    pub lod: Option<(u32, u8)>,
    /// Texture coordinates clamp to the edge instead of repeating (`tfWrapX 0`, `tfWrapY 0`):
    /// decals placed over larger faces.
    pub clamp: bool,
    /// Texture coordinate transform `(offset u, offset v, scale u, scale v)`
    /// (`TextureCoordScale`; `UV_IDENTITY` for none).
    pub uv: [f32; 4],
    /// Seen from both sides (`tfDoubleSide`): never culled.
    pub double_side: bool,
    /// The layer's colour scale (`ColorScale`), multiplying the texture before the alpha test:
    /// cockpit glass at 10 % opacity, unused marking slots at 0.
    pub color: [f32; 4],
    /// A `_night` material: drawn only while its mesh's panel lights are on.
    pub night: bool,
    /// The gunsight's reticle (`Reticle` and the like): its brightness follows the
    /// renderer's `reticle_gain` in the foreground (`docs/behavior/cockpit.md`, "Reticle brightness").
    pub reticle: bool,
}

/// The identity texture coordinate transform of `Batch::uv`.
pub const UV_IDENTITY: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Opaque,
    Alpha,
    Additive,
    /// `tfBlendAdd` without `tfBlend`: `DST_COLOR, SRC_COLOR`, i.e. twice the product of the
    /// layer and what is under it (mid-grey leaves it unchanged; the cockpits' grain).
    Modulate2x,
}

impl BlendMode {
    const ALL: [BlendMode; 4] = [
        BlendMode::Opaque,
        BlendMode::Alpha,
        BlendMode::Additive,
        BlendMode::Modulate2x,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// CPU-side mesh ready for upload.
#[derive(Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    pub textures: Vec<Image>,
    /// Per LOD group, the distance up to which each level is used.
    pub lod_distances: Vec<Vec<f32>>,
    /// Number of node transforms the vertices refer to (at least 1).
    pub node_count: usize,
    /// Initial node transforms; identity when empty.
    pub node_init: Vec<Mat4>,
    /// The texture that is the cockpit mirror's surface (material `MIRROR`): it shows the
    /// renderer's mirror image instead.
    pub mirror_texture: Option<usize>,
}

/// Level used at `distance`: the first whose limit is beyond it; `None` past the last (culled).
pub fn select_lod(limits: &[f32], distance: f32) -> Option<u8> {
    if limits.is_empty() {
        return Some(0);
    }
    limits.iter().position(|&l| distance < l).map(|i| i as u8)
}

/// Which winding faces the camera: the meshes' triangles as the formats give them.
const FRONT_FACE: wgpu::FrontFace = wgpu::FrontFace::Ccw;

pub struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    /// Batches with the index of their bind group in `materials`.
    batches: Vec<(Batch, usize)>,
    materials: Vec<wgpu::BindGroup>,
    lod_distances: Vec<Vec<f32>>,
    /// Per-mesh model transform.
    instance: wgpu::Buffer,
    nodes: wgpu::Buffer,
    node_count: usize,
    instance_bg: wgpu::BindGroup,
    /// Draw only the faces turned towards the camera (except double-sided materials).
    cull: std::cell::Cell<bool>,
    night: std::cell::Cell<bool>,
}

impl GpuMesh {
    /// Culls back faces from now on, or stops. The own aircraft seen from its cockpit: the
    /// inside of its skin around the pilot does not show, as in the original.
    /// Shows or hides the mesh's `_night` materials (the cockpit lights).
    pub fn set_night(&self, on: bool) {
        self.night.set(on);
    }

    pub fn set_cull(&self, on: bool) {
        self.cull.set(on);
    }
}

pub struct Renderer {
    pub window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    /// Indexed by `instanced * 6 + BlendMode::index() * 2 + depth_offset`.
    pipelines: Vec<wgpu::RenderPipeline>,
    instances: wgpu::Buffer,
    pub env: Environment,
    overlay_pipeline: wgpu::RenderPipeline,
    overlay_screen: wgpu::Buffer,
    overlay_screen_bg: wgpu::BindGroup,
    overlay_tex_layout: wgpu::BindGroupLayout,
    overlay_atlas: Option<wgpu::BindGroup>,
    overlay_vbuf: wgpu::Buffer,
    overlay_count: u32,
    terrain_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    terrain_layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    /// Where the foreground pass goes instead of over the whole frame: x, y, width, height
    /// in pixels. Set, it is drawn after the overlay, inside this rectangle (a 3D view in a
    /// menu, `Renderer::set_inset`).
    inset: Option<[u32; 4]>,
    /// The fog's density relative to the default (the Setup's visibility).
    pub fog_scale: f32,
    /// Globals of the foreground (cockpit) pass, drawn after clearing depth.
    fg_globals: wgpu::Buffer,
    /// The cockpit lamps are on: the foreground is lit at least this much (0 for off).
    pub cockpit_lamp: f32,
    /// The cockpit reticle's brightness against its material's (1: as the material says).
    pub reticle_gain: f32,
    fg_globals_bg: wgpu::BindGroup,
    /// The cockpit mirror: the world drawn from the reflected eye into this texture, which the
    /// mirror's material shows (`Renderer::set_mirror`).
    mirror_tex: wgpu::TextureView,
    mirror_depth: wgpu::TextureView,
    mirror_globals: wgpu::Buffer,
    mirror_globals_bg: wgpu::BindGroup,
    mirror_vp: Option<Mat4>,
    /// The mirror leaves out the static objects (`showMirror` 1); it has been drawn since it
    /// was last cleared.
    pub mirror_no_statics: bool,
    mirror_drawn: std::cell::Cell<bool>,
    instance_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    clamp_sampler: wgpu::Sampler,
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Size of the cockpit mirror's image, pixels.
const MIRROR_SIZE: u32 = 512;

fn create_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn uniform_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn instance_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let buf = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("instance"),
        entries: &[
            buf(0, wgpu::BufferBindingType::Uniform),
            buf(1, wgpu::BufferBindingType::Storage { read_only: true }),
        ],
    })
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(window.clone()),
        ));
        let surface = instance
            .create_surface(window.clone())
            .expect("create surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("no suitable GPU adapter");
        let size = window.inner_size();
        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface not supported by adapter");
        Self::build(adapter, Some(window), Some(surface), config)
    }

    /// Renderer without a window, for screenshots.
    pub fn headless(width: u32, height: u32) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("no GPU adapter");
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            color_space: Default::default(),
        };
        Self::build(adapter, None, None, config)
    }

    fn build(
        adapter: wgpu::Adapter,
        window: Option<Arc<Window>>,
        surface: Option<wgpu::Surface<'static>>,
        config: wgpu::SurfaceConfiguration,
    ) -> Self {
        // Large maps' terrain meshes outgrow the default 256 MB buffer limit: take what the
        // adapter offers.
        let have = adapter.limits();
        let limits = wgpu::Limits {
            max_buffer_size: have.max_buffer_size,
            ..wgpu::Limits::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .expect("request device");
        if let Some(s) = &surface {
            s.configure(&device, &config);
        }
        let depth = create_depth(&device, config.width, config.height);

        let globals_layout = uniform_layout(&device, "globals");
        let instance_layout = instance_layout(&device);
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let fg_globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("foreground globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fg_globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("foreground globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: fg_globals.as_entire_binding(),
            }],
        });
        let mirror_globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirror globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mirror_globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mirror globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: mirror_globals.as_entire_binding(),
            }],
        });
        let mirror_tex = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("mirror"),
                size: wgpu::Extent3d {
                    width: MIRROR_SIZE,
                    height: MIRROR_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mirror_depth = create_depth(&device, MIRROR_SIZE, MIRROR_SIZE);
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&instance_layout),
                Some(&texture_layout),
            ],
            ..Default::default()
        });
        let mut pipelines = Vec::new();
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32],
        };
        let instance_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceRaw>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4],
        };
        let plain_buffers = [Some(vertex_layout.clone())];
        let instanced_buffers = [Some(vertex_layout), Some(instance_vertex_layout)];
        // Plain, instanced, then plain with back faces culled (`GpuMesh::set_cull`).
        for (instanced, cull) in [(false, false), (true, false), (false, true)] {
            for mode in BlendMode::ALL {
                for offset in [false, true] {
                    let blend = match mode {
                        BlendMode::Opaque => None,
                        BlendMode::Alpha => Some(wgpu::BlendState::ALPHA_BLENDING),
                        BlendMode::Additive => Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent::OVER,
                        }),
                        BlendMode::Modulate2x => Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Dst,
                                dst_factor: wgpu::BlendFactor::Src,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                    };
                    pipelines.push(device.create_render_pipeline(
                        &wgpu::RenderPipelineDescriptor {
                            label: Some("main"),
                            layout: Some(&layout),
                            vertex: wgpu::VertexState {
                                module: &shader,
                                entry_point: Some(if instanced { "vs_inst" } else { "vs_main" }),
                                buffers: if instanced {
                                    &instanced_buffers
                                } else {
                                    &plain_buffers
                                },
                                compilation_options: Default::default(),
                            },
                            fragment: Some(wgpu::FragmentState {
                                module: &shader,
                                entry_point: Some("fs_main"),
                                targets: &[Some(wgpu::ColorTargetState {
                                    format: config.format,
                                    blend,
                                    write_mask: wgpu::ColorWrites::ALL,
                                })],
                                compilation_options: Default::default(),
                            }),
                            primitive: wgpu::PrimitiveState {
                                cull_mode: cull.then_some(wgpu::Face::Back),
                                front_face: FRONT_FACE,
                                ..Default::default()
                            },
                            depth_stencil: Some(wgpu::DepthStencilState {
                                format: DEPTH_FORMAT,
                                depth_write_enabled: Some(mode == BlendMode::Opaque),
                                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                                stencil: Default::default(),
                                bias: if offset {
                                    wgpu::DepthBiasState {
                                        constant: -2,
                                        slope_scale: -1.0,
                                        clamp: 0.0,
                                    }
                                } else {
                                    Default::default()
                                },
                            }),
                            multisample: Default::default(),
                            multiview_mask: None,
                            cache: None,
                        },
                    ));
                }
            }
        }
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: 64 * std::mem::size_of::<InstanceRaw>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let terrain_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let terrain_shader = device.create_shader_module(wgpu::include_wgsl!("terrain.wgsl"));
        let terrain_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&instance_layout),
                Some(&terrain_layout),
            ],
            ..Default::default()
        });
        let terrain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&terrain_pl),
            vertex: wgpu::VertexState {
                module: &terrain_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &terrain_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sky_shader = device.create_shader_module(wgpu::include_wgsl!("sky.wgsl"));
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[Some(&globals_layout)],
            ..Default::default()
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&sky_pl),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Screen-space overlay.
        let overlay_screen_layout = uniform_layout(&device, "overlay screen");
        let overlay_tex_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("overlay texture"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let overlay_shader = device.create_shader_module(wgpu::include_wgsl!("overlay.wgsl"));
        let overlay_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&overlay_screen_layout), Some(&overlay_tex_layout)],
            ..Default::default()
        });
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&overlay_pl),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<OverlayVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: config.format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let overlay_screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let overlay_screen_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay screen"),
            layout: &overlay_screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: overlay_screen.as_entire_binding(),
            }],
        });
        let overlay_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay vertices"),
            size: 6 * 4096 * std::mem::size_of::<OverlayVertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        Self {
            window,
            surface,
            device,
            queue,
            config,
            depth,
            pipelines,
            instances,
            env: Environment::default(),
            overlay_pipeline,
            overlay_screen,
            overlay_screen_bg,
            overlay_tex_layout,
            overlay_atlas: None,
            inset: None,
            fog_scale: 1.0,
            overlay_vbuf,
            overlay_count: 0,
            terrain_pipeline,
            sky_pipeline,
            terrain_layout,
            globals,
            globals_bg,
            fg_globals,
            cockpit_lamp: 0.0,
            reticle_gain: 1.0,
            fg_globals_bg,
            mirror_tex,
            mirror_depth,
            mirror_globals,
            mirror_globals_bg,
            mirror_vp: None,
            mirror_no_statics: false,
            mirror_drawn: std::cell::Cell::new(false),
            instance_layout,
            texture_layout,
            sampler,
            clamp_sampler,
        }
    }

    /// Draws the cockpit mirror's view with this view-projection (eye-relative world to the
    /// mirror image's clip space) before each frame; `None` stops drawing it.
    pub fn set_mirror(&mut self, view_proj: Option<Mat4>) {
        self.mirror_vp = view_proj;
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        if let Some(s) = &self.surface {
            s.configure(&self.device, &self.config);
        }
        self.depth = create_depth(&self.device, w, h);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height as f32
    }

    fn upload_texture(&self, img: &Image) -> wgpu::TextureView {
        let levels = mips(img);
        let size = wgpu::Extent3d {
            width: img.width,
            height: img.height,
            depth_or_array_layers: 1,
        };
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &levels.concat(),
        );
        tex.create_view(&Default::default())
    }

    fn material_bind_group(
        &self,
        view: &wgpu::TextureView,
        alpha_cutoff: f32,
        blended: bool,
        unlit: bool,
        clamp: bool,
        uv: [f32; 4],
        color: [f32; 4],
        reticle: bool,
    ) -> wgpu::BindGroup {
        let params = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("material"),
                contents: bytemuck::cast_slice(&[
                    alpha_cutoff,
                    blended as u32 as f32,
                    unlit as u32 as f32,
                    reticle as u32 as f32,
                    uv[0],
                    uv[1],
                    uv[2],
                    uv[3],
                    color[0],
                    color[1],
                    color[2],
                    color[3],
                ]),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(if clamp {
                        &self.clamp_sampler
                    } else {
                        &self.sampler
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params.as_entire_binding(),
                },
            ],
        })
    }

    /// Another copy of an uploaded mesh with its own transform and node poses; geometry and
    /// textures are shared.
    pub fn instance_of(&self, m: &GpuMesh) -> GpuMesh {
        let instance = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("instance"),
                contents: bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array_2d()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let nodes = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nodes"),
            size: m.nodes.size(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("instance"),
            layout: &self.instance_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: instance.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: nodes.as_entire_binding(),
                },
            ],
        });
        GpuMesh {
            vbuf: m.vbuf.clone(),
            ibuf: m.ibuf.clone(),
            batches: m.batches.clone(),
            materials: m.materials.clone(),
            lod_distances: m.lod_distances.clone(),
            instance,
            nodes,
            node_count: m.node_count,
            instance_bg,
            cull: std::cell::Cell::new(false),
            night: std::cell::Cell::new(false),
        }
    }

    pub fn upload(&self, mesh: &MeshData) -> GpuMesh {
        // Buffers can't be empty; an empty mesh gets one unused vertex and triangle.
        let one_vertex = [Vertex::default()];
        let vertices: &[Vertex] = if mesh.vertices.is_empty() {
            &one_vertex
        } else {
            &mesh.vertices
        };
        let indices: &[u32] = if mesh.indices.is_empty() {
            &[0, 0, 0]
        } else {
            &mesh.indices
        };
        let vbuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vertices"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let ibuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("indices"),
                contents: bytemuck::cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let instance = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("instance"),
                contents: bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array_2d()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let node_count = mesh.node_count.max(1);
        let init: Vec<[[f32; 4]; 4]> = (0..node_count)
            .map(|i| {
                mesh.node_init
                    .get(i)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY)
                    .to_cols_array_2d()
            })
            .collect();
        let nodes = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nodes"),
                contents: bytemuck::cast_slice(&init),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
        let instance_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("instance"),
            layout: &self.instance_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: instance.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: nodes.as_entire_binding(),
                },
            ],
        });
        let views: Vec<wgpu::TextureView> = mesh
            .textures
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if mesh.mirror_texture == Some(i) {
                    self.mirror_tex.clone()
                } else {
                    self.upload_texture(t)
                }
            })
            .collect();
        let mut keys: Vec<(usize, u32, bool, bool, bool, [u32; 4], [u32; 4], bool)> = Vec::new();
        let mut materials = Vec::new();
        let batches = mesh
            .batches
            .iter()
            .map(|b| {
                let blended = b.blend != BlendMode::Opaque;
                let key = (
                    b.texture,
                    b.alpha_cutoff.to_bits(),
                    blended,
                    b.unlit,
                    b.clamp,
                    b.uv.map(f32::to_bits),
                    b.color.map(f32::to_bits),
                    b.reticle,
                );
                let idx = keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                    keys.push(key);
                    materials.push(self.material_bind_group(
                        &views[b.texture],
                        b.alpha_cutoff,
                        blended,
                        b.unlit,
                        b.clamp,
                        b.uv,
                        b.color,
                        b.reticle,
                    ));
                    keys.len() - 1
                });
                (*b, idx)
            })
            .collect();
        GpuMesh {
            vbuf,
            ibuf,
            batches,
            materials,
            lod_distances: mesh.lod_distances.clone(),
            instance,
            nodes,
            node_count,
            instance_bg,
            cull: std::cell::Cell::new(false),
            night: std::cell::Cell::new(false),
        }
    }

    pub fn upload_terrain(&self, t: &TerrainData) -> GpuTerrain {
        let mesh = self.upload(&t.mesh);
        let (w, h, types) = &t.types;
        let type_tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("land types"),
                size: wgpu::Extent3d {
                    width: *w,
                    height: *h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            types,
        );
        let size = t.fields[0].width;
        let levels = mip_chain(&t.fields);
        let mip_count = levels[0].len() as u32;
        // Data order: layer major, then mip.
        let mut data = Vec::new();
        for layer in &levels {
            for m in layer {
                data.extend_from_slice(m);
            }
        }
        let fields_tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("land fields"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: t.fields.len() as u32,
                },
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        );
        let mut info = [0f32; 4 + 32];
        info[0] = t.cell;
        info[1] = *w as f32;
        info[2] = *h as f32;
        // The open sea beyond the edges continues the water the map ends in: the most common
        // water slot along the border, else the first water slot.
        info[3] = {
            let (w, h) = (*w as usize, *h as usize);
            let mut count = [0usize; 32];
            let border = (0..w)
                .flat_map(|c| [(c, 0), (c, h - 1)])
                .chain((0..h).flat_map(|r| [(0, r), (w - 1, r)]));
            for (c, r) in border {
                let slot = (types[r * w + c] & 31) as usize;
                if t.water[slot] {
                    count[slot] += 1;
                }
            }
            match (0..32).max_by_key(|&i| count[i]).filter(|&i| count[i] > 0) {
                Some(i) => i as f32,
                None => t.water.iter().position(|&w| w).map_or(-1.0, |i| i as f32),
            }
        };
        info[4..].copy_from_slice(&t.tile);
        // Water slots are flagged by a negative repeat length.
        for (i, w) in t.water.iter().enumerate() {
            if *w {
                info[4 + i] = -info[4 + i];
            }
        }
        let info_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("terrain info"),
                contents: bytemuck::cast_slice(&info),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let type_view = type_tex.create_view(&Default::default());
        let fields_view = fields_tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout: &self.terrain_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&type_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&fields_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: info_buf.as_entire_binding(),
                },
            ],
        });
        GpuTerrain {
            mesh,
            bind,
            sea: None,
        }
    }

    /// Keeps the open sea around the camera: a flat quad at sea level that the terrain shader
    /// draws as water outside the map and discards inside it.
    pub fn place_sea(&self, t: &mut GpuTerrain, eye: glam::DVec3) {
        let stale = t.sea.as_ref().is_none_or(|(_, x, y)| {
            (eye.x - x).abs() > SEA_RECENTRE || (eye.y - y).abs() > SEA_RECENTRE
        });
        if stale {
            let (cx, cy) = (
                (eye.x / 10_000.0).round() * 10_000.0,
                (eye.y / 10_000.0).round() * 10_000.0,
            );
            let v = |dx: f64, dy: f64| Vertex {
                pos: [(cx + dx) as f32, (cy + dy) as f32, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                node: 1,
            };
            let h = SEA_HALF;
            let data = MeshData {
                vertices: vec![v(-h, -h), v(h, -h), v(h, h), v(-h, h)],
                indices: vec![0, 1, 2, 0, 2, 3],
                batches: vec![Batch {
                    color: [1.0; 4],
                    night: false,
                    reticle: false,
                    double_side: false,
                    clamp: false,
                    first: 0,
                    count: 6,
                    texture: 0,
                    alpha_cutoff: 0.0,
                    blend: BlendMode::Opaque,
                    depth_offset: false,
                    unlit: false,
                    uv: UV_IDENTITY,
                    lod: None,
                }],
                textures: vec![Image::solid([0, 0, 0, 255])],
                lod_distances: Vec::new(),
                node_count: 2,
                node_init: Vec::new(),
                mirror_texture: None,
            };
            t.sea = Some((self.upload(&data), cx, cy));
        }
        if let Some((m, _, _)) = &t.sea {
            self.set_transform(m, Mat4::from_translation((-eye).as_vec3()));
        }
    }

    /// Sets a mesh's node transforms (extra entries are ignored).
    pub fn set_nodes(&self, mesh: &GpuMesh, nodes: &[Mat4]) {
        let n = nodes.len().min(mesh.node_count);
        let data: Vec<[[f32; 4]; 4]> = nodes[..n].iter().map(|m| m.to_cols_array_2d()).collect();
        self.queue
            .write_buffer(&mesh.nodes, 0, bytemuck::cast_slice(&data));
    }

    /// Sets a mesh's model transform.
    pub fn set_transform(&self, mesh: &GpuMesh, m: Mat4) {
        self.queue.write_buffer(
            &mesh.instance,
            0,
            bytemuck::cast_slice(&m.to_cols_array_2d()),
        );
    }

    /// Sets the overlay's texture atlas (alpha coverage; keep a white texel for solid shapes).
    pub fn set_overlay_atlas(&mut self, img: &Image) {
        let view = self.upload_texture(img);
        self.overlay_atlas = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay atlas"),
            layout: &self.overlay_tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }));
    }

    /// Draws the foreground meshes after the overlay inside `rect` (x, y, width, height in
    /// pixels; clipped to the frame), or over the whole frame before it (`None`).
    pub fn set_inset(&mut self, rect: Option<[u32; 4]>) {
        self.inset = rect;
    }

    /// Replaces the overlay triangles drawn on top of the next frames.
    pub fn set_overlay(&mut self, verts: &[OverlayVertex]) {
        let bytes: &[u8] = bytemuck::cast_slice(verts);
        if bytes.len() as u64 > self.overlay_vbuf.size() {
            self.overlay_vbuf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("overlay vertices"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.overlay_vbuf, 0, bytes);
        self.overlay_count = verts.len() as u32;
    }

    /// Replaces the instance transforms that `InstancedDraw::instances` index into.
    pub fn set_instances(&mut self, data: &[InstanceRaw]) {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.instances, 0, bytes);
    }

    fn draw(
        &self,
        target: &wgpu::TextureView,
        view_proj: Mat4,
        distance: f32,
        terrain: Option<&GpuTerrain>,
        meshes: &[&GpuMesh],
        instanced: &[InstancedDraw],
        foreground: Option<(Mat4, &[&GpuMesh])>,
    ) -> wgpu::CommandEncoder {
        let e = &self.env;
        let light = -e.sun;
        let g = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            light_dir: [light.x, light.y, light.z, e.light],
            fog: [
                e.horizon[0],
                e.horizon[1],
                e.horizon[2],
                FOG_DENSITY * self.fog_scale,
            ],
            zenith: [e.zenith[0], e.zenith[1], e.zenith[2], 1.0],
        };
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        if let Some((vp, _)) = foreground {
            let fg = Globals {
                view_proj: vp.to_cols_array_2d(),
                light_dir: [light.x, light.y, light.z, e.light.max(self.cockpit_lamp)],
                zenith: [e.zenith[0], e.zenith[1], e.zenith[2], self.reticle_gain],
                ..g
            };
            self.queue
                .write_buffer(&self.fg_globals, 0, bytemuck::bytes_of(&fg));
        }
        if let Some(vp) = self.mirror_vp {
            let mg = Globals {
                view_proj: vp.to_cols_array_2d(),
                ..g
            };
            self.queue
                .write_buffer(&self.mirror_globals, 0, bytemuck::bytes_of(&mg));
        }
        let mut enc = self.device.create_command_encoder(&Default::default());
        if self.mirror_vp.is_some() {
            self.world_pass(
                &mut enc,
                &self.mirror_tex,
                &self.mirror_depth,
                &self.mirror_globals_bg,
                distance,
                terrain,
                meshes,
                if self.mirror_no_statics {
                    &[]
                } else {
                    instanced
                },
            );
            self.mirror_drawn.set(true);
        } else if self.mirror_drawn.replace(false) {
            // Turned off: the glass goes dark rather than keep the last picture.
            enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mirror off"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mirror_tex,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.05,
                            b: 0.06,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.world_pass(
            &mut enc,
            target,
            &self.depth,
            &self.globals_bg,
            distance,
            terrain,
            meshes,
            instanced,
        );
        if let (Some((_, fg)), None) = (foreground, self.inset) {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("foreground"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.fg_globals_bg, &[]);
            for opaque_pass in [true, false] {
                self.draw_meshes(&mut pass, fg, 0.0, opaque_pass);
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let (Some(atlas), true) = (&self.overlay_atlas, self.overlay_count > 0) {
                self.queue.write_buffer(
                    &self.overlay_screen,
                    0,
                    bytemuck::cast_slice(&[
                        self.config.width as f32,
                        self.config.height as f32,
                        0.0,
                        0.0,
                    ]),
                );
                pass.set_pipeline(&self.overlay_pipeline);
                pass.set_bind_group(0, &self.overlay_screen_bg, &[]);
                pass.set_bind_group(1, atlas, &[]);
                pass.set_vertex_buffer(0, self.overlay_vbuf.slice(..));
                pass.draw(0..self.overlay_count, 0..1);
            }
        }
        if let (Some((_, fg)), Some([x, y, w, h])) = (foreground, self.inset) {
            let (fw, fh) = (self.config.width, self.config.height);
            let (x, y) = (x.min(fw), y.min(fh));
            let (w, h) = (w.min(fw - x), h.min(fh - y));
            if w > 0 && h > 0 {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("inset"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y, w, h);
                pass.set_bind_group(0, &self.fg_globals_bg, &[]);
                for opaque_pass in [true, false] {
                    self.draw_meshes(&mut pass, fg, 0.0, opaque_pass);
                }
            }
        }
        enc
    }

    /// Sky, terrain and the world's meshes into `target`, seen through `globals_bg`'s camera.
    #[allow(clippy::too_many_arguments)]
    fn world_pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        globals_bg: &wgpu::BindGroup,
        distance: f32,
        terrain: Option<&GpuTerrain>,
        meshes: &[&GpuMesh],
        instanced: &[InstancedDraw],
    ) {
        let e = &self.env;
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: e.horizon[0] as f64,
                        g: e.horizon[1] as f64,
                        b: e.horizon[2] as f64,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, globals_bg, &[]);
        if terrain.is_some() {
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
        }
        if let Some(t) = terrain {
            pass.set_pipeline(&self.terrain_pipeline);
            pass.set_bind_group(1, &t.mesh.instance_bg, &[]);
            pass.set_bind_group(2, &t.bind, &[]);
            pass.set_vertex_buffer(0, t.mesh.vbuf.slice(..));
            pass.set_index_buffer(t.mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            for (b, _) in &t.mesh.batches {
                pass.draw_indexed(b.first..b.first + b.count, 0, 0..1);
            }
            if let Some((sea, _, _)) = &t.sea {
                pass.set_bind_group(1, &sea.instance_bg, &[]);
                pass.set_vertex_buffer(0, sea.vbuf.slice(..));
                pass.set_index_buffer(sea.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..6, 0, 0..1);
            }
        }
        // Opaque geometry first, then blended surfaces on top without depth writes.
        for opaque_pass in [true, false] {
            self.draw_meshes(&mut pass, meshes, distance, opaque_pass);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for d in instanced {
                if d.instances.is_empty() {
                    continue;
                }
                let m = d.mesh;
                pass.set_bind_group(1, &m.instance_bg, &[]);
                pass.set_vertex_buffer(0, m.vbuf.slice(..));
                pass.set_index_buffer(m.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                for (b, mat) in &m.batches[d.batches.clone()] {
                    if (b.blend == BlendMode::Opaque) != opaque_pass
                        || b.lod.is_some_and(|(_, l)| l != d.level)
                    {
                        continue;
                    }
                    pass.set_pipeline(
                        &self.pipelines[BlendMode::ALL.len() * 2
                            + b.blend.index() * 2
                            + b.depth_offset as usize],
                    );
                    pass.set_bind_group(2, &m.materials[*mat], &[]);
                    pass.draw_indexed(b.first..b.first + b.count, 0, d.instances.clone());
                }
            }
        }
    }

    fn draw_meshes(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        meshes: &[&GpuMesh],
        distance: f32,
        opaque_pass: bool,
    ) {
        for m in meshes {
            pass.set_bind_group(1, &m.instance_bg, &[]);
            pass.set_vertex_buffer(0, m.vbuf.slice(..));
            pass.set_index_buffer(m.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            for (b, mat) in &m.batches {
                if (b.blend == BlendMode::Opaque) != opaque_pass || (b.night && !m.night.get()) {
                    continue;
                }
                if let Some((g, level)) = b.lod {
                    if select_lod(&m.lod_distances[g as usize], distance) != Some(level) {
                        continue;
                    }
                }
                let set = if m.cull.get() && !b.double_side { 2 } else { 0 };
                pass.set_pipeline(
                    &self.pipelines[BlendMode::ALL.len() * 2 * set
                        + b.blend.index() * 2
                        + b.depth_offset as usize],
                );
                pass.set_bind_group(2, &m.materials[*mat], &[]);
                pass.draw_indexed(b.first..b.first + b.count, 0, 0..1);
            }
        }
    }

    /// Renders a frame. `foreground` meshes (the cockpit) are drawn last with their own
    /// view-projection after clearing depth, so they can use a much closer near plane.
    pub fn render(
        &mut self,
        view_proj: Mat4,
        distance: f32,
        terrain: Option<&GpuTerrain>,
        meshes: &[&GpuMesh],
        instanced: &[InstancedDraw],
        foreground: Option<(Mat4, &[&GpuMesh])>,
    ) {
        let Some(surface) = &self.surface else { return };
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                surface.configure(&self.device, &self.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let enc = self.draw(
            &view, view_proj, distance, terrain, meshes, instanced, foreground,
        );
        self.queue.submit([enc.finish()]);
        if let Some(w) = &self.window {
            w.pre_present_notify();
        }
        self.queue.present(frame);
    }

    /// Renders one frame offscreen and returns tightly packed RGBA8 pixels.
    pub fn screenshot(
        &self,
        view_proj: Mat4,
        distance: f32,
        terrain: Option<&GpuTerrain>,
        meshes: &[&GpuMesh],
        instanced: &[InstancedDraw],
        foreground: Option<(Mat4, &[&GpuMesh])>,
    ) -> Vec<u8> {
        let (w, h) = (self.config.width, self.config.height);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let mut enc = self.draw(
            &view, view_proj, distance, terrain, meshes, instanced, foreground,
        );
        let row = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map readback buffer"));
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let data = slice.get_mapped_range().expect("map readback range");
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
        }
        // Window surfaces are often BGRA: hand back RGBA.
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in out.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        out
    }
}

/// Full mip chain (box filter) of an RGBA8 image of any size; level 0 first.
fn mips(img: &Image) -> Vec<Vec<u8>> {
    let mut levels = vec![img.rgba.clone()];
    let (mut w, mut h) = (img.width as usize, img.height as usize);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let prev = levels.last().unwrap();
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| {
                        prev[((2 * y + dy).min(h - 1) * w + (2 * x + dx).min(w - 1)) * 4 + c] as u32
                    };
                    next[(y * nw + x) * 4 + c] =
                        ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                }
            }
        }
        levels.push(next);
        (w, h) = (nw, nh);
    }
    levels
}

/// Full mip chains (box filter) for equally sized square RGBA8 images.
fn mip_chain(images: &[Image]) -> Vec<Vec<Vec<u8>>> {
    images
        .iter()
        .map(|img| {
            let mut levels = vec![img.rgba.clone()];
            let mut size = img.width as usize;
            while size > 1 {
                let prev = levels.last().unwrap();
                let half = size / 2;
                let mut next = vec![0u8; half * half * 4];
                for y in 0..half {
                    for x in 0..half {
                        for c in 0..4 {
                            let at = |dx: usize, dy: usize| {
                                prev[((2 * y + dy) * size + 2 * x + dx) * 4 + c] as u32
                            };
                            next[(y * half + x) * 4 + c] =
                                ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                        }
                    }
                }
                levels.push(next);
                size = half;
            }
            levels
        })
        .collect()
}
