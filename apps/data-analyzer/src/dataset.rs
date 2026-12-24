//! Makes a network ready to draw, on its own thread so the window never freezes.

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use da_core::generate::{Planted, PlantedNetwork};
use da_render::NodeStyle;
use eframe::egui;
use glam::Vec3;

/// The biggest communities get a colour each; the rest share grey. More colours
/// than this can't be told apart reliably.
pub const COLORS: [[u8; 3]; 8] = [
    [0x33, 0x8c, 0xed],
    [0xe7, 0x66, 0x24],
    [0x00, 0xa8, 0x88],
    [0xd2, 0x8e, 0x05],
    [0xe2, 0x4d, 0x8b],
    [0x0a, 0xac, 0x23],
    [0x98, 0x87, 0xef],
    [0xeb, 0x62, 0x63],
];
const OTHER: [u8; 3] = [0x8a, 0x8d, 0x93];

/// A network with everything needed to show it.
pub struct Dataset {
    pub network: PlantedNetwork,
    pub styles: Vec<NodeStyle>,
    /// Links strongest first, so drawing only the first ones keeps those.
    pub draw_links: Vec<[u32; 2]>,
    /// The nodes' average place, and a radius around it that holds nearly all.
    pub centre: Vec3,
    pub radius: f32,
    pub build_ms: f32,
}

impl Dataset {
    /// Generate the network, then work out sizes, colours and drawing order.
    fn build(planted: &Planted) -> Result<Self, String> {
        let start = Instant::now();
        let network = planted.generate()?;
        let styles = (0..network.graph.node_count())
            .map(|n| {
                let links = network.graph.outgoing(n).len() + network.graph.incoming(n).len();
                let [r, g, b] = color_of(network.community[n as usize]);
                NodeStyle {
                    color: [r, g, b, 255],
                    radius: 0.12 + 0.07 * (links as f32).sqrt(),
                }
            })
            .collect();
        let mut order: Vec<u32> = (0..network.strength.len() as u32).collect();
        let strength = |id: u32| network.strength[id as usize];
        order.sort_unstable_by(|&a, &b| strength(b).total_cmp(&strength(a)).then(a.cmp(&b)));
        let draw_links = order
            .iter()
            .map(|&id| network.graph.links()[id as usize])
            .collect();
        let at = |p: &[f32; 4]| Vec3::new(p[0], p[1], p[2]);
        let sum: Vec3 = network.positions.iter().map(at).sum();
        let centre = sum / network.positions.len().max(1) as f32;
        let mut distances: Vec<f32> = network
            .positions
            .iter()
            .map(|p| centre.distance(at(p)))
            .collect();
        distances.sort_unstable_by(f32::total_cmp);
        let radius = distances
            .get(distances.len() * 999 / 1000)
            .copied()
            .unwrap_or(1.0)
            .max(1.0);
        let build_ms = start.elapsed().as_secs_f32() * 1e3;
        Ok(Self {
            network,
            styles,
            draw_links,
            centre,
            radius,
            build_ms,
        })
    }

    /// Build on a background thread and wake the UI when it's done.
    pub fn start(planted: Planted, ctx: egui::Context) -> Receiver<Result<Self, String>> {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            // Fails only if the app stopped waiting.
            let _ = send.send(Self::build(&planted));
            ctx.request_repaint();
        });
        receive
    }
}

/// The colour that stands for a community.
pub fn color_of(community: u32) -> [u8; 3] {
    COLORS.get(community as usize).copied().unwrap_or(OTHER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongest_links_come_first() {
        let p = Planted {
            nodes: 500,
            links: 2_000,
            communities: 10,
            ..Planted::default()
        };
        let d = Dataset::build(&p).unwrap();
        let strongest = d.network.strength.iter().copied().fold(0.0, f32::max);
        let id = d
            .network
            .graph
            .links()
            .iter()
            .position(|l| *l == d.draw_links[0])
            .unwrap();
        assert_eq!(d.network.strength[id], strongest);
        assert_eq!(d.draw_links.len(), 2_000);
        assert_eq!(d.styles.len(), 500);
    }

    #[test]
    fn a_single_node_works() {
        let p = Planted {
            nodes: 1,
            links: 0,
            communities: 1,
            ..Planted::default()
        };
        assert!(Dataset::build(&p).unwrap().radius >= 1.0);
    }
}
