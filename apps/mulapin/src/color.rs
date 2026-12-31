//! Colors nodes by one of their details.

use crate::comparison::Compared;
use crate::palette;
use da_analysis::gradient::Gradient;
use da_core::compare::Fate;
use std::collections::{BTreeMap, HashMap};

use da_core::{Kind, Network, Summary, Values};
use eframe::egui;

/// The first groups get these colors, and [`palette`] makes more. Those after the
/// eighth were picked one by one, each as far as possible from all before it, the
/// grays, white and the background (by distance in the OKLab color space).
pub const COLORS: [[u8; 3]; 24] = [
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
/// the first of the colors, which stay apart for color-blind people too.
const CHANGES: [&str; 4] = ["appeared", "gone", "updated", "changed group"];
/// For links that only the later of two versions has.
pub const NEW_LINK: [u8; 3] = COLORS[0];
/// For links that only the earlier one has.
pub const GONE_LINK: [u8; 3] = COLORS[1];
/// Everything that doesn't get one of them.
pub const OTHER: [u8; 3] = [0x8a, 0x8d, 0x93];
/// For nodes a search didn't find. Links take their nodes' colors, so they
/// fade too.
pub const FADED: [u8; 3] = [0x2c, 0x2e, 0x33];

/// The column to color by at first: the first that sorts nodes into groups,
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

/// If nothing sorts nodes into groups, the column to color by at first: the first that measures
/// something. Whole numbers are more often years, counts or what a thing is called.
pub fn best_measure(network: &Network, coordinates: Option<(usize, usize)>) -> Option<usize> {
    let is_place = |i| coordinates.is_some_and(|(a, b)| i == a || i == b);
    let mut columns = network.columns.iter().enumerate();
    let found = columns.find(|(i, column)| {
        let Values::Number(numbers) = &column.values else {
            return false;
        };
        let has_fraction = |n: &f64| n.is_finite() && n.fract() != 0.0;
        !is_place(*i) && numbers.iter().flatten().any(has_fraction)
    });
    found.map(|(i, _)| i)
}

/// The values that a gradient runs from and to.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    /// The lowest value. For dates, seconds since 1970.
    pub low: f64,
    /// The highest value.
    pub high: f64,
    /// Whether they're dates.
    pub is_time: bool,
    /// Whether some nodes are gray for having no value.
    pub has_missing: bool,
}

/// Which color each node gets from one tool, and what the colors mean.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coloring {
    /// The column it's based on, if any.
    pub column: Option<usize>,
    /// Whether it tells what's different between two versions instead.
    pub by_change: bool,
    /// What each color stands for, commonest first.
    pub groups: Vec<String>,
    /// Whether some nodes are gray because their value isn't in `groups`.
    pub others: bool,
    /// What the colors run from and to, for numbers and dates.
    pub ramp: Option<Ramp>,
    /// The color of each of `groups`.
    colors: Vec<[u8; 3]>,
    /// The color of the rest, if it isn't gray.
    rest: Option<[u8; 3]>,
    /// Each node's place in `groups`, or one past the end.
    group: Vec<u16>,
    /// Each node's color, if those don't go by groups.
    own: Vec<[u8; 3]>,
}

impl Coloring {
    /// Color by the values of a column of words, or everything gray without one.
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
        let own: Option<Vec<[u8; 3]>> = values.different().iter().map(read_color).collect();
        // Nothing but blanks aren't colors.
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
        common.truncate(palette::MOST);
        let place: HashMap<&str, u16> = common.iter().map(|c| c.0).zip(0..).collect();
        let other = common.len() as u16;
        let group = values.map(|v| place.get(v).copied().unwrap_or(other));
        Self {
            column,
            by_change: false,
            groups: common.iter().map(|c| c.0.to_string()).collect(),
            others: group.contains(&other),
            colors: (0..common.len()).map(palette::color).collect(),
            group,
            ..Self::default()
        }
    }

    /// The same color for all.
    pub fn plain(network: &Network, color: [u8; 3]) -> Self {
        let nodes = network.names.len();
        Self {
            group: vec![0; nodes],
            own: vec![color; nodes],
            ..Self::default()
        }
    }

    /// Colors that run from the lowest number to the highest. Without a number, a node is
    /// gray.
    pub fn by_numbers(
        column: Option<usize>,
        numbers: &[Option<f64>],
        (low, high): (f64, f64),
        is_time: bool,
        gradient: &Gradient,
    ) -> Self {
        let colors = gradient.table();
        let last = (colors.len() - 1) as f64;
        let color = |number: &Option<f64>| {
            let Some(number) = number else { return OTHER };
            // Halved first, or the widest possible range would overflow.
            let half = high / 2.0 - low / 2.0;
            let share = match half > 0.0 {
                true => (number / 2.0 - low / 2.0) / half,
                false => 0.5,
            };
            // Rust: turning a float into a whole number keeps it in range by itself.
            colors[(share.clamp(0.0, 1.0) * last).round() as usize]
        };
        Self {
            column,
            group: vec![0; numbers.len()],
            own: numbers.iter().map(color).collect(),
            ramp: (low <= high).then_some(Ramp {
                low,
                high,
                is_time,
                has_missing: numbers.contains(&None),
            }),
            ..Self::default()
        }
    }

    /// Use colors that someone chose for some of the groups. A blank name is for the rest.
    pub fn choose(&mut self, chosen: &BTreeMap<String, [u8; 3]>) {
        for (name, color) in self.groups.iter().zip(&mut self.colors) {
            if let Some(own) = chosen.get(name) {
                *color = *own;
            }
        }
        self.rest = chosen.get("").copied();
    }

    /// Color by what's different between two versions. What stayed the same is
    /// gray.
    pub fn by_change(compared: &Compared) -> Self {
        let fates = compared.diff.fates.iter();
        let place = |fate: &Fate| match fate {
            Fate::Appeared => 0,
            Fate::Gone => 1,
            Fate::Updated => 2,
            Fate::Same | Fate::Absent => CHANGES.len() as u16,
        };
        let mut group: Vec<u16> = fates.map(place).collect();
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
            colors: (0..CHANGES.len()).map(palette::color).collect(),
            group,
            ..Self::default()
        }
    }

    /// The group a node is in, if it has a color of its own.
    pub fn name_of(&self, node: u32) -> Option<&str> {
        self.groups.get(self.group_of(node)).map(String::as_str)
    }

    /// The nodes have other values now. What each color stands for stays.
    pub fn follow(&mut self, network: &Network) {
        if !self.own.is_empty() {
            return;
        }
        let Some(Values::Text(values)) = self.column.map(|c| &network.columns[c].values) else {
            return;
        };
        let place: HashMap<&str, u16> = self.groups.iter().map(String::as_str).zip(0..).collect();
        let other = self.groups.len() as u16;
        self.group = values.map(|v| place.get(v).copied().unwrap_or(other));
    }

    /// A node's place in `groups`; past the end if it has no color of its own.
    pub fn group_of(&self, node: u32) -> usize {
        self.group[node as usize] as usize
    }

    /// A node's color.
    pub fn of(&self, node: u32) -> [u8; 3] {
        let own = self.own.get(node as usize).copied();
        own.unwrap_or_else(|| self.of_group(self.group_of(node)))
    }

    /// The color of one of `groups`; past the end is the rest.
    pub fn of_group(&self, group: usize) -> [u8; 3] {
        let rest = self.rest.unwrap_or(OTHER);
        self.colors.get(group).copied().unwrap_or(rest)
    }
}

/// The colors of all nodes, as the tools for their appearance decide them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paint {
    /// What each tool that decides colors does.
    pub layers: Vec<Coloring>,
    /// Which of those decides about each node, or one past the end. Later tools go over
    /// earlier ones.
    layer: Vec<u16>,
}

impl Paint {
    /// Put these over each other, each on some of the nodes.
    pub fn new(nodes: usize, layers: Vec<(Coloring, &[bool])>) -> Self {
        let mut layer = vec![layers.len() as u16; nodes];
        for (i, (_, within)) in (0u16..).zip(&layers) {
            let all = layer.iter_mut().zip(*within);
            all.filter(|(_, is_in)| **is_in)
                .for_each(|(layer, _)| *layer = i);
        }
        let layers = layers.into_iter().map(|(coloring, _)| coloring).collect();
        Self { layers, layer }
    }

    /// Which of the layers decides about a node.
    pub fn layer_of(&self, node: u32) -> Option<usize> {
        let layer = *self.layer.get(node as usize)? as usize;
        (layer < self.layers.len()).then_some(layer)
    }

    /// A node's color. It's gray if no tool decides about it.
    pub fn of(&self, node: u32) -> [u8; 3] {
        self.layer_of(node)
            .map_or(OTHER, |layer| self.layers[layer].of(node))
    }

    /// Whether a tool shows what's different between two versions.
    pub fn is_by_change(&self) -> bool {
        self.layers.iter().any(|layer| layer.by_change)
    }

    /// The colors for the values of a column, if a tool goes by that.
    pub fn by_column(&self, column: usize) -> Option<&Coloring> {
        self.layers.iter().find(|l| l.column == Some(column))
    }
}

/// A color written as six hexadecimal digits, perhaps after a `#`. Blank is gray.
fn read_color(text: &str) -> Option<[u8; 3]> {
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

/// A dot in a color.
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
    fn numbers_run_from_low_to_high() {
        let g = Gradient::default();
        let numbers = [Some(5.0), None, Some(15.0), Some(10.0)];
        let c = Coloring::by_numbers(Some(0), &numbers, (5.0, 15.0), false, &g);
        let colors = [0, 1, 2, 3].map(|n| c.of(n));
        assert_eq!((colors[0], colors[2]), (g.color(0.0), g.color(1.0)));
        assert_eq!(colors[1], OTHER);
        assert!(colors[3] != colors[0] && colors[3] != colors[2]);
        let ramp = c.ramp.unwrap();
        assert!(ramp.has_missing && !ramp.is_time);
        // With nothing known, or all the same, there's no range.
        let none = (f64::INFINITY, f64::NEG_INFINITY);
        assert_eq!(
            Coloring::by_numbers(None, &[None], none, false, &g).ramp,
            None
        );
        let same = Coloring::by_numbers(None, &[Some(3.0)], (3.0, 3.0), false, &g);
        assert_eq!(same.of(0), g.table()[128]);
    }

    #[test]
    fn measures_come_first_if_there_are_no_groups() {
        let mut n = network(&["a", "b"]);
        let mut add = |name: &str, numbers: [f64; 2]| {
            n.columns.push(Column {
                name: name.into(),
                values: Values::Number(numbers.map(Some).to_vec()),
            });
        };
        add("id", [7.0, 8.0]);
        add("lat", [1.5, 2.5]);
        add("lon", [3.5, 4.5]);
        add("temp", [20.0, 21.5]);
        assert_eq!(best_measure(&n, Some((2, 3))), Some(4));
        assert_eq!(best_measure(&n, None), Some(2));
        n.columns.truncate(2);
        assert_eq!(best_measure(&n, None), None);
    }

    #[test]
    fn colors_can_be_chosen() {
        let mut c = Coloring::new(&network(&["b", "a", "b", ""]), Some(0));
        let usual = c.of(1);
        let chosen = [("b", [1, 2, 3]), ("", [4, 5, 6]), ("gone", [7, 8, 9])];
        c.choose(&chosen.map(|(name, color)| (name.to_string(), color)).into());
        assert_eq!(
            [0, 1, 2, 3].map(|n| c.of(n)),
            [[1, 2, 3], usual, [1, 2, 3], [4, 5, 6]]
        );
    }

    #[test]
    fn the_commonest_values_get_colors() {
        let c = Coloring::new(&network(&["b", "a", "b", "", "c", "a", "b"]), Some(0));
        assert_eq!(c.groups, ["b", "a", "c"]);
        assert_eq!(c.of(0), COLORS[0]);
        assert_eq!(c.of(5), COLORS[1]);
        assert_eq!(c.of(3), OTHER, "unknown");
        assert!(c.others);
    }

    #[test]
    fn colors_can_be_in_the_data() {
        let c = Coloring::new(&network(&["ff8000", "#0000Ff", "", "ff8000"]), Some(0));
        assert_eq!(c.of(0), [255, 128, 0]);
        assert_eq!((c.of(1), c.of(2)), ([0, 0, 255], OTHER));
        assert!(c.groups.is_empty() && !c.others);
        // One word that isn't a color makes it ordinary text.
        let c = Coloring::new(&network(&["ff8000", "orange"]), Some(0));
        assert_eq!(c.groups.len(), 2);
        assert_eq!(Coloring::new(&network(&["", ""]), Some(0)).own.len(), 0);
    }

    #[test]
    fn too_many_values_share_gray() {
        let values: Vec<String> = (0..palette::MOST + 5).map(|i| format!("{i:04}")).collect();
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        let c = Coloring::new(&network(&values), Some(0));
        assert_eq!(c.groups.len(), palette::MOST);
        assert_eq!(c.of(23), COLORS[23]);
        assert_eq!(c.of(300), palette::color(300));
        assert_eq!(c.of(palette::MOST as u32), OTHER);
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
    fn later_tools_paint_over_earlier_ones() {
        let network = network(&["a", "b", "a"]);
        let red = Coloring::plain(&network, [255, 0, 0]);
        let by_kind = Coloring::new(&network, Some(0));
        let paint = Paint::new(
            3,
            vec![
                (by_kind, &[true, true, false]),
                (red, &[false, true, false]),
            ],
        );
        assert_eq!(
            [0, 1, 2].map(|n| paint.of(n)),
            [COLORS[0], [255, 0, 0], OTHER]
        );
        assert_eq!((paint.layer_of(1), paint.layer_of(2)), (Some(1), None));
        assert!(paint.by_column(0).is_some() && !paint.is_by_change());
        assert_eq!(
            Paint::default().of(2),
            OTHER,
            "before any tool was worked out"
        );
    }

    #[test]
    fn no_column_is_all_gray() {
        for column in [None, Some(5)] {
            let c = Coloring::new(&network(&["a"]), column);
            assert_eq!((c.of(0), c.groups.len(), c.others), (OTHER, 0, false));
        }
    }
}
