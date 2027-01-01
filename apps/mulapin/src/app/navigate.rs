//! Where the camera looks. It always orbits and zooms around something: the
//! selected nodes or folder, or the center of the network when nothing is selected.

use da_analysis::alike::Alike;
use eframe::egui;
use glam::Vec3;

use super::App;
use super::inspector::Free;
use crate::dataset::Dataset;

/// With more connections than this, the farthest few may fall outside the view.
const ALL_IN_VIEW: usize = 20;
/// A node on its own is shown this many times its own size away.
const ALONE: f32 = 40.0;
/// Even with everyone close by, this many times its own size is in view around a
/// node, so it doesn't fill the picture.
const ROOM: f32 = 10.0;
/// Room around a folder, to see some of what it's linked to.
const FOLDER_ROOM: f32 = 1.35;
/// The same around several nodes.
const SEVERAL_ROOM: f32 = 1.15;
/// Room left around the whole network.
const MARGIN: f32 = 1.12;
/// The eye is at least this far from a whole network, even a single node.
const SMALLEST: f32 = 5.0;
/// The eye stays this many times a selected node's radius away from its center.
const CLOSEST: f32 = 4.0;

impl App {
    /// What the camera should orbit.
    fn anchor(&self) -> Option<Vec3> {
        let d = self.dataset.as_ref()?;
        let folder = self.container.as_ref().and_then(|c| d.ball(c.folder));
        let around = folder.map_or(d.center, |(center, _)| center);
        let around = self.middle().map_or(around, |(center, _)| center);
        Some(self.selected.map_or(around, |node| d.place(node)))
    }

    /// Bring the whole network into view. Apart from opening something, this only happens
    /// when it's asked for.
    pub(super) fn fit(&mut self) {
        let Some(d) = &self.dataset else { return };
        let mut camera = self.camera;
        // Only what the inspector leaves free.
        let aspect = self.aspect * self.free.share;
        camera.focus = d.center;
        let nodes = d.shown_places();
        let share = d.nearly_all();
        let nodes = camera.distance_to_see(d.center, nodes, share, aspect);
        // The axes have to fit as well, with their titles.
        let axes = d.axis_ends().into_iter();
        let axes = camera.distance_to_see(d.center, axes, 1.0, aspect);
        let distance = nodes.unwrap_or(0.0).max(axes.unwrap_or(0.0));
        camera.distance = distance.max(SMALLEST) * MARGIN;
        self.glide = Some((camera.focus, camera.distance));
    }

    /// Bring what's selected into view. For a node, that's with its connections.
    pub(super) fn fit_selection(&mut self) {
        let Some(d) = &self.dataset else { return };
        let mut camera = self.camera;
        let aspect = self.aspect * self.free.share;
        if let Some(node) = self.selected {
            let radius = reach(d, node, self.settings.node_scale, &self.matching.alike);
            camera.frame(d.place(node), radius, aspect);
        } else if let Some((center, radius)) =
            self.container.as_ref().and_then(|c| d.ball(c.folder))
        {
            camera.frame(center, radius * FOLDER_ROOM, aspect);
        } else if let Some((center, radius)) = self.middle() {
            let sizes = self.several.nodes.iter().map(|&n| d.radii[n as usize]);
            let size = sizes.fold(0.0, f32::max) * self.settings.node_scale;
            let radius = (radius * SEVERAL_ROOM + size).max(size * ROOM);
            camera.frame(center, radius, aspect);
        } else {
            return;
        }
        self.glide = Some((camera.focus, camera.distance));
        self.following = false;
    }

    /// Like [`Self::fit`], but at once, and keep it up while what was opened gets its first
    /// arrangement.
    pub(super) fn jump_to_fit(&mut self) {
        self.following = true;
        self.fit();
        if let Some((focus, distance)) = self.glide.take() {
            self.camera.focus = focus;
            self.camera.distance = distance;
        }
    }

    /// Once what was opened has settled, and someone does something, leave the view and the
    /// node graph as large as they are.
    pub(super) fn stop_following(&mut self, ctx: &egui::Context) {
        let has_settled = self.layout.is_none() && self.moving.is_none() && !self.linking.is_busy();
        let is_used = ctx.input(|i| {
            let is_key = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. });
            i.pointer.any_pressed()
                || i.smooth_scroll_delta() != egui::Vec2::ZERO
                || i.zoom_delta() != 1.0
                || i.events.iter().any(is_key)
        });
        if has_settled && is_used {
            self.following = false;
            self.tools.stop_following();
        }
    }

    /// Glide to what's selected now, or back to the center of the network. Only sideways, so
    /// nothing gets larger or smaller.
    pub(super) fn look_at_selection(&mut self) {
        if self.is_flying() {
            // Whoever flies decides where to look.
            return;
        }
        if let Some(anchor) = self.anchor() {
            // Turn around something that's as deep in the picture from now on, which looks
            // the same.
            let depth = (anchor - self.camera.eye()).dot(self.camera.forward());
            if depth > self.closest() {
                self.camera.reach_to(depth);
            }
            self.glide = Some((anchor, self.camera.distance));
            self.following = false;
        }
    }

    /// Select a node and look at it.
    pub(super) fn go_to(&mut self, node: u32) {
        self.select(Some(node));
        self.show_inspector();
        self.look_at_selection();
    }

    /// Select nothing and look at the whole network's center.
    pub(super) fn clear_selection(&mut self) {
        if self.has_selection() {
            self.select(None);
            self.look_at_selection();
        }
    }

    /// Move a gliding camera a bit farther. Returns whether it's still going.
    pub(super) fn step_glide(&mut self, dt: f32) -> bool {
        if let Some((focus, distance)) = self.glide
            && self.camera.approach(focus, distance, dt)
        {
            self.glide = None;
        }
        if let Some((yaw, pitch)) = self.turn
            && self.camera.turn(yaw, pitch, dt)
        {
            self.turn = None;
        }
        self.holds_still &= self.glide.is_none() && !self.is_flying();
        // What's aimed at while flying is right in the middle.
        let aside = if self.is_flying() {
            0.0
        } else if self.holds_still {
            self.camera.aside
        } else {
            self.free.aside
        };
        let is_aside = self.camera.slide(aside, dt);
        self.glide.is_some() || self.turn.is_some() || !is_aside
    }

    /// Keep what's selected in the middle of what the inspector leaves free. Returns whether
    /// that changed.
    pub(super) fn make_room(&mut self, rect: egui::Rect, inspector: Option<egui::Rect>) -> bool {
        let free = inspector.map_or(Free::default(), |inspector| Free::beside(inspector, rect));
        if self.free == free {
            return false;
        }
        self.free = free;
        if self.following {
            self.fit();
        }
        true
    }

    /// Slide the view sideways by hand. What it orbits comes back to the middle
    /// with F, or on the next selection.
    pub(super) fn pan(&mut self, drag: glam::Vec2, view_height: f32) {
        let before = self.camera.focus;
        self.camera.pan(drag, view_height);
        // A glide under way ends up as much to the side.
        if let Some((focus, _)) = &mut self.glide {
            *focus += self.camera.focus - before;
        }
        self.following = false;
    }

    /// How close the eye may get to what's selected.
    fn closest(&self) -> f32 {
        match (self.selected, &self.dataset) {
            (Some(n), Some(d)) => d.radii[n as usize] * self.settings.node_scale * CLOSEST,
            _ => 0.0,
        }
    }

    /// Zoom by hand, without going inside a selected node.
    pub(super) fn zoom(&mut self, factor: f32) {
        if factor == 1.0 {
            return;
        }
        let closest = self.closest();
        // Whatever the glide was heading for is zoomed too, so scrolling while
        // it moves has the same effect as afterward.
        if let Some((_, distance)) = &mut self.glide {
            *distance = (*distance / factor).max(closest);
        }
        self.camera.zoom(factor);
        self.camera.distance = self.camera.distance.max(closest);
        self.following = false;
    }

    /// Give the nodes new places and keep looking at the same thing.
    pub(super) fn move_nodes(&mut self, places: Vec<[f32; 4]>) {
        let before = self.anchor();
        self.moving = None;
        let Some(d) = &mut self.dataset else { return };
        d.move_to(places);
        self.renderer.move_nodes(&self.gpu.queue, &d.positions);
        self.nodes_moved = true;
        self.stale = true;
        self.picked_at = None;
        if self.following {
            if self.glide.is_some() {
                self.fit();
            } else {
                self.jump_to_fit();
            }
        } else if let (Some(before), Some(after)) = (before, self.anchor()) {
            self.camera.focus += after - before;
            if let Some((focus, _)) = &mut self.glide {
                *focus += after - before;
            }
        }
    }
}

/// The radius around a node that holds its direct connections and matches. For busy nodes,
/// only the nearest nine in ten: a single distant one would shrink the rest.
fn reach(dataset: &Dataset, node: u32, node_scale: f32, alike: &[Alike]) -> f32 {
    let center = dataset.place(node);
    let size = |n: u32| dataset.radii[n as usize] * node_scale;
    let g = &dataset.network.graph;
    let ids = g.outgoing(node).iter().chain(g.incoming(node));
    let mut others: Vec<u32> = ids
        .flat_map(|&id| g.links()[id as usize])
        .chain(alike.iter().map(|a| a.node))
        // Hidden nodes aren't anywhere.
        .filter(|&n| n != node && dataset.is_shown(n))
        .collect();
    // Links can go both ways, or be repeated.
    others.sort_unstable();
    others.dedup();
    let mut distances: Vec<f32> = others
        .iter()
        .map(|&n| center.distance(dataset.place(n)) + size(n))
        .collect();
    distances.sort_unstable_by(f32::total_cmp);
    let kept = match distances.len() {
        n if n <= ALL_IN_VIEW => n,
        n => n * 9 / 10,
    };
    let farthest = distances[..kept].last().copied();
    farthest
        .unwrap_or(size(node) * ALONE)
        .max(size(node) * ROOM)
}

#[cfg(test)]
mod tests {
    use da_core::{Graph, Network};

    use super::*;

    /// Node 0 at the origin, linked to nodes at these distances along x.
    fn star(distances: &[f32]) -> Dataset {
        let n = distances.len() as u32 + 1;
        // Every link twice, once each way, and one from the center to itself.
        let mut links: Vec<[u32; 2]> = (1..n).flat_map(|i| [[0, i], [i, 0]]).collect();
        links.push([0, 0]);
        let network = Network::new(
            Graph::new(n, links.clone()).unwrap(),
            (0..n).map(|i| i.to_string()).collect(),
            vec![1.0; links.len()],
            vec![],
        )
        .unwrap();
        let mut places = vec![[0.0; 4]];
        places.extend(distances.iter().map(|&x| [x, 0.0, 0.0, 0.0]));
        Dataset::new("star".into(), network, places)
    }

    #[test]
    fn a_few_connections_all_fit() {
        let r = reach(&star(&[10.0, 500.0, 20.0]), 0, 1.0, &[]);
        assert!((500.0..502.0).contains(&r), "{r}");
    }

    #[test]
    fn matches_count_as_connections_unless_hidden() {
        let mut d = star(&[10.0, 500.0]);
        let network = Network::new(
            Graph::new(3, vec![]).unwrap(),
            d.network.names.clone(),
            vec![],
            vec![],
        );
        d.network = network.unwrap().into();
        let alike = [1, 2].map(|node| Alike {
            node,
            score: 1.0,
            field: 0,
        });
        assert!((500.0..502.0).contains(&reach(&d, 0, 1.0, &alike)));
        d.hidden[2] = true;
        assert!((10.0..12.0).contains(&reach(&d, 0, 1.0, &alike)));
    }

    #[test]
    fn close_connections_leave_room_around_the_node() {
        let d = star(&[0.01, 0.02]);
        assert_eq!(reach(&d, 0, 1.0, &[]), d.radii[0] * ROOM);
    }

    #[test]
    fn a_hub_ignores_its_farthest_connections() {
        let mut distances = vec![10.0; 95];
        distances.extend([5_000.0; 5]);
        let r = reach(&star(&distances), 0, 1.0, &[]);
        assert!((10.0..13.0).contains(&r), "{r}");
    }

    #[test]
    fn a_node_without_connections_is_shown_close() {
        let d = star(&[]);
        assert_eq!(reach(&d, 0, 1.0, &[]), d.radii[0] * ALONE);
        assert_eq!(reach(&d, 0, 2.0, &[]), d.radii[0] * 2.0 * ALONE);
    }
}
