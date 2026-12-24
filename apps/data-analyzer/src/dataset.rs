//! A network made ready to show, from a file or generated.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use da_core::Network;
use da_core::generate::Planted;
use da_io::{Problems, Project};
use glam::Vec3;

/// The ending of saved projects.
pub const PROJECT: &str = "network";
/// The busiest nodes, which get their names shown.
const LANDMARKS: usize = 40;

/// Where to get a network.
#[derive(Clone, Debug)]
pub enum Source {
    /// Make one up.
    Generate(Planted),
    /// Import a file, or open a project.
    File(PathBuf),
}

/// A network with everything needed to show it.
pub struct Dataset {
    /// Shared with background threads, which only read it.
    // Rust: `Arc` is a counted reference that can cross threads. Cloning it
    // copies the pointer, not the network.
    pub network: Arc<Network>,
    /// What to call it.
    pub title: String,
    /// The project file it's saved in, if any.
    pub saved_at: Option<PathBuf>,
    /// Parts of the file that couldn't be read.
    pub problems: Problems,
    /// How it was being looked at when it was saved.
    pub view: BTreeMap<String, String>,
    /// Whether the nodes still need proper places.
    pub needs_layout: bool,
    pub positions: Vec<[f32; 4]>,
    /// Each node's size: bigger with more links.
    pub radii: Vec<f32>,
    /// Links strongest first, so drawing only the first ones keeps those.
    pub draw_links: Vec<[u32; 2]>,
    /// The nodes with the most links, busiest first.
    pub landmarks: Vec<u32>,
    /// The nodes' average place, and a radius around it that holds nearly all.
    pub centre: Vec3,
    pub radius: f32,
}

impl Dataset {
    /// Read or make the network. Can take a while, so not for the UI thread.
    pub fn load(source: &Source) -> Result<Self, String> {
        match source {
            Source::Generate(planted) => {
                let made = planted.generate()?;
                let positions = made.positions.clone();
                Ok(Self::new("Sample".into(), made.into(), positions))
            }
            Source::File(path) if path.extension().is_some_and(|e| e == PROJECT) => {
                let Project {
                    network,
                    positions,
                    view,
                } = da_io::project::open(path)?;
                Ok(Self {
                    saved_at: Some(path.clone()),
                    view,
                    ..Self::new(title_of(path), network, positions)
                })
            }
            Source::File(path) => {
                let import = da_io::import(path)?;
                let positions = vec![[0.0; 4]; import.network.names.len()];
                Ok(Self {
                    problems: import.problems,
                    needs_layout: true,
                    ..Self::new(title_of(path), import.network, positions)
                })
            }
        }
    }

    /// Make a network ready to show, with its nodes at `positions`.
    pub fn new(title: String, network: Network, positions: Vec<[f32; 4]>) -> Self {
        let nodes = 0..network.graph.node_count();
        let radii = nodes
            .clone()
            .map(|n| 0.12 + 0.07 * (network.degree(n) as f32).sqrt())
            .collect();

        let strength = |id: u32| network.strength[id as usize];
        let mut order: Vec<u32> = (0..network.strength.len() as u32).collect();
        order.sort_unstable_by(|&a, &b| strength(b).total_cmp(&strength(a)).then(a.cmp(&b)));
        let links = network.graph.links();
        let draw_links = order.iter().map(|&id| links[id as usize]).collect();

        let mut landmarks: Vec<u32> = nodes.collect();
        landmarks.sort_by_key(|&n| std::cmp::Reverse(network.degree(n)));
        landmarks.truncate(LANDMARKS);

        let mut dataset = Self {
            network: Arc::new(network),
            title,
            saved_at: None,
            problems: Problems::default(),
            view: BTreeMap::new(),
            needs_layout: false,
            positions: Vec::new(),
            radii,
            draw_links,
            landmarks,
            centre: Vec3::ZERO,
            radius: 1.0,
        };
        dataset.move_to(positions);
        dataset
    }

    /// Give the nodes new places.
    pub fn move_to(&mut self, positions: Vec<[f32; 4]>) {
        self.positions = positions;
        let at = |p: &[f32; 4]| Vec3::new(p[0], p[1], p[2]);
        let count = self.positions.len();
        self.centre = self.positions.iter().map(at).sum::<Vec3>() / count.max(1) as f32;
        let mut distances: Vec<f32> = self
            .positions
            .iter()
            .map(|p| self.centre.distance(at(p)))
            .collect();
        self.radius = 1.0;
        if count > 0 {
            // Leave out the farthest few, which would make the rest look tiny.
            let nearly_all = count * 999 / 1000;
            let (_, radius, _) = distances.select_nth_unstable_by(nearly_all, f32::total_cmp);
            self.radius = radius.max(1.0);
        }
    }

    /// Where a node is, in the three dimensions that are shown.
    pub fn place(&self, node: u32) -> Vec3 {
        let [x, y, z, _] = self.positions[node as usize];
        Vec3::new(x, y, z)
    }

    /// How see-through links should start out: solid enough to see when there
    /// are few, faint enough to see past when there are many.
    pub fn link_opacity(&self) -> f32 {
        let links = self.draw_links.len().max(1) as f32;
        (0.06 * (500_000.0 / links).sqrt()).clamp(0.03, 0.4)
    }
}

/// What to call a file's network. Every `Cargo.lock` has the same name, so that
/// one goes by its folder.
fn title_of(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
    let name = match path.file_name() {
        Some(name) if name == "Cargo.lock" => path.parent().and_then(Path::file_name),
        _ => path.file_stem(),
    };
    name.map_or("Network".into(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(nodes: u32, links: u32, communities: u32) -> Dataset {
        let planted = Planted {
            nodes,
            links,
            communities,
            ..Planted::default()
        };
        Dataset::load(&Source::Generate(planted)).unwrap()
    }

    #[test]
    fn strongest_links_come_first() {
        let d = sample(500, 2_000, 10);
        let strongest = d.network.strength.iter().copied().fold(0.0, f32::max);
        let links = d.network.graph.links();
        let id = links.iter().position(|l| *l == d.draw_links[0]).unwrap();
        assert_eq!(d.network.strength[id], strongest);
        assert_eq!(d.draw_links.len(), 2_000);
    }

    #[test]
    fn landmarks_are_the_busiest_nodes() {
        let d = sample(500, 2_000, 10);
        assert_eq!(d.landmarks.len(), LANDMARKS);
        let most = (0..500).map(|n| d.network.degree(n)).max().unwrap();
        assert_eq!(d.network.degree(d.landmarks[0]), most);
    }

    #[test]
    fn a_single_node_works() {
        assert!(sample(1, 0, 1).radius >= 1.0);
    }

    #[test]
    fn lock_files_are_named_by_folder() {
        assert_eq!(title_of(Path::new("/code/engine/Cargo.lock")), "engine");
        assert_eq!(title_of(Path::new("/data/friends.csv")), "friends");
    }

    #[test]
    fn opens_this_repositorys_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        let d = Dataset::load(&Source::File(path)).unwrap();
        assert!(d.needs_layout && d.saved_at.is_none());
        assert!(d.network.names.len() > 100);
    }
}
