//! Pins: nodes, links and folders worth keeping, each with a note on why.

use std::collections::{BTreeMap, HashMap};

use da_analysis::folders::Folder;
use da_core::Network;

/// How project files mark pins on folders.
const FOLDER: &str = "folder";

/// What a pin is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// A node.
    Node(u32),
    /// A connection, whichever way it points: the lower node first.
    Link([u32; 2]),
    /// A folder of a repository.
    Folder(usize),
}

impl Spot {
    /// The connection between two nodes.
    pub fn link([a, b]: [u32; 2]) -> Self {
        Self::Link([a.min(b), a.max(b)])
    }

    /// Whether it's this node, or a connection of it.
    pub fn touches(self, node: u32) -> bool {
        match self {
            Self::Node(n) => n == node,
            Self::Link(ends) => ends.contains(&node),
            Self::Folder(_) => false,
        }
    }

    /// What to call it.
    pub fn title(self, network: &Network, folders: &[Folder]) -> String {
        let name = |n: u32| network.names[n as usize].as_str();
        match self {
            Self::Node(n) => name(n).into(),
            Self::Link([a, b]) => format!("{} – {}", name(a), name(b)),
            Self::Folder(f) => format!("{}/", folders[f].path),
        }
    }

    /// Whether it's still there. Links of a rule go when the rule does.
    pub fn is_there(self, network: &Network) -> bool {
        let Self::Link([a, b]) = self else {
            return true;
        };
        let g = &network.graph;
        let mut links = g.outgoing(a).iter().chain(g.incoming(a));
        links.any(|&l| g.links()[l as usize].contains(&b))
    }
}

/// Something worth keeping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// What it's on.
    pub spot: Spot,
    /// Why it matters.
    pub note: String,
}

/// All pins of a network, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Pins {
    list: Vec<Pin>,
    /// The last one taken out and where it was, to put it back.
    removed: Option<(usize, Pin)>,
}

impl Pins {
    /// All of them, oldest first.
    pub fn list(&self) -> &[Pin] {
        &self.list
    }

    /// The pin on something, if there is one.
    pub fn on(&self, spot: Spot) -> Option<&Pin> {
        self.list.iter().find(|p| p.spot == spot)
    }

    /// Pin something, unless it is already.
    pub fn add(&mut self, spot: Spot, note: String) {
        if self.on(spot).is_none() {
            self.list.push(Pin { spot, note });
        }
    }

    /// Take a pin out. It can be put back until the next one goes.
    pub fn remove(&mut self, spot: Spot) {
        if let Some(i) = self.list.iter().position(|p| p.spot == spot) {
            self.removed = Some((i, self.list.remove(i)));
        }
    }

    /// The last one taken out.
    pub fn removed(&self) -> Option<&Pin> {
        self.removed.as_ref().map(|(_, pin)| pin)
    }

    /// Put back the last one taken out.
    pub fn undo(&mut self) {
        let Some((i, pin)) = self.removed.take() else {
            return;
        };
        // It may have been pinned again since; then the old note goes with it.
        self.list.retain(|p| p.spot != pin.spot);
        self.list.insert(i.min(self.list.len()), pin);
    }

    /// Change a note.
    pub fn write(&mut self, spot: Spot, note: String) {
        if let Some(pin) = self.list.iter_mut().find(|p| p.spot == spot) {
            pin.note = note;
        }
    }

    /// All of them as a list in Markdown, to paste elsewhere.
    pub fn as_text(&self, network: &Network, folders: &[Folder], title: &str) -> String {
        let mut text = format!("# {title}\n");
        for pin in &self.list {
            text += &format!("\n- **{}**", pin.spot.title(network, folders));
            let note = pin.note.trim();
            if !note.is_empty() {
                // Lines after the first belong to the same item if they're indented.
                text += &format!(": {}", note.replace('\n', "\n  "));
            }
        }
        text + "\n"
    }

    /// Write them down for project files. Nodes and folders go by name.
    pub fn save(&self, network: &Network, folders: &[Folder], mut put: impl FnMut(&str, String)) {
        let name = |n: u32| network.names[n as usize].clone();
        for (i, pin) in self.list.iter().enumerate() {
            match pin.spot {
                Spot::Node(n) => put(&format!("pin {i}"), name(n)),
                Spot::Link([a, b]) => {
                    put(&format!("pin {i}"), name(a));
                    put(&format!("pin {i} to"), name(b));
                }
                Spot::Folder(f) => {
                    put(&format!("pin {i}"), folders[f].path.clone());
                    put(&format!("pin {i} is"), FOLDER.into());
                }
            }
            put(&format!("pin {i} note"), pin.note.clone());
        }
    }

    /// The reverse of [`Self::save`]. Leaves out pins on what doesn't exist.
    pub fn restore(network: &Network, folders: &[Folder], view: &BTreeMap<String, String>) -> Self {
        let mut pins = Self::default();
        if !view.contains_key("pin 0") {
            return pins;
        }
        let names = network.names.iter().map(String::as_str);
        let place: HashMap<&str, u32> = names.zip(0..).collect();
        for i in 0.. {
            let Some(first) = view.get(&format!("pin {i}")) else {
                break;
            };
            let is_folder = view
                .get(&format!("pin {i} is"))
                .is_some_and(|v| v == FOLDER);
            let folder = folders.iter().position(|f| f.path == *first);
            let first = place.get(first.as_str());
            let spot = match view.get(&format!("pin {i} to")) {
                _ if is_folder => folder.map(Spot::Folder),
                Some(second) => first
                    .zip(place.get(second.as_str()))
                    .map(|(&a, &b)| Spot::link([a, b])),
                None => first.map(|&n| Spot::Node(n)),
            };
            if let Some(spot) = spot {
                let note = view.get(&format!("pin {i} note"));
                pins.add(spot, note.cloned().unwrap_or_default());
            }
        }
        pins
    }
}

#[cfg(test)]
mod tests {
    use da_core::Graph;

    use super::*;

    fn network() -> Network {
        let names = ["Ann", "Bob", "Cy"].map(String::from).to_vec();
        let graph = Graph::new(3, vec![[1, 0]]).unwrap();
        Network::new(graph, names, vec![1.0], vec![]).unwrap()
    }

    fn example() -> Pins {
        let mut pins = Pins::default();
        pins.add(Spot::Node(2), "Why so quiet?\nAsk.".into());
        pins.add(Spot::link([1, 0]), String::new());
        pins
    }

    #[test]
    fn there_is_one_for_each_thing() {
        let mut pins = Pins::default();
        pins.add(Spot::Node(0), "a".into());
        pins.write(Spot::Node(0), "ab".into());
        // Nothing changes here.
        pins.add(Spot::Node(0), "other".into());
        pins.remove(Spot::Node(1));
        pins.write(Spot::Node(1), "x".into());
        assert_eq!(pins.list().len(), 1);
        assert_eq!(pins.on(Spot::Node(0)).unwrap().note, "ab");
    }

    #[test]
    fn can_be_put_back() {
        let mut pins = example();
        pins.remove(Spot::Node(2));
        assert_eq!(pins.list().len(), 1);
        assert_eq!(pins.removed().unwrap().spot, Spot::Node(2));
        pins.undo();
        assert_eq!(pins.list(), example().list());
        assert!(pins.removed().is_none());
        // Pinned again before it's put back: still one pin.
        pins.remove(Spot::Node(2));
        pins.add(Spot::Node(2), String::new());
        pins.undo();
        assert_eq!(pins.list(), example().list());
    }

    #[test]
    fn come_back_from_a_project_file() {
        let (n, mut pins) = (network(), example());
        let folders = da_analysis::folders::arrange(&["a/b/x".into(), "a/y".into()]).0;
        pins.add(Spot::Folder(2), "Split off?".into());
        assert_eq!(Spot::Folder(2).title(&n, &folders), "a/b/");
        let mut view = BTreeMap::new();
        pins.save(&n, &folders, |name, value| {
            view.insert(name.to_string(), value);
        });
        let restored = Pins::restore(&n, &folders, &view);
        assert_eq!(restored.list(), pins.list());
        // One that makes no sense doesn't take the others with it.
        view.insert("pin 0".into(), "nobody".into());
        assert_eq!(Pins::restore(&n, &folders, &view).list(), &pins.list()[1..]);
        assert!(
            Pins::restore(&n, &folders, &BTreeMap::new())
                .list()
                .is_empty()
        );
    }

    #[test]
    fn read_well_elsewhere() {
        let text = example().as_text(&network(), &[], "Team");
        let expected = "# Team\n\n- **Cy**: Why so quiet?\n  Ask.\n- **Ann – Bob**\n";
        assert_eq!(text, expected);
    }

    #[test]
    fn know_whether_links_are_there() {
        let n = network();
        assert!(Spot::link([0, 1]).is_there(&n) && Spot::Node(2).is_there(&n));
        assert!(!Spot::link([0, 2]).is_there(&n));
        assert!(Spot::link([0, 1]).touches(1) && !Spot::Node(0).touches(1));
    }
}
