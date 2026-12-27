//! Tests that draw on a real (or software) GPU and look at the pixels.
//!
//! Without a GPU they pass without checking anything, and say so. CI sets
//! `DA_REQUIRE_GPU=1` on Linux, where a software GPU is installed, to rule that out.

use std::sync::LazyLock;

use da_core::generate::Planted;
use glam::Vec3;

use super::*;

const SIZE: [u32; 2] = [320, 200];
const RED: NodeStyle = NodeStyle {
    color: [255, 0, 0, 255],
    radius: 5.0,
};
const BLUE: NodeStyle = NodeStyle {
    color: [0, 0, 255, 255],
    radius: 5.0,
};

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: NetworkRenderer,
}

fn gpu() -> Option<Gpu> {
    // One for all tests, as in the app. Some Vulkan loaders crash when threads
    // create and destroy instances while others use theirs.
    // Rust: `LazyLock` runs this once, on first use, whichever thread gets there.
    static INSTANCE: LazyLock<wgpu::Instance> = LazyLock::new(|| {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())
    });
    let connect = async {
        let adapter = INSTANCE.request_adapter(&Default::default()).await.ok()?;
        let features = adapter.features() & NetworkRenderer::OPTIONAL_FEATURES;
        adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: features,
                ..Default::default()
            })
            .await
            .ok()
    };
    let Some((device, queue)) = pollster::block_on(connect) else {
        assert!(std::env::var_os("DA_REQUIRE_GPU").is_none(), "no GPU found");
        eprintln!("SKIPPED: no GPU found");
        return None;
    };
    let renderer = NetworkRenderer::new(&device, &queue).unwrap();
    Some(Gpu {
        device,
        queue,
        renderer,
    })
}

/// Looking down −z from 100 away, so x is right and y is up on screen.
fn input() -> FrameInput {
    FrameInput {
        camera: OrbitCamera {
            focus: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            distance: 100.0,
            aside: 0.0,
        },
        size: SIZE,
        pixel_ratio: 1.0,
        settings: Settings {
            background: [0.0; 3],
            link_opacity: 1.0,
            ..Default::default()
        },
        selected: None,
    }
}

impl Gpu {
    fn load(&mut self, positions: &[[f32; 4]], styles: &[NodeStyle], links: &[[u32; 2]]) {
        self.renderer
            .set_network(&self.device, positions, styles, links)
            .unwrap();
    }

    fn draw(&mut self, input: &FrameInput) -> Vec<[u8; 4]> {
        self.renderer.draw(&self.device, &self.queue, input);
        let [w, h] = input.size;
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let mut copy = Readback::new(&self.device, "shot", (row * h) as u64);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let texture = &self.renderer.target.as_ref().unwrap().texture;
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &copy.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        copy.start();
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let bytes = copy.take().unwrap();
        bytes
            .chunks(row as usize)
            .flat_map(|r| r[..w as usize * 4].chunks(4))
            .map(|p| p.try_into().unwrap())
            .collect()
    }

    fn pick(&mut self, input: &FrameInput, at: [f32; 2]) -> Option<u32> {
        assert!(
            self.renderer
                .start_pick(&self.device, &self.queue, input, at)
        );
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        self.renderer.take_pick().expect("finished")
    }
}

fn at(pixels: &[[u8; 4]], x: u32, y: u32) -> [u8; 4] {
    pixels[(y * SIZE[0] + x) as usize]
}

/// Where a point in the z = 0 plane lands, in pixels.
fn on_screen(input: &FrameInput, x: f32, y: f32) -> [f32; 2] {
    let px = input.camera.focal(SIZE[1] as f32) / input.camera.distance;
    [SIZE[0] as f32 / 2.0 + x * px, SIZE[1] as f32 / 2.0 - y * px]
}

#[test]
fn draws_nodes_where_they_are() {
    let Some(mut g) = gpu() else { return };
    g.load(
        &[[-20.0, 0.0, 0.0, 0.0], [0.0, 20.0, 0.0, 0.0]],
        &[RED, BLUE],
        &[],
    );
    for smooth in [false, true] {
        let mut i = input();
        i.settings.smooth = smooth;
        let p = g.draw(&i);
        let [x, y] = on_screen(&i, -20.0, 0.0);
        let [r, _, b, a] = at(&p, x as u32, y as u32);
        assert!(r > 100 && b == 0, "red, left: {r} {b}");
        assert_eq!(a, 255, "the picture is opaque");
        let [x, y] = on_screen(&i, 0.0, 20.0);
        let [r, _, b, _] = at(&p, x as u32, y as u32);
        assert!(b > 100 && r == 0, "blue, above: {r} {b}");
        assert_eq!(at(&p, 160, 100), [0, 0, 0, 255], "nothing in the middle");
    }
}

#[test]
fn nodes_can_move_and_change_colour() {
    let Some(mut g) = gpu() else { return };
    g.load(&[[-20.0, 0.0, 0.0, 0.0]], &[RED], &[]);
    g.renderer.move_nodes(&g.queue, &[[0.0; 4]]);
    g.renderer.restyle_nodes(&g.queue, &[BLUE]);
    // The wrong number of nodes is ignored.
    g.renderer.move_nodes(&g.queue, &[[50.0; 4]; 2]);
    let [r, _, b, _] = at(&g.draw(&input()), 160, 100);
    assert!(b > 100 && r == 0, "{r} {b}");
    assert_eq!(g.pick(&input(), [160.0, 100.0]), Some(0));
}

#[test]
fn nodes_without_opacity_are_hidden_with_their_links() {
    let Some(mut g) = gpu() else { return };
    let ends = [[-20.0, 0.0, 0.0, 0.0], [20.0, 0.0, 0.0, 0.0]];
    let see_through = NodeStyle {
        color: [255, 0, 0, 0],
        ..RED
    };
    let middle = |g: &mut Gpu| at(&g.draw(&input()), 160, 100);
    g.load(&ends, &[RED, RED], &[[0, 1]]);
    let with_link = middle(&mut g);
    g.load(&ends, &[RED, see_through], &[[0, 1]]);
    assert_ne!(middle(&mut g), with_link);
    g.load(&[[0.0; 4]], &[see_through], &[]);
    assert_eq!(g.pick(&input(), [160.0, 100.0]), None);
}

#[test]
fn nearer_nodes_hide_farther_ones() {
    let Some(mut g) = gpu() else { return };
    // The far one is drawn last, so only the depth test can hide it.
    g.load(
        &[[0.0, 0.0, 10.0, 0.0], [0.0, 0.0, -10.0, 0.0]],
        &[RED, BLUE],
        &[],
    );
    let [r, _, b, _] = at(&g.draw(&input()), 160, 100);
    assert!(r > 100 && b == 0);
    assert_eq!(g.pick(&input(), [160.0, 100.0]), Some(0));
}

#[test]
fn draws_only_the_first_links() {
    let Some(mut g) = gpu() else { return };
    let small = |s: NodeStyle| NodeStyle { radius: 0.5, ..s };
    let nodes = [
        [-20.0, 15.0, 0.0, 0.0],
        [20.0, 15.0, 0.0, 0.0],
        [-20.0, -15.0, 0.0, 0.0],
        [20.0, -15.0, 0.0, 0.0],
    ];
    g.load(&nodes, &[small(RED); 4], &[[0, 1], [2, 3]]);
    let mut i = input();
    i.settings.link_width = 3.0;
    let red_at = |p: &[[u8; 4]], y: f32| {
        let [x, y] = on_screen(&input(), 0.0, y);
        at(p, x as u32, y as u32)[0] > 100
    };
    let p = g.draw(&i);
    assert!(red_at(&p, 15.0) && red_at(&p, -15.0), "both links");
    i.settings.links_shown = 1;
    let p = g.draw(&i);
    assert!(red_at(&p, 15.0) && !red_at(&p, -15.0), "only the first");
}

#[test]
fn samples_links_evenly() {
    let Some(mut g) = gpu() else { return };
    let small = NodeStyle { radius: 0.5, ..RED };
    // Four links, one above the other.
    let heights = [24.0, 8.0, -8.0, -24.0];
    let nodes = heights
        .map(|y| [[-20.0, y, 0.0, 0.0], [20.0, y, 0.0, 0.0]])
        .concat();
    g.load(&nodes, &[small; 8], &[[0, 1], [2, 3], [4, 5], [6, 7]]);
    let mut i = input();
    i.settings.link_width = 3.0;
    i.settings.links_sampled = 2;
    let p = g.draw(&i);
    let drawn = heights.map(|y| {
        let [x, y] = on_screen(&i, 0.0, y);
        at(&p, x as u32, y as u32)[0] > 100
    });
    assert_eq!(drawn, [true, false, true, false]);
}

#[test]
fn links_passing_behind_the_eye_dont_wrap_round() {
    let Some(mut g) = gpu() else { return };
    // From straight ahead to behind the eye (at z = 100), up and to the right.
    // Without clipping, the far end projects to the lower left.
    g.load(
        &[[0.0; 4], [40.0, 40.0, 200.0, 0.0]],
        &[RED, RED],
        &[[0, 1]],
    );
    let mut i = input();
    i.settings.link_width = 3.0;
    let p = g.draw(&i);
    let lit = |x: std::ops::Range<u32>, y: std::ops::Range<u32>| {
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .any(|(x, y)| at(&p, x, y)[0] > 50)
    };
    assert!(lit(200..320, 0..70), "reaches the upper right");
    assert!(!lit(0..130, 130..200), "nothing in the lower left");
}

#[test]
fn picks_the_node_under_the_pointer() {
    let Some(mut g) = gpu() else { return };
    let nodes = [
        [-20.0, 0.0, 0.0, 0.0],
        [25.0, 14.0, 0.0, 0.0],
        [25.0, -14.0, 0.0, 0.0],
    ];
    g.load(&nodes, &[RED; 3], &[]);
    let i = input();
    for (id, n) in nodes.iter().enumerate() {
        assert_eq!(g.pick(&i, on_screen(&i, n[0], n[1])), Some(id as u32));
    }
    assert_eq!(g.pick(&i, [160.0, 100.0]), None);
    // Just off the rim still counts, for small nodes; farther doesn't.
    let [x, y] = on_screen(&i, -20.0, 0.0);
    let radius = 5.0 * i.camera.focal(200.0) / 100.0;
    assert_eq!(g.pick(&i, [x - radius - 4.0, y]), Some(0));
    assert_eq!(g.pick(&i, [x - radius - 12.0, y]), None);
}

#[test]
fn the_selected_node_gets_a_ring() {
    let Some(mut g) = gpu() else { return };
    g.load(&[[0.0; 4]], &[RED], &[]);
    let white = |p: &[[u8; 4]]| p.iter().filter(|p| p[..3].iter().all(|&c| c > 200)).count();
    let mut i = input();
    assert_eq!(white(&g.draw(&i)), 0);
    i.selected = Some(0);
    assert!(white(&g.draw(&i)) > 50);
}

#[test]
fn marked_nodes_get_a_ring_and_show_through_but_cover_nothing() {
    let Some(mut g) = gpu() else { return };
    let [r, gr, b, _] = RED.color;
    let marked = NodeStyle {
        color: [r, gr, b, MARKED],
        ..RED
    };
    let cover = NodeStyle {
        radius: 15.0,
        ..BLUE
    };
    let nodes = [[0.0; 4], [0.0, 0.0, 30.0, 0.0]];
    g.load(&nodes, &[marked, cover], &[]);
    let i = input();
    let p = g.draw(&i);
    let [r, _, b, _] = at(&p, 160, 100);
    assert!(r > 100 && b == 0, "in front: {r} {b}");
    let white = p.iter().filter(|p| p[..3].iter().all(|&c| c > 200));
    assert!(white.count() > 50);
    // What's under the pointer doesn't depend on what's selected.
    assert_eq!(g.pick(&i, [160.0, 100.0]), Some(1));
}

fn plain(ends: [u32; 2]) -> ChosenLink {
    ChosenLink {
        ends,
        color: [0; 4],
        faded: [false; 2],
    }
}

#[test]
fn the_selection_shows_through_nearer_nodes() {
    let Some(mut g) = gpu() else { return };
    let cover = NodeStyle {
        radius: 15.0,
        ..BLUE
    };
    let nodes = [[0.0; 4], [15.0, 0.0, 0.0, 0.0], [0.0, 0.0, 30.0, 0.0]];
    g.load(&nodes, &[RED, RED, cover], &[]);
    let mut i = input();
    let [r, _, b, _] = at(&g.draw(&i), 160, 100);
    assert!(b > 100 && r == 0, "covered: {r} {b}");
    i.selected = Some(0);
    g.renderer.set_chosen_links(&g.device, &[plain([0, 1])]);
    let p = g.draw(&i);
    let [r, _, b, _] = at(&p, 160, 100);
    assert!(r > 100 && b == 0, "node: {r} {b}");
    let [x, _] = on_screen(&i, 8.0, 0.0);
    assert!((98..=101).any(|y| at(&p, x as u32, y)[0] > 100), "link");
}

#[test]
fn chosen_links_show_even_when_links_are_hidden() {
    let Some(mut g) = gpu() else { return };
    let small = NodeStyle { radius: 0.5, ..RED };
    g.load(
        &[[-20.0, 0.0, 0.0, 0.0], [20.0, 0.0, 0.0, 0.0]],
        &[small; 2],
        &[[0, 1]],
    );
    let mut i = input();
    i.settings.links_shown = 0;
    assert_eq!(at(&g.draw(&i), 160, 100)[0], 0);
    let links = [plain([0, 1]), plain([0, 99])];
    g.renderer.set_chosen_links(&g.device, &links);
    let p = g.draw(&i);
    assert!((98..=101).any(|y| at(&p, 160, y)[0] > 100));
}

#[test]
fn chosen_links_can_have_their_own_colour() {
    let Some(mut g) = gpu() else { return };
    let small = NodeStyle { radius: 0.5, ..RED };
    let nodes = [
        [-20.0, 0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0, 0.0],
        [-20.0, 10.0, 0.0, 0.0],
        [20.0, 10.0, 0.0, 0.0],
    ];
    g.load(&nodes, &[small; 4], &[]);
    let green = |ends| ChosenLink {
        ends,
        color: [0, 255, 0, 255],
        faded: [false; 2],
    };
    // The second is the one to look at, so entries can't be mixed up.
    let links = [plain([2, 3]), green([0, 1])];
    g.renderer.set_chosen_links(&g.device, &links);
    let p = g.draw(&input());
    let is_green = |[r, g, b, _]: [u8; 4]| g > 100 && r < 60 && b < 60;
    assert!((98..=101).any(|y| is_green(at(&p, 160, y))));
}

#[test]
fn chosen_links_fade_towards_faded_nodes() {
    let Some(mut g) = gpu() else { return };
    let small = NodeStyle { radius: 0.5, ..RED };
    g.load(
        &[[-20.0, 0.0, 0.0, 0.0], [20.0, 0.0, 0.0, 0.0]],
        &[small; 2],
        &[],
    );
    // How green the link is near its first and near its second end.
    let mut look = |faded| {
        let color = [0, 255, 0, 255];
        let ends = [0, 1];
        let link = ChosenLink { ends, color, faded };
        g.renderer.set_chosen_links(&g.device, &[link]);
        let i = input();
        let p = g.draw(&i);
        [-17.0, 17.0].map(|x| {
            let [x, _] = on_screen(&i, x, 0.0);
            let greens = (98..=101).map(|y| at(&p, x as u32, y)[1]);
            greens.max().unwrap()
        })
    };
    let [first, second] = look([false, false]);
    assert!(first > 150 && second > 150, "{first} {second}");
    let [first, second] = look([false, true]);
    assert!(first > 110 && second < 80, "{first} {second}");
    let [first, second] = look([true, false]);
    assert!(first < 80 && second > 110, "{first} {second}");
    let [first, second] = look([true, true]);
    assert!(first < 40 && second < 40, "{first} {second}");
}

#[test]
fn refuses_bad_networks_and_draws_empty_ones() {
    let Some(mut g) = gpu() else { return };
    let r = &mut g.renderer;
    assert!(r.set_network(&g.device, &[[0.0; 4]], &[], &[]).is_err());
    assert!(
        r.set_network(&g.device, &[[0.0; 4]], &[RED], &[[0, 1]])
            .is_err()
    );
    g.draw(&input());
    g.load(&[], &[], &[]);
    g.draw(&input());
    assert_eq!(g.pick(&input(), [10.0, 10.0]), None);
    let tiny = FrameInput {
        size: [0, 0],
        ..input()
    };
    g.renderer.draw(&g.device, &g.queue, &tiny);
}

#[test]
fn sees_only_nodes_that_nothing_covers() {
    let Some(mut g) = gpu() else { return };
    let nodes = [
        [-20.0, 0.0, 0.0, 0.0],
        // Right behind the first, and smaller on screen.
        [-22.0, 0.0, -10.0, 0.0],
        [20.0, 0.0, 0.0, 0.0],
        // Nowhere near the view.
        [900.0, 0.0, 0.0, 0.0],
        // Hidden by having no opacity.
        [0.0, 15.0, 0.0, 0.0],
    ];
    let mut styles = [RED; 5];
    styles[1].radius = 1.0;
    styles[2].radius = 2.0;
    styles[4].color[3] = 0;
    g.load(&nodes, &styles, &[]);
    let mut look = |input: &FrameInput| {
        assert!(g.renderer.start_look(&g.device, &g.queue, input));
        assert!(g.renderer.is_looking());
        g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        g.renderer.take_look().expect("finished")
    };
    // A selected node is drawn in front, but doesn't cover others here.
    let selected = FrameInput {
        selected: Some(2),
        ..input()
    };
    let seen = look(&selected);
    assert_eq!(seen.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 2]);
    // Shares are of the whole picture, so they don't change with its size.
    let large = FrameInput {
        size: SIZE.map(|v| v * 10),
        ..input()
    };
    let scaled = look(&large);
    assert_eq!(scaled.len(), 2);
    for (a, b) in seen.iter().zip(&scaled) {
        assert!((a.1 / b.1 - 1.0).abs() < 0.15, "{a:?} {b:?}");
    }
}

#[test]
fn a_new_network_cancels_the_running_pick() {
    let Some(mut g) = gpu() else { return };
    g.load(&[[0.0; 4]], &[RED], &[]);
    assert!(
        g.renderer
            .start_pick(&g.device, &g.queue, &input(), [160.0, 100.0])
    );
    g.load(&[], &[], &[]);
    g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert_eq!(g.renderer.take_pick(), None);
    assert!(!g.renderer.is_picking());
}

#[test]
fn draws_the_full_size_network() {
    let Some(mut g) = gpu() else { return };
    let net = Planted::default().generate().unwrap();
    let style = NodeStyle {
        radius: 0.4,
        ..BLUE
    };
    g.load(
        &net.positions,
        &vec![style; net.positions.len()],
        net.graph.links(),
    );
    let mut i = input();
    i.camera.frame(Vec3::ZERO, 130.0, 1.6);
    i.settings.link_opacity = 0.05;
    let lit = g.draw(&i).iter().filter(|p| p[2] > 30).count();
    assert!(lit > 5_000, "{lit} pixels lit");
}
