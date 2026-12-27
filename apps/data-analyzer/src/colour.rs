//! Colours nodes by one of their details.

use crate::comparison::Compared;
use da_core::compare::Fate;
use std::collections::HashMap;

use da_core::{Kind, Network, Summary, Values};
use eframe::egui;

/// The commonest values get a colour each; the rest share grey. Those after the
/// eighth were picked one by one, each as far as possible from all before it, the
/// greys, white and the background (by distance in the OKLab colour space).
pub const COLOURS: [[u8; 3]; 24] = [
    [0x33, 0x8c, 0xed],
    [0xe7, 0x66, 0x24],
    [0x00, 0xa8, 0x88],
    [0xd2, 0x8e, 0x05],
    [0xe2, 0x4d, 0x8b],
    [0x0a, 0xac, 0x23],
    [0x98, 0x87, 0xef],
    [0xeb, 0x62, 0x63],
    [0xb0, 0xf8, 0x00],
    [0x70, 0x00, 0xf8],
    [0x00, 0xe8, 0xf8],
    [0xd0, 0x08, 0xf8],
    [0xf0, 0xb0, 0xd0],
    [0x68, 0x68, 0x00],
    [0x88, 0x48, 0x98],
    [0xb8, 0x18, 0x18],
    [0xf8, 0xd0, 0x70],
    [0x00, 0x70, 0x88],
    [0xf8, 0x70, 0xf0],
    [0x80, 0xd0, 0x78],
    [0x00, 0x58, 0xd8],
    [0x90, 0xb8, 0xd8],
    [0xa8, 0xf8, 0xb8],
    [0x98, 0x60, 0x58],
];
/// What can be different about a node between two versions. In this order they get
/// the first of the colours, which stay apart for colour-blind people too.
const CHANGES: [&str; 4] = ["appeared", "gone", "updated", "changed group"];
/// For links that only the later of two versions has.
pub const NEW_LINK: [u8; 3] = COLOURS[0];
/// For links that only the earlier one has.
pub const GONE_LINK: [u8; 3] = COLOURS[1];
/// Everything that doesn't get one of them.
pub const OTHER: [u8; 3] = [0x8a, 0x8d, 0x93];
/// For nodes a search didn't find. Links take their nodes' colours, so they
/// fade too.
pub const FADED: [u8; 3] = [0x2c, 0x2e, 0x33];

/// The column to colour by at first: the first that sorts nodes into groups,
/// preferably without nearly all of them in one.
pub fn best_column(network: &Network, summaries: &[Summary]) -> Option<usize> {
    let groups: Vec<usize> = (0..summaries.len())
        .filter(|&i| summaries[i].kind == Kind::Category)
        .collect();
    let is_varied = |i: usize| {
        let Values::Text(values) = &network.columns[i].values else {
            return false;
        };
        let used = values.commonest();
        used.first()
            .is_some_and(|(_, most)| most * 2 < values.len())
    };
    let varied = groups.iter().copied().find(|&i| is_varied(i));
    varied.or(groups.first().copied())
}

/// Which colour each node gets, and what the colours mean.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colouring {
    /// The column it's based on, if any.
    pub column: Option<usize>,
    /// Whether it tells what's different between two versions instead.
    pub by_change: bool,
    /// What each colour stands for, commonest first.
    pub groups: Vec<String>,
    /// Whether some nodes are grey because their value isn't in `groups`.
    pub others: bool,
    /// Each node's place in `groups`, or one past the end.
    group: Vec<u8>,
    /// Each node's colour, if the column itself has colours.
    own: Vec<[u8; 3]>,
}

impl Colouring {
    /// Colour by the values of a column of words, or everything grey without one.
    pub fn new(network: &Network, column: Option<usize>) -> Self {
        let values = column.and_then(|c| match &network.columns.get(c)?.values {
            Values::Text(values) => Some(values),
            Values::Number(_) | Values::Time(_) => None,
        });
        let Some(values) = values else {
            return Self {
                group: vec![0; network.names.len()],
                ..Self::default()
            };
        };
        let own: Option<Vec<[u8; 3]>> = values.different().iter().map(read_colour).collect();
        // Nothing but blanks aren't colours.
        if let Some(own) = own.filter(|_| values.different().iter().any(|v| !v.is_empty())) {
            let places = values.places().iter();
            return Self {
                column,
                group: vec![0; network.names.len()],
                own: places.map(|&place| own[place as usize]).collect(),
                ..Self::default()
            };
        }
        let mut common = values.commonest();
        common.truncate(COLOURS.len());
        let place: HashMap<&str, u8> = common.iter().map(|c| c.0).zip(0..).collect();
        let other = common.len() as u8;
        let group = values.map(|v| place.get(v).copied().unwrap_or(other));
        Self {
            column,
            by_change: false,
            groups: common.iter().map(|c| c.0.to_string()).collect(),
            others: group.contains(&other),
            group,
            own: Vec::new(),
        }
    }

    /// Colour by what's different between two versions. What stayed the same is
    /// grey.
    pub fn by_change(compared: &Compared) -> Self {
        let fates = compared.diff.fates.iter();
        let place = |fate: &Fate| match fate {
            Fate::Appeared => 0,
            Fate::Gone => 1,
            Fate::Updated => 2,
            Fate::Same | Fate::Absent => CHANGES.len() as u8,
        };
        let mut group: Vec<u8> = fates.map(place).collect();
        if let Some(r) = &compared.regrouped {
            r.moves
                .moved
                .iter()
                .for_each(|m| group[m.node as usize] = 3);
        }
        Self {
            column: None,
            by_change: true,
            groups: CHANGES.map(String::from).to_vec(),
            others: true,
            group,
            own: Vec::new(),
        }
    }

    /// The group a node is in, if it has a colour of its own.
    pub fn name_of(&self, node: u32) -> Option<&str> {
        self.groups.get(self.group_of(node)).map(String::as_str)
    }

    /// The nodes have other values now. What each colour stands for stays.
    pub fn follow(&mut self, network: &Network) {
        if !self.own.is_empty() {
            return;
        }
        let Some(Values::Text(values)) = self.column.map(|c| &network.columns[c].values) else {
            return;
        };
        let place: HashMap<&str, u8> = self.groups.iter().map(String::as_str).zip(0..).collect();
        let other = self.groups.len() as u8;
        self.group = values.map(|v| place.get(v).copied().unwrap_or(other));
    }

    /// A node's place in `groups`; past the end if it has no colour of its own.
    pub fn group_of(&self, node: u32) -> usize {
        self.group[node as usize] as usize
    }

    /// A node's colour.
    pub fn of(&self, node: u32) -> [u8; 3] {
        let own = self.own.get(node as usize).copied();
        own.unwrap_or_else(|| self.of_group(self.group_of(node)))
    }

    /// The colour of one of `groups`; past the end is grey.
    pub fn of_group(&self, group: usize) -> [u8; 3] {
        if group < self.groups.len() {
            COLOURS[group]
        } else {
            OTHER
        }
    }
}

/// A colour written as six hexadecimal digits, perhaps after a `#`. Blank is grey.
fn read_colour(text: &str) -> Option<[u8; 3]> {
    if text.is_empty() {
        return Some(OTHER);
    }
    let digits = text.strip_prefix('#').unwrap_or(text);
    // The next step would allow a sign, too.
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// A dot in a colour.
pub fn swatch(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 5.0, egui::Color32::from_rgb(r, g, b));
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph};

    use super::*;

    fn network(values: &[&str]) -> Network {
        let n = values.len();
        Network::new(
            Graph::new(n as u32, vec![]).unwrap(),
            (0..n).map(|i| i.to_string()).collect(),
            vec![],
            vec![Column {
                name: "kind".into(),
                values: Values::Text(values.iter().map(|v| v.to_string()).collect()),
            }],
        )
        .unwrap()
    }

    #[test]
    fn the_commonest_values_get_colours() {
        let c = Colouring::new(&network(&["b", "a", "b", "", "c", "a", "b"]), Some(0));
        assert_eq!(c.groups, ["b", "a", "c"]);
        assert_eq!(c.of(0), COLOURS[0]);
        assert_eq!(c.of(5), COLOURS[1]);
        assert_eq!(c.of(3), OTHER, "unknown");
        assert!(c.others);
    }

    #[test]
    fn colours_can_be_in_the_data() {
        let c = Colouring::new(&network(&["ff8000", "#0000Ff", "", "ff8000"]), Some(0));
        assert_eq!(c.of(0), [255, 128, 0]);
        assert_eq!((c.of(1), c.of(2)), ([0, 0, 255], OTHER));
        assert!(c.groups.is_empty() && !c.others);
        // One word that isn't a colour makes it ordinary text.
        let c = Colouring::new(&network(&["ff8000", "orange"]), Some(0));
        assert_eq!(c.groups.len(), 2);
        assert_eq!(Colouring::new(&network(&["", ""]), Some(0)).own.len(), 0);
    }

    #[test]
    fn too_many_values_share_grey() {
        let values: Vec<String> = (0..30).map(|i| format!("{i:02}")).collect();
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        let c = Colouring::new(&network(&values), Some(0));
        assert_eq!(c.groups.len(), COLOURS.len());
        assert_eq!(c.of(23), COLOURS[23]);
        assert_eq!(c.of(29), OTHER);
    }

    #[test]
    fn starts_with_the_most_telling_column() {
        let mut net = network(&["us", "us", "us", "ca"]);
        let kinds = ["disc", "disc", "light", "light"]
            .map(String::from)
            .to_vec();
        let best = |net: &Network| {
            let summaries = net.summaries();
            best_column(net, &summaries)
        };
        assert_eq!(best(&net), Some(0), "all there is");
        net.columns.push(Column {
            name: "shape".into(),
            values: Values::Text(kinds.into()),
        });
        assert_eq!(best(&net), Some(0), "half in one group is still too many");
        net.columns[1].values =
            Values::Text(vec!["disc", "disc", "light", "light", "ring", "ring"].into());
        net.columns[0].values = Values::Text(vec!["us"; 6].into());
        assert_eq!(best(&net), Some(1), "more varied");
        assert_eq!(best(&network(&["a", "b", "c", "d"])), None, "no groups");
    }

    #[test]
    fn no_column_is_all_grey() {
        for column in [None, Some(5)] {
            let c = Colouring::new(&network(&["a"]), column);
            assert_eq!((c.of(0), c.groups.len(), c.others), (OTHER, 0, false));
        }
    }
}
