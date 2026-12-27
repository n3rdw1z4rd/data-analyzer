//! The network renderer: GPU buffers, the drawing passes, picking and GPU timing.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::camera::OrbitCamera;

/// The format egui needs for a texture it shows.
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const PICK: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
/// Samples per pixel with smoothing on. Every wgpu device supports 4.
const SAMPLES: u32 = 4;
/// Picking looks at this many pixels each way around the pointer.
const PICK_REACH: u32 = 6;
const PICK_SIZE: u32 = PICK_REACH * 2 + 1;
/// Texture rows are padded to this many bytes when copied to a buffer.
const PICK_ROW: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
/// The longest side of the picture that tells which nodes can be seen, in pixels.
const LOOK_SIZE: u32 = 1024;
const NONE: u32 = u32::MAX;

/// The alpha of a node that's selected together with others: it gets a ring and is drawn
/// in front. For a single one there's [`FrameInput::selected`].
pub const MARKED: u8 = 254;

/// How one node looks. The shader reads this layout directly.
// Rust: `repr(C)` fixes the field order in memory, and `Pod` ("plain old data")
// lets bytemuck view a slice of these as bytes without copying.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct NodeStyle {
    /// Red, green, blue and alpha. Nodes are solid, so alpha says something else: 0 hides
    /// the node and its links, and [`MARKED`] draws it as selected.
    pub color: [u8; 4],
    /// World units.
    pub radius: f32,
}

/// A line drawn on top of everything, such as a link of the selected node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChosenLink {
    /// The nodes it joins.
    pub ends: [u32; 2],
    /// Red, green, blue and alpha. With an alpha of 0 it takes the colours of its
    /// ends instead, and stands out.
    pub color: [u8; 4],
    /// Whether it fades out towards each end, because the node there is faded.
    pub faded: [bool; 2],
}

/// How to draw the network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How many links to draw, from the start of the list.
    pub links_shown: u32,
    /// Draw at most this many of those, spread evenly over them. The picture
    /// looks much the same with fewer, and takes less time.
    pub links_sampled: u32,
    /// From 0 (invisible) to 1 (solid).
    pub link_opacity: f32,
    /// Points (scaled by the display's pixel ratio).
    pub link_width: f32,
    /// Multiplies every node's radius.
    pub node_scale: f32,
    /// Smooth edges by drawing four samples per pixel.
    pub smooth: bool,
    /// Red, green and blue, from 0 to 1.
    pub background: [f32; 3],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            links_shown: u32::MAX,
            links_sampled: u32::MAX,
            link_opacity: 0.06,
            link_width: 1.0,
            node_scale: 1.0,
            smooth: true,
            background: [0.055, 0.06, 0.07],
        }
    }
}

impl Settings {
    /// How many links these settings draw, if the network has enough.
    pub fn links_drawn(&self) -> u32 {
        self.links_shown.min(self.links_sampled)
    }
}

/// Everything one frame depends on. If two are equal, so are the pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInput {
    /// Where it's seen from.
    pub camera: OrbitCamera,
    /// Pixels.
    pub size: [u32; 2],
    /// Pixels per point; 2 on most Retina displays.
    pub pixel_ratio: f32,
    /// How to draw it.
    pub settings: Settings,
    /// Drawn larger, with a ring, and in front of everything.
    pub selected: Option<u32>,
}

/// The GPU can't run this renderer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedGpu(pub String);

impl std::fmt::Display for UnsupportedGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "this GPU can't draw the network: {}", self.0)
    }
}

impl std::error::Error for UnsupportedGpu {}

/// Matches `View` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    view_proj: [[f32; 4]; 4],
    crop: [f32; 4],
    viewport: [f32; 2],
    focal: f32,
    near: f32,
    distance: f32,
    node_scale: f32,
    link_width: f32,
    link_opacity: f32,
    selected: u32,
    pixel_ratio: f32,
    link_step: f32,
    /// 1 to draw marked nodes as such.
    marks: u32,
}

impl ViewUniform {
    fn new(input: &FrameInput) -> Self {
        let [w, h] = input.size.map(|v| v as f32);
        let s = &input.settings;
        Self {
            view_proj: input.camera.view_proj(w / h).to_cols_array_2d(),
            crop: [1.0, 1.0, 0.0, 0.0],
            viewport: [w, h],
            focal: input.camera.focal(h),
            near: input.camera.near(),
            distance: input.camera.distance,
            node_scale: s.node_scale,
            link_width: s.link_width * input.pixel_ratio,
            link_opacity: s.link_opacity,
            selected: input.selected.unwrap_or(NONE),
            pixel_ratio: input.pixel_ratio,
            link_step: 1.0,
            marks: 1,
        }
    }

    /// Fill the picking texture with the pixels around `at`.
    fn around(mut self, at: Vec2) -> Self {
        let view = Vec2::from(self.viewport);
        let scale = view / PICK_SIZE as f32;
        // The pixel under the pointer, as −1..1 with y up.
        let centre = (at.floor() + 0.5) / view * Vec2::new(2.0, -2.0) + Vec2::new(-1.0, 1.0);
        let offset = -centre * scale;
        self.crop = [scale.x, scale.y, offset.x, offset.y];
        self
    }
}

/// The three things a frame draws, compiled for one level of smoothing.
struct Pipelines {
    nodes: wgpu::RenderPipeline,
    links: wgpu::RenderPipeline,
    chosen_links: wgpu::RenderPipeline,
}

/// The textures a frame draws into, remade when the size changes.
struct Target {
    size: [u32; 2],
    smooth: bool,
    color: wgpu::TextureView,
    #[cfg(test)]
    texture: wgpu::Texture,
    samples: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

/// A small GPU-to-CPU copy that finishes some frames later.
struct Readback {
    buffer: wgpu::Buffer,
    pending: Option<Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

impl Readback {
    fn new(device: &wgpu::Device, label: &str, size: u64) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            pending: None,
        }
    }

    /// Ask for the contents. Call after submitting the copy into the buffer.
    fn start(&mut self) {
        let (send, receive) = channel();
        self.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                // The receiver is gone if the renderer was dropped; nothing to do then.
                let _ = send.send(result);
            });
        self.pending = Some(receive);
    }

    /// The contents, once they've arrived.
    fn take(&mut self) -> Option<Vec<u8>> {
        let result = match self.pending.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                return None;
            }
        };
        self.pending = None;
        result.ok()?;
        let bytes = self
            .buffer
            .get_mapped_range(..)
            .ok()
            .map(|view| view.to_vec());
        self.buffer.unmap();
        bytes
    }
}

/// A picture of which node is where, to tell which can be seen.
struct Look {
    size: [u32; 2],
    ids: wgpu::Texture,
    depth: wgpu::TextureView,
    readback: Readback,
}

impl Look {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let none = wgpu::TextureUsages::empty();
        let copied = wgpu::TextureUsages::COPY_SRC;
        let bytes = u64::from(row_bytes(size[0])) * u64::from(size[1]);
        Self {
            size,
            ids: texture(device, "look", size, 1, PICK, copied),
            depth: view_of(&texture(device, "look depth", size, 1, DEPTH, none)),
            readback: Readback::new(device, "look", bytes),
        }
    }
}

/// Measures how long the GPU takes, on GPUs that can tell.
struct Timer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readback: Readback,
    ns_per_tick: f32,
}

/// One network's buffers, ready to draw.
struct Network {
    node_count: u32,
    link_count: u32,
    chosen_count: u32,
    // Kept to bind again when the chosen links change.
    positions: wgpu::Buffer,
    styles: wgpu::Buffer,
    draw: wgpu::BindGroup,
    chosen: wgpu::BindGroup,
    pick: wgpu::BindGroup,
}

/// Draws one network into a texture, and finds the node under the pointer.
///
/// Give it a network with [`set_network`](Self::set_network), then call
/// [`draw`](Self::draw) whenever the [`FrameInput`] changes.
pub struct NetworkRenderer {
    layout: wgpu::BindGroupLayout,
    view: wgpu::Buffer,
    pick_view: wgpu::Buffer,
    plain: Pipelines,
    smooth: Pipelines,
    pick_pipeline: wgpu::RenderPipeline,
    pick_ids: wgpu::Texture,
    pick_depth: wgpu::TextureView,
    pick_readback: Readback,
    /// The network changed since the pick started, so its answer means nothing.
    pick_stale: bool,
    look: Option<Look>,
    look_stale: bool,
    timer: Option<Timer>,
    gpu_ms: Option<f32>,
    network: Option<Network>,
    target: Option<Target>,
}

/// A buffer the shaders can read, filled with `bytes`.
fn storage_buffer(device: &wgpu::Device, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    // An empty buffer can't be bound, so keep room for one unused element.
    let contents = if bytes.is_empty() { &[0u8; 16] } else { bytes };
    device.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

/// A texture to draw into.
fn texture(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    samples: u32,
    format: wgpu::TextureFormat,
    extra: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | extra,
        view_formats: &[],
    })
}

/// A handle to a whole texture, which is what drawing needs.
fn view_of(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// What every pipeline shares.
struct PipelineParts<'a> {
    device: &'a wgpu::Device,
    layout: &'a wgpu::PipelineLayout,
    shader: &'a wgpu::ShaderModule,
}

impl PipelineParts<'_> {
    /// Compile one pair of shader functions. `solid` things hide what's behind.
    fn build(
        &self,
        [vertex, fragment]: [&str; 2],
        target: wgpu::ColorTargetState,
        samples: u32,
        solid: bool,
    ) -> wgpu::RenderPipeline {
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(self.layout),
                vertex: wgpu::VertexState {
                    module: self.shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    // See-through links are hidden by nodes but don't hide anything.
                    depth_write_enabled: Some(solid),
                    // Depth is reversed: nearer is greater.
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: solid && samples > 1,
                },
                fragment: Some(wgpu::FragmentState {
                    module: self.shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(target)],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    /// The pipelines for drawing with this many samples per pixel.
    fn drawing(&self, samples: u32) -> Pipelines {
        // Alpha is never written: the picture stays opaque when egui shows it.
        let solid = wgpu::ColorTargetState {
            format: COLOR,
            blend: None,
            write_mask: wgpu::ColorWrites::COLOR,
        };
        let blended = wgpu::ColorTargetState {
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            ..solid.clone()
        };
        let links = |vertex| self.build([vertex, "link_fragment"], blended.clone(), samples, false);
        Pipelines {
            nodes: self.build(["node_vertex", "node_fragment"], solid, samples, true),
            links: links("link_vertex"),
            chosen_links: links("chosen_link_vertex"),
        }
    }
}

impl NetworkRenderer {
    /// GPU features worth asking for if the adapter has them: timing.
    pub const OPTIONAL_FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY;

    /// Prepare everything that doesn't depend on the network: shaders,
    /// pipelines and the picking texture.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self, UnsupportedGpu> {
        let available = device.limits().max_storage_buffers_per_shader_stage;
        if available < 3 {
            return Err(UnsupportedGpu(format!(
                "it needs 3 storage buffers per shader stage and has {available}"
            )));
        }
        let shader = device.create_shader_module(wgpu::include_wgsl!("network.wgsl"));
        let storage = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("network"),
            entries: &[
                entry(0, uniform),
                entry(1, storage),
                entry(2, storage),
                entry(3, storage),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("network"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let parts = PipelineParts {
            device,
            layout: &pipeline_layout,
            shader: &shader,
        };
        let view_buffer = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<ViewUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let pick_size = [PICK_SIZE; 2];
        let none = wgpu::TextureUsages::empty();
        let timer = device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer {
                queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("frame time"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolved: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("frame time"),
                    size: 16,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                readback: Readback::new(device, "frame time", 16),
                ns_per_tick: queue.get_timestamp_period(),
            });
        Ok(Self {
            view: view_buffer("view"),
            pick_view: view_buffer("pick view"),
            plain: parts.drawing(1),
            smooth: parts.drawing(SAMPLES),
            pick_pipeline: parts.build(["node_vertex", "pick_fragment"], PICK.into(), 1, true),
            pick_ids: texture(
                device,
                "pick",
                pick_size,
                1,
                PICK,
                wgpu::TextureUsages::COPY_SRC,
            ),
            pick_depth: view_of(&texture(device, "pick depth", pick_size, 1, DEPTH, none)),
            pick_readback: Readback::new(device, "pick", (PICK_ROW * PICK_SIZE) as u64),
            pick_stale: false,
            look: None,
            look_stale: false,
            timer,
            gpu_ms: None,
            network: None,
            target: None,
            layout,
        })
    }

    /// Tie buffers to the numbered slots the shaders read them from.
    fn bind(
        &self,
        device: &wgpu::Device,
        view: &wgpu::Buffer,
        [positions, styles, links]: [&wgpu::Buffer; 3],
    ) -> wgpu::BindGroup {
        let buffers = [view, positions, styles, links];
        let entries = std::array::from_fn::<_, 4, _>(|i| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: buffers[i].as_entire_binding(),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("network"),
            layout: &self.layout,
            entries: &entries,
        })
    }

    /// Replace the network. Links are drawn in the order given, so put the most
    /// important first: [`Settings::links_shown`] then keeps those.
    ///
    /// Fails if it's too big for the GPU, or a link names a missing node.
    pub fn set_network(
        &mut self,
        device: &wgpu::Device,
        positions: &[[f32; 4]],
        styles: &[NodeStyle],
        links: &[[u32; 2]],
    ) -> Result<(), String> {
        if positions.len() != styles.len() {
            return Err(format!(
                "{} positions but {} styles",
                positions.len(),
                styles.len()
            ));
        }
        let n = positions.len();
        if links.iter().flatten().any(|&node| node as usize >= n) {
            return Err("a link names a node that doesn't exist".into());
        }
        let limits = device.limits();
        let max = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let biggest = size_of_val(positions).max(size_of_val(links)) as u64;
        if biggest > max {
            return Err(format!(
                "the network needs a {} MB buffer and this GPU allows {} MB",
                biggest >> 20,
                max >> 20
            ));
        }
        let positions = storage_buffer(device, "positions", bytemuck::cast_slice(positions));
        let styles = storage_buffer(device, "styles", bytemuck::cast_slice(styles));
        let link_buffer = storage_buffer(device, "links", bytemuck::cast_slice(links));
        let no_links = storage_buffer(device, "chosen links", &[]);
        self.network = Some(Network {
            node_count: n as u32,
            link_count: links.len() as u32,
            chosen_count: 0,
            draw: self.bind(device, &self.view, [&positions, &styles, &link_buffer]),
            pick: self.bind(device, &self.pick_view, [&positions, &styles, &link_buffer]),
            chosen: self.bind(device, &self.view, [&positions, &styles, &no_links]),
            positions,
            styles,
        });
        self.pick_stale = true;
        self.look_stale = true;
        Ok(())
    }

    /// Move the nodes, keeping everything else. There must be one position per
    /// node; otherwise nothing changes.
    pub fn move_nodes(&mut self, queue: &wgpu::Queue, positions: &[[f32; 4]]) {
        if let Some(net) = &self.network
            && positions.len() == net.node_count as usize
        {
            queue.write_buffer(&net.positions, 0, bytemuck::cast_slice(positions));
            self.pick_stale = true;
            self.look_stale = true;
        }
    }

    /// Change how the nodes look, keeping everything else. There must be one
    /// style per node; otherwise nothing changes.
    pub fn restyle_nodes(&mut self, queue: &wgpu::Queue, styles: &[NodeStyle]) {
        if let Some(net) = &self.network
            && styles.len() == net.node_count as usize
        {
            queue.write_buffer(&net.styles, 0, bytemuck::cast_slice(styles));
        }
    }

    /// Links to draw brightly on top, such as the selected node's.
    pub fn set_chosen_links(&mut self, device: &wgpu::Device, links: &[ChosenLink]) {
        let Some(net) = &self.network else { return };
        let valid = |l: &&ChosenLink| l.ends.iter().all(|&n| n < net.node_count);
        // Two entries each, as the shader expects.
        let entries = |l: &ChosenLink| {
            let faded = u32::from(l.faded[0]) | u32::from(l.faded[1]) << 1;
            [l.ends, [u32::from_le_bytes(l.color), faded]]
        };
        let links: Vec<[[u32; 2]; 2]> = links.iter().filter(valid).map(entries).collect();
        let buffer = storage_buffer(device, "chosen links", bytemuck::cast_slice(&links));
        let group = self.bind(device, &self.view, [&net.positions, &net.styles, &buffer]);
        if let Some(net) = &mut self.network {
            net.chosen = group;
            net.chosen_count = links.len() as u32;
        }
    }

    /// Draw a frame and submit it. Returns the picture, and whether it's a new
    /// texture since the last call (the UI must then look it up again).
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        input: &FrameInput,
    ) -> (&wgpu::TextureView, bool) {
        let mut input = *input;
        let max = device.limits().max_texture_dimension_2d;
        input.size = input.size.map(|v| v.clamp(1, max));
        let smooth = input.settings.smooth;
        let remade = !matches!(&self.target, Some(t) if t.size == input.size && t.smooth == smooth);
        // Rust: `take` moves the old target out, so it's dropped if it's remade.
        let target = match self.target.take() {
            Some(t) if !remade => t,
            _ => Self::make_target(device, input.size, smooth),
        };
        let available = self.network.as_ref().map_or(0, |net| net.link_count);
        let shown = available.min(input.settings.links_shown);
        let sampled = shown.min(input.settings.links_sampled);
        let view = ViewUniform {
            link_step: shown as f32 / sampled.max(1) as f32,
            ..ViewUniform::new(&input)
        };
        queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&view));

        let mut encoder = device.create_command_encoder(&Default::default());
        // Time this frame unless an earlier timing is still on its way back.
        let timer = self.timer.as_ref().filter(|t| t.readback.pending.is_none());
        {
            let [r, g, b] = input.settings.background.map(f64::from);
            let (view, resolve_target) = match &target.samples {
                Some(samples) => (samples, Some(&target.color)),
                None => (&target.color, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("network"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        // Once resolved, the samples aren't needed.
                        store: match resolve_target {
                            Some(_) => wgpu::StoreOp::Discard,
                            None => wgpu::StoreOp::Store,
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: &t.queries,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(net) = &self.network {
                let pipelines = if smooth { &self.smooth } else { &self.plain };
                pass.set_bind_group(0, &net.draw, &[]);
                // Nodes first, so links behind them are skipped, not painted over.
                pass.set_pipeline(&pipelines.nodes);
                pass.draw(0..6, 0..net.node_count);
                pass.set_pipeline(&pipelines.links);
                pass.draw(0..6, 0..sampled);
                if net.chosen_count > 0 {
                    pass.set_bind_group(0, &net.chosen, &[]);
                    pass.set_pipeline(&pipelines.chosen_links);
                    pass.draw(0..6, 0..net.chosen_count);
                }
            }
        }
        if let Some(t) = timer {
            encoder.resolve_query_set(&t.queries, 0..2, &t.resolved, 0);
            encoder.copy_buffer_to_buffer(&t.resolved, 0, &t.readback.buffer, 0, 16);
        }
        queue.submit([encoder.finish()]);
        if let Some(t) = self.timer.as_mut().filter(|t| t.readback.pending.is_none()) {
            t.readback.start();
        }
        let target = self.target.insert(target);
        (&target.color, remade)
    }

    /// Make the textures for a view of this size.
    fn make_target(device: &wgpu::Device, size: [u32; 2], smooth: bool) -> Target {
        let none = wgpu::TextureUsages::empty();
        let shown = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let samples = if smooth { SAMPLES } else { 1 };
        let color = texture(device, "network", size, 1, COLOR, shown);
        Target {
            size,
            smooth,
            color: view_of(&color),
            #[cfg(test)]
            texture: color,
            samples: smooth.then(|| {
                view_of(&texture(
                    device,
                    "network samples",
                    size,
                    samples,
                    COLOR,
                    none,
                ))
            }),
            depth: view_of(&texture(
                device,
                "network depth",
                size,
                samples,
                DEPTH,
                none,
            )),
        }
    }

    /// Start finding the node at `at` (pixels from the view's top left). The
    /// answer comes from [`Self::take_pick`]. Does nothing and returns `false`
    /// while an earlier pick is still running.
    pub fn start_pick(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        input: &FrameInput,
        at: [f32; 2],
    ) -> bool {
        if self.network.is_none() {
            return false;
        }
        if self.pick_readback.pending.is_some() {
            return false;
        }
        // Without the enlarged selected node, which could cover others.
        let input = FrameInput {
            selected: None,
            size: input.size.map(|v| v.max(1)),
            ..*input
        };
        let mut view = ViewUniform::new(&input).around(at.into());
        view.marks = 0;
        queue.write_buffer(&self.pick_view, 0, bytemuck::bytes_of(&view));
        let buffer = &self.pick_readback.buffer;
        self.draw_ids(device, queue, &self.pick_ids, &self.pick_depth, buffer);
        self.pick_readback.start();
        self.pick_stale = false;
        true
    }

    /// Draw every node's id into a texture, and copy that to a buffer. Where from is
    /// up to what's in `pick_view`.
    fn draw_ids(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ids: &wgpu::Texture,
        depth: &wgpu::TextureView,
        buffer: &wgpu::Buffer,
    ) {
        let Some(net) = &self.network else { return };
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ids"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_of(ids),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pick_pipeline);
            pass.set_bind_group(0, &net.pick, &[]);
            pass.draw(0..6, 0..net.node_count);
        }
        encoder.copy_texture_to_buffer(
            ids.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes(ids.width())),
                    rows_per_image: None,
                },
            },
            ids.size(),
        );
        queue.submit([encoder.finish()]);
    }

    /// Start finding out which nodes can be seen, and aren't behind others. The answer
    /// comes from [`Self::take_look`]. Does nothing and returns `false` while an
    /// earlier look is still running.
    pub fn start_look(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        input: &FrameInput,
    ) -> bool {
        if self.network.is_none() || self.is_looking() {
            return false;
        }
        // A smaller picture tells as much, and takes less time to go through.
        let longest = input.size[0].max(input.size[1]).max(1);
        let scale = (LOOK_SIZE as f32 / longest as f32).min(1.0);
        let input = FrameInput {
            selected: None,
            size: input
                .size
                .map(|v| ((v as f32 * scale) as u32).clamp(1, LOOK_SIZE)),
            ..*input
        };
        let look = match self.look.take() {
            Some(look) if look.size == input.size => look,
            _ => Look::new(device, input.size),
        };
        let mut view = ViewUniform::new(&input);
        view.marks = 0;
        queue.write_buffer(&self.pick_view, 0, bytemuck::bytes_of(&view));
        self.draw_ids(device, queue, &look.ids, &look.depth, &look.readback.buffer);
        // Rust: `insert` puts it back and lends it out again.
        self.look.insert(look).readback.start();
        self.look_stale = false;
        true
    }

    /// The nodes that were seen, once, with the part of the picture that each takes
    /// up, from 0 to 1. Largest first.
    pub fn take_look(&mut self) -> Option<Vec<(u32, f32)>> {
        let look = self.look.as_mut()?;
        let bytes = look.readback.take()?;
        let nodes = self.network.as_ref()?.node_count;
        (!self.look_stale).then(|| count_ids(&bytes, look.size, nodes))
    }

    /// Whether a look is running, so the app should keep checking.
    pub fn is_looking(&self) -> bool {
        let look = self.look.as_ref();
        look.is_some_and(|l| l.readback.pending.is_some())
    }

    /// The finished pick, once: `Some(None)` means nothing was there. `None`
    /// means there's no answer yet; call again next frame.
    // Rust: nested `Option`s keep "not yet" apart from "nothing", which a TS
    // `undefined | null` would only do by convention.
    pub fn take_pick(&mut self) -> Option<Option<u32>> {
        let bytes = self.pick_readback.take()?;
        (!self.pick_stale).then(|| nearest_id(&bytes))
    }

    /// Whether a pick is running, so the app should keep checking.
    pub fn is_picking(&self) -> bool {
        self.pick_readback.pending.is_some()
    }

    /// Let finished readbacks arrive. Call once per UI frame.
    pub fn update(&mut self, device: &wgpu::Device) {
        // Never blocks. An error means the device is lost, which egui reports.
        let _ = device.poll(wgpu::PollType::Poll);
        if let Some(t) = &mut self.timer
            && let Some(bytes) = t.readback.take()
        {
            let [start, end] = bytemuck::pod_read_unaligned::<[u64; 2]>(&bytes);
            // Some drivers occasionally report nonsense; keep the last good value.
            if end > start {
                self.gpu_ms = Some((end - start) as f32 * t.ns_per_tick / 1.0e6);
            }
        }
    }

    /// GPU time of a recent frame's network pass, once, if this GPU can tell.
    pub fn take_gpu_ms(&mut self) -> Option<f32> {
        self.gpu_ms.take()
    }
}

/// Bytes in a row of 4-byte pixels, padded as copying to a buffer needs.
fn row_bytes(width: u32) -> u32 {
    (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// How much of a picture each node takes up, largest first.
fn count_ids(bytes: &[u8], [width, height]: [u32; 2], nodes: u32) -> Vec<(u32, f32)> {
    let mut counts = vec![0u32; nodes as usize];
    for row in bytes.chunks(row_bytes(width) as usize) {
        for pixel in row[..width as usize * 4].as_chunks().0 {
            // Ids are stored plus one; zero is empty.
            let id = u32::from_ne_bytes(*pixel) as usize;
            if let Some(count) = id.checked_sub(1).and_then(|n| counts.get_mut(n)) {
                *count += 1;
            }
        }
    }
    let mut seen: Vec<(u32, u32)> = (0..nodes).zip(counts).filter(|(_, c)| *c > 0).collect();
    seen.sort_unstable_by_key(|&(node, count)| (std::cmp::Reverse(count), node));
    let all = (width * height) as f32;
    let share = |(node, count)| (node, count as f32 / all);
    seen.into_iter().map(share).collect()
}

/// The id closest to the middle of the picking texture.
fn nearest_id(bytes: &[u8]) -> Option<u32> {
    let reach = PICK_REACH as i32;
    let mut best: Option<(i32, u32)> = None;
    for y in 0..PICK_SIZE {
        for x in 0..PICK_SIZE {
            let i = (y * PICK_ROW + x * 4) as usize;
            let id = u32::from_ne_bytes(bytes[i..i + 4].try_into().expect("four bytes"));
            let (dx, dy) = (x as i32 - reach, y as i32 - reach);
            let d = dx * dx + dy * dy;
            // Ids are stored plus one; zero is empty.
            if id != 0 && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, id - 1));
            }
        }
    }
    best.map(|(_, id)| id)
}

#[cfg(test)]
#[path = "gpu_tests.rs"]
mod gpu_tests;
