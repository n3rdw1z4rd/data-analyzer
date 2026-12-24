//! A network made ready to show, from a file or generated.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use da_analysis::place;
use da_core::generate::Planted;
use da_core::{Network, Summary, Values};
use da_io::{Problems, Project, Rows};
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
    /// Import a table, saying what its rows are.
    Table(PathBuf, Rows),
}

/// What decided where the nodes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// Their links, or whoever made the file.
    Links,
    /// Their latitude and longitude.
    Globe,
    /// Nothing: they're scattered at random.
    Scattered,
}

impl Arrangement {
    /// The word for it in project files.
    pub fn word(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Globe => "globe",
            Self::Scattered => "scattered",
        }
    }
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
    /// The table it's from and how its rows were read, if it's from one.
    pub table: Option<(PathBuf, Rows)>,
    /// What each column holds.
    pub summaries: Vec<Summary>,
    /// The columns with latitude and longitude, if any.
    pub coordinates: Option<(usize, usize)>,
    /// What decided the nodes' places.
    pub arrangement: Arrangement,
    /// Whether each node is left out of the picture, for lack of a place.
    pub hidden: Vec<bool>,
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
                let mut dataset = Self::new(title_of(path), network, positions);
                match view.get("arrangement").map(String::as_str) {
                    // The file doesn't say who's hidden, but the columns do.
                    Some("globe") => {
                        dataset.place_on_globe();
                    }
                    Some("scattered") => dataset.arrangement = Arrangement::Scattered,
                    _ => {}
                }
                dataset.saved_at = Some(path.clone());
                dataset.view = view;
                Ok(dataset)
            }
            Source::File(path) => Self::import(path, None),
            Source::Table(path, rows) => Self::import(path, Some(*rows)),
        }
    }

    /// Import a file and find places for its nodes.
    fn import(path: &Path, rows: Option<Rows>) -> Result<Self, String> {
        let import = da_io::import(path, rows)?;
        let (count, links) = (
            import.network.names.len(),
            import.network.graph.links().len(),
        );
        let positions = vec![[0.0; 4]; count];
        let mut dataset = Self {
            problems: import.problems,
            table: import.rows.map(|rows| (path.to_path_buf(), rows)),
            ..Self::new(title_of(path), import.network, positions)
        };
        let is_placed = dataset.place_on_globe();
        dataset.needs_layout = !is_placed && links > 0;
        if !is_placed && links == 0 {
            dataset.arrangement = Arrangement::Scattered;
            dataset.move_to(place::in_ball(count, 1));
        }
        Ok(dataset)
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
        // Without links, no node stands out.
        landmarks.retain(|&n| network.degree(n) > 0);
        landmarks.sort_by_key(|&n| std::cmp::Reverse(network.degree(n)));
        landmarks.truncate(LANDMARKS);

        let summaries = network.columns.iter().map(|c| c.values.summary()).collect();
        let mut dataset = Self {
            title,
            saved_at: None,
            problems: Problems::default(),
            view: BTreeMap::new(),
            table: None,
            summaries,
            coordinates: network.coordinates(),
            arrangement: Arrangement::Links,
            hidden: vec![false; network.names.len()],
            needs_layout: false,
            positions: Vec::new(),
            radii,
            draw_links,
            landmarks,
            centre: Vec3::ZERO,
            radius: 1.0,
            network: Arc::new(network),
        };
        dataset.move_to(positions);
        dataset
    }

    /// Put the nodes on a globe by their coordinates, hiding any without.
    /// Returns whether there are coordinates to go by.
    pub fn place_on_globe(&mut self) -> bool {
        let Some((lat, lon)) = self.coordinates else {
            return false;
        };
        let columns = &self.network.columns;
        let (Values::Number(lat), Values::Number(lon)) =
            (&columns[lat].values, &columns[lon].values)
        else {
            return false;
        };
        let places = place::on_globe(lat, lon);
        self.arrangement = Arrangement::Globe;
        self.hidden = places.missing;
        self.move_to(places.at);
        true
    }

    /// How many nodes are left out of the picture.
    pub fn hidden_count(&self) -> usize {
        self.hidden.iter().filter(|h| **h).count()
    }

    /// Give the nodes new places. Hidden ones go to the middle, out of the way of
    /// anything that asks where they are.
    pub fn move_to(&mut self, positions: Vec<[f32; 4]>) {
        self.positions = positions;
        let at = |p: &[f32; 4]| Vec3::new(p[0], p[1], p[2]);
        let all = self.positions.iter().zip(&self.hidden);
        let shown = all.filter(|(_, hidden)| !**hidden);
        let places: Vec<Vec3> = shown.map(|(place, _)| at(place)).collect();
        let count = places.len();
        self.centre = places.iter().sum::<Vec3>() / count.max(1) as f32;
        let mut distances: Vec<f32> = places.iter().map(|p| self.centre.distance(*p)).collect();
        let middle = self.centre.extend(0.0).to_array();
        for (place, _) in self
            .positions
            .iter_mut()
            .zip(&self.hidden)
            .filter(|(_, h)| **h)
        {
            *place = middle;
        }
        self.radius = 1.0;
        if count > 0 {
            // Leave out the farthest few, which would make the rest look tiny.
            // On a globe that's more, or the far side would decide.
            let nearly_all = match self.arrangement {
                Arrangement::Globe => count * 95 / 100,
                _ => count * 999 / 1000,
            };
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
    fn tables_with_coordinates_go_on_a_globe() {
        let path = std::env::temp_dir().join(format!("da-app-{}.csv", std::process::id()));
        std::fs::write(&path, "town,lat,lon\nx,10,20\ny,NA,5\nz,11,21\n").unwrap();
        let d = Dataset::load(&Source::File(path.clone())).unwrap();
        assert_eq!(d.arrangement, Arrangement::Globe);
        assert_eq!((d.hidden_count(), d.hidden[1]), (1, true));
        assert!(!d.needs_layout && d.table.is_some());
        // The hidden one doesn't pull the centre toward the middle of the globe.
        assert!(d.centre.length() > 29.0 && d.place(1).distance(d.centre) < 1e-3);
        let d = Dataset::load(&Source::Table(path.clone(), Rows::Links)).unwrap();
        assert!(d.needs_layout && d.arrangement == Arrangement::Links);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_saved_globe_still_hides_the_same_nodes() {
        let path = std::env::temp_dir().join(format!("da-globe-{}.csv", std::process::id()));
        std::fs::write(&path, "town,lat,lon\nx,10,20\ny,NA,5\nz,11,21\n").unwrap();
        let before = Dataset::load(&Source::File(path.clone())).unwrap();
        let saved = path.with_extension(PROJECT);
        let view = BTreeMap::from([("arrangement".into(), before.arrangement.word().into())]);
        da_io::project::save(&saved, &before.network, &before.positions, &view).unwrap();
        let after = Dataset::load(&Source::File(saved.clone())).unwrap();
        assert_eq!(after.arrangement, Arrangement::Globe);
        assert_eq!(after.hidden, before.hidden);
        assert_eq!(after.positions, before.positions);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(saved).unwrap();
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
