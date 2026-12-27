// Nodes are camera-facing quads shaded as spheres. Links are thin quads. Both
// are built here from the storage buffers; there are no vertex buffers.

struct View {
    view_proj: mat4x4<f32>,
    // Scale (xy) and offset (zw) applied after projection. Picking uses it to
    // enlarge the few pixels around the pointer to fill a tiny texture.
    crop: vec4<f32>,
    viewport: vec2<f32>,  // pixels
    focal: f32,           // pixels per unit of size at distance 1
    near: f32,
    distance: f32,        // eye to focus
    node_scale: f32,
    link_width: f32,      // pixels
    link_opacity: f32,
    selected: u32,        // node index, or NONE
    pixel_ratio: f32,
    link_step: f32,       // draw every nth link; 1 draws them all
    marks: u32,           // 1 to draw marked nodes as such, 0 to treat them like any
}

struct Style {
    color: u32,   // RGBA, 8 bits each
    radius: f32,  // world units
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read> positions: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> styles: array<Style>;
@group(0) @binding(3) var<storage, read> links: array<vec2<u32>>;

// Outside the view, so the triangle is dropped.
const NOWHERE = vec4<f32>(2.0, 2.0, 0.0, 1.0);

fn corner(vertex: u32) -> vec2<f32> {
    // Two triangles: 0 1 2, 2 1 3.
    let i = array<u32, 6>(0u, 1u, 2u, 2u, 1u, 3u)[vertex];
    return vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
}

fn cropped(clip: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(clip.xy * view.crop.xy + view.crop.zw * clip.w, clip.zw);
}

// Nodes without any opacity aren't drawn, and neither are their links.
fn is_hidden(node: u32) -> bool {
    return (styles[node].color >> 24u) == 0u;
}

// One of several that are selected together.
fn is_marked(node: u32) -> bool {
    return view.marks == 1u && (styles[node].color >> 24u) == 254u;
}

struct Node {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
    @location(2) @interpolate(flat) id: u32,
}

@vertex
fn node_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) id: u32) -> Node {
    var out: Node;
    out.id = id;
    let style = styles[id];
    out.color = unpack4x8unorm(style.color).rgb;
    out.uv = corner(vertex);
    if is_hidden(id) {
        out.clip = NOWHERE;
        return out;
    }
    let clip = view.view_proj * vec4<f32>(positions[id].xyz, 1.0);
    if clip.w <= view.near {
        out.clip = NOWHERE;
        return out;
    }
    // Never smaller than a pixel or so, or distant nodes would flicker.
    var radius = max(style.radius * view.node_scale * view.focal / clip.w, 0.8);
    if id == view.selected {
        radius = max(radius * 1.25, 7.0 * view.pixel_ratio);
    } else if is_marked(id) {
        // There can be many, so not as large.
        radius = max(radius * 1.25, 4.5 * view.pixel_ratio);
    }
    let offset = out.uv * radius * 2.0 / view.viewport * clip.w;
    var depth = clip.z;
    if id == view.selected {
        // In front of everything, so it can't get lost.
        depth = clip.w;
    } else if is_marked(id) {
        // In front too, but the nearest of them first.
        depth = 0.5 * (clip.w + clip.z);
    }
    out.clip = cropped(vec4<f32>(clip.xy + offset, depth, clip.w));
    return out;
}

@fragment
fn node_fragment(in: Node) -> @location(0) vec4<f32> {
    let d = length(in.uv);
    let edge = fwidth(d);
    if d > 1.0 {
        discard;
    }
    let normal = vec3<f32>(in.uv, sqrt(max(1.0 - d * d, 0.0)));
    let light = 0.55 + 0.5 * max(dot(normal, vec3<f32>(-0.4, 0.55, 0.73)), 0.0);
    var color = in.color * light;
    // A ring, not only a colour, marks the selected node.
    if (in.id == view.selected || is_marked(in.id)) && d > 0.68 {
        color = vec3<f32>(1.0);
    }
    // With multisampling on, alpha becomes coverage and smooths the rim.
    return vec4<f32>(color, clamp((1.0 - d) / max(edge, 1e-4) + 0.5, 0.0, 1.0));
}

@fragment
fn pick_fragment(in: Node) -> @location(0) u32 {
    if length(in.uv) > 1.0 {
        discard;
    }
    return in.id + 1u;
}

struct Link {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) opacity: f32,
}

fn link_corner(vertex: u32, ends: vec2<u32>, width: f32) -> Link {
    var out: Link;
    var a = view.view_proj * vec4<f32>(positions[ends.x].xyz, 1.0);
    var b = view.view_proj * vec4<f32>(positions[ends.y].xyz, 1.0);
    if (a.w <= view.near && b.w <= view.near) || is_hidden(ends.x) || is_hidden(ends.y) {
        out.clip = NOWHERE;
        return out;
    }
    // Cut off the part behind the eye, which would project to the wrong side.
    let color_a = unpack4x8unorm(styles[ends.x].color).rgb;
    let color_b = unpack4x8unorm(styles[ends.y].color).rgb;
    var from_color = color_a;
    var to_color = color_b;
    if a.w < view.near {
        let t = (view.near - a.w) / (b.w - a.w);
        a = mix(a, b, t);
        from_color = mix(color_a, color_b, t);
    } else if b.w < view.near {
        let t = (view.near - b.w) / (a.w - b.w);
        b = mix(b, a, t);
        to_color = mix(color_b, color_a, t);
    }
    let along = (b.xy / b.w - a.xy / a.w) * view.viewport;
    let size = length(along);
    if size < 1e-4 {
        out.clip = NOWHERE;
        return out;
    }
    let side = vec2<f32>(-along.y, along.x) / size;
    let c = corner(vertex);
    let at_b = c.x > 0.0;
    let end = select(a, b, at_b);
    let offset = side * c.y * width / view.viewport * end.w;
    out.clip = vec4<f32>(end.xy + offset, end.zw);
    out.color = select(from_color, to_color, at_b);
    // Links behind the focus fade, which gives some sense of depth.
    out.opacity = clamp(view.distance / end.w, 0.25, 1.0);
    return out;
}

@vertex
fn link_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) id: u32) -> Link {
    let link = u32(f32(id) * view.link_step);
    var out = link_corner(vertex, links[link], view.link_width);
    out.opacity *= view.link_opacity;
    return out;
}

// Links of what's selected: wider and in front of everything but that.
// Each takes two entries: its ends, then its colour and which ends are faded.
// Without a colour they're solid and near white.
@vertex
fn chosen_link_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) id: u32) -> Link {
    let width = max(view.link_width, 1.5 * view.pixel_ratio);
    var out = link_corner(vertex, links[id * 2u], width);
    let look = links[id * 2u + 1u];
    let color = unpack4x8unorm(look.x);
    if color.a > 0.0 {
        out.color = color.rgb;
        out.opacity = color.a;
    } else {
        out.color = mix(out.color, vec3<f32>(1.0), 0.6);
        out.opacity = max(out.opacity, 0.7);
    }
    // Bit 0 is for the first end, bit 1 for the second.
    let end = select(0u, 1u, corner(vertex).x > 0.0);
    if ((look.y >> end) & 1u) == 1u {
        out.opacity *= 0.06;
    }
    // Just behind selected nodes. Others are only this near when they're almost in the eye.
    out.clip.z = out.clip.w * 0.499;
    return out;
}

@fragment
fn link_fragment(in: Link) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, in.opacity);
}
