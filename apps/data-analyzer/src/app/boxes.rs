//! The node graph: boxes that filter nodes, and the wires between them. What they mean
//! is up to [`da_analysis::filter`]; this draws them and applies the result.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use da_analysis::extract::Convert;
use da_analysis::filter::{
    Analysis, Appearance, ColorBy, Combine, Effect, Field, Filter, Follow, Grow, Outcome, Placed,
    Search, Show, SizeBy, Step, Test, These, Where, Wire, World,
};
use da_analysis::layers::Toward;
use da_analysis::linking::Linker;
use da_core::{Kind, Network, Summary, Values};
use eframe::egui::{self, emath::TSTransform};
use egui_snarl::ui::{
    AnyPins, BackgroundPattern, PinInfo, PinWireInfo, SnarlPin, SnarlStyle, SnarlViewer,
    SnarlWidget, WireLayer,
};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};

use super::analyses::{self, Listed, Nodes};
use super::fourth::window;
use super::histories;
use super::linkers;
use super::looks::{Controls, Looks, Wish};
use super::panel::closing_title;
use super::tidy::{snap, tidy};
use super::words::with_commas;
use super::work::{Tab, any_size};
use super::{App, scroll_both_ways};
use super::{details, older};
use crate::color::{COLORS, Paint};
use crate::dataset::Dataset;
use crate::links::{HAS_HISTORY, HAS_LINKS};

/// How far apart boxes in a row are put.
const APART: f32 = 290.0;
/// About how much room most boxes take.
const BOX: egui::Vec2 = egui::vec2(250.0, 125.0);
/// Those with many settings take more.
const TALL_BOX: egui::Vec2 = egui::vec2(345.0, 175.0);
/// Filters also say how nodes look.
const FILTER_BOX: egui::Vec2 = egui::vec2(400.0, 205.0);
/// The one with a list of columns.
const TABLE_BOX: egui::Vec2 = egui::vec2(560.0, 370.0);
/// The one with a list of folders.
const FOLDER_BOX: egui::Vec2 = egui::vec2(380.0, 290.0);
/// Tools list a few results.
const TOOL_BOX: egui::Vec2 = egui::vec2(345.0, 200.0);
/// The one that everything begins with.
const DATA_BOX: egui::Vec2 = egui::vec2(230.0, 110.0);
/// Those with a timeline.
const WIDE_BOX: egui::Vec2 = egui::vec2(545.0, 230.0);
/// The only sign in a project of boxes for settings, which older ones don't have.
const HAS_SETTINGS: &str = "node graph has settings";
/// The same for tools.
const HAS_TOOLS: &str = "node graph has tools";
/// The same for the folders of a repository.
const HAS_FOLDERS: &str = "node graph has folders";
/// The same for boxes that each decide how some nodes look.
pub(super) const HAS_APPEARANCE: &str = "node graph has appearance";
/// What a project says if boxes are where someone put them.
const BY_HAND: &str = "node graph by hand";
/// Where a box has its first dot on the left, from its corner.
const FIRST_DOT: egui::Vec2 = egui::vec2(12.0, 40.0);
/// Boxes can grow by this much before they have to make room for each other.
const SLACK: f32 = 30.0;
/// What a project says if a tool found something.
const FOUND: [(&str, Analysis); 4] = [
    ("communities", Analysis::Communities),
    ("key nodes 0", Analysis::KeyNodes),
    ("odd by", Analysis::Odd),
    ("layers 0", Analysis::Dependencies),
];
/// How much taller each further test makes a filter.
const MORE_ROOM: f32 = 75.0;
/// How far apart the faint lines behind the boxes are. A multiple of the grid that boxes
/// snap to.
const GRID_LINES: f32 = 100.0;
/// How small the boxes can get. Too small to read, but then dozens of them still fit.
const SMALLEST: f32 = 0.1;
/// Fit the boxes again when their panel grows or shrinks by this much at once.
const MUCH_LARGER: f32 = 150.0;
/// The same for boxes that keep themselves in order, since they were last put there.
const RESIZED: f32 = 40.0;
/// Changes within this time of each other are undone together.
const TOGETHER: Duration = Duration::from_millis(1_000);
/// Most changes that can be undone.
const MOST_UNDO: usize = 100;
/// Most values to choose from in a list.
const MOST_VALUES: usize = 40;

/// The boxes, and what came of them.
pub(super) struct Boxes {
    snarl: Snarl<Step>,
    /// The colors that boxes give to the nodes they pass on.
    colors: HashMap<NodeId, [u8; 3]>,
    /// Whether they have any effect.
    pub on: bool,
    /// How many nodes come out of each box, or what's wrong with it.
    outcomes: HashMap<NodeId, Result<usize, String>>,
    /// The nodes that come out of each box that looks inside files.
    passed: HashMap<NodeId, Vec<bool>>,
    /// Begin typing in the first of those when it's drawn next.
    focus_search: bool,
    /// What the outcomes were worked out from.
    from: Option<Basis>,
    /// How everything was before each change.
    undo: Vec<Before>,
    last: Filter,
    /// Unknown until everything has settled, after opening something or undoing.
    last_looks: Option<Looks>,
    changed: Instant,
    /// From places among the boxes to places on screen.
    to_screen: TSTransform,
    canvas: egui::Rect,
    /// Bring all boxes into view when they're drawn next.
    fit: bool,
    /// Boxes are where someone put them, so they're not to be tidied.
    by_hand: bool,
    /// How large each box is, once it was drawn.
    sizes: HashMap<NodeId, egui::Vec2>,
    /// How large they were when they were last brought into view.
    fitted: HashMap<NodeId, egui::Vec2>,
    /// How much room there was then.
    fitted_to: egui::Vec2,
    /// Where boxes that are being dragged would be without the grid.
    loose: HashMap<NodeId, egui::Pos2>,
    /// Where lists in boxes are on screen. Those scroll by themselves.
    lists: Vec<egui::Rect>,
    /// Where a menu was opened or a wire let go, among the boxes. New boxes go there.
    menu_at: egui::Pos2,
    /// The wire whose menu is open, and where that is on screen.
    wire_clicked: Option<(OutPinId, InPinId, egui::Pos2)>,
    /// Boxes that only make sense for what's open, such as its languages.
    pub offers: Vec<Step>,
    /// The boxes that decide colors, in the order of the layers of the app's `Paint`.
    pub painted: Vec<NodeId>,
}

/// Something chosen from the menu of a box or wire.
enum Change {
    /// Put a box into a wire.
    IntoWire(OutPinId, InPinId, Step),
    /// Put a box after this one.
    Beside(NodeId, Step),
    /// Take out a wire.
    Cut(OutPinId, InPinId),
}

/// How the boxes were before a change.
struct Before {
    filter: Filter,
    looks: Option<Looks>,
    by_hand: bool,
}

/// Something picked from a list elsewhere in the window, to see only that.
#[derive(Clone, Debug)]
pub(super) enum Pick {
    /// A folder's path.
    Folder(String),
    /// The column with communities, and one of them.
    Community(String, String),
    /// The names of nodes that all need each other.
    Circle(Vec<String>),
    /// The names of nodes that were selected together.
    Chosen(Vec<String>),
    /// What the selected node needs, or what needs it.
    Near(Toward),
}

/// What a list of nodes from a circle is called.
const CIRCLE: &str = "a circle";
/// The same for one that was selected.
const CHOSEN: &str = "a selection";

impl Pick {
    /// The box that does the same.
    fn step(&self) -> Step {
        let column = |name: &str, test, value: &str| {
            Step::Where(Where {
                field: Field::Column(name.into()),
                test,
                value: value.into(),
                ..Where::default()
            })
        };
        match self {
            Self::Folder(path) => Step::Folder(path.clone()),
            Self::Community(name, community) => column(name, Test::Is, community),
            Self::Chosen(names) => Step::These(These {
                what: CHOSEN.into(),
                names: names.clone(),
            }),
            Self::Circle(names) => Step::These(These {
                what: CIRCLE.into(),
                names: names.clone(),
            }),
            Self::Near(toward) => Step::Near(Grow {
                along: match toward {
                    Toward::Needs => Follow::Needs,
                    Toward::NeededBy => Follow::NeededBy,
                },
                steps: 0,
                keep: true,
            }),
        }
    }

    /// Whether a box is for this kind of thing, whichever one it is.
    fn is_kind(&self, step: &Step) -> bool {
        match (self.step(), step) {
            (Step::Where(a), Step::Where(b)) => {
                // One with more tests was made for something else.
                (&a.field, a.test, a.not, &a.more) == (&b.field, b.test, b.not, &b.more)
            }
            (Step::These(a), Step::These(b)) => a.what == b.what,
            (Step::Near(_), Step::Near(_)) | (Step::Folder(_), Step::Folder(_)) => true,
            _ => false,
        }
    }
}

/// Give a filter that replaces another one the same color and size.
fn keep_look(old: &Step, new: &mut Step) {
    if let (Step::Where(old), Step::Where(new)) = (old, new) {
        new.look = old.look.clone();
    }
}

/// Everything that outcomes depend on. If it's the same, so are they.
struct Basis {
    filter: Filter,
    network: Arc<Network>,
    absent: Vec<bool>,
    selected: Vec<u32>,
    pinned: Vec<u32>,
    directed: usize,
    reversed: bool,
    on: bool,
    answers: Arc<HashMap<Search, Outcome>>,
}

impl Basis {
    fn is_same(&self, other: &Self) -> bool {
        // Comparing whole networks would take long, and a changed one is always new.
        Arc::ptr_eq(&self.network, &other.network)
            && Arc::ptr_eq(&self.answers, &other.answers)
            && same_logic(&self.filter, &other.filter)
            && from_the_top(&self.filter) == from_the_top(&other.filter)
            && self.absent == other.absent
            && (&self.selected, &self.pinned) == (&other.selected, &other.pinned)
            && (self.directed, self.reversed, self.on) == (other.directed, other.reversed, other.on)
    }
}

/// The boxes from the highest to the lowest. That can decide which of two gives a node its
/// color.
fn from_the_top(filter: &Filter) -> Vec<usize> {
    let mut order: Vec<usize> = (0..filter.boxes.len()).collect();
    let height = |i: usize| filter.boxes[i].at[1];
    order.sort_by(|&a, &b| height(a).total_cmp(&height(b)));
    order
}

/// Whether two filters do the same, wherever their boxes are.
fn same_logic(a: &Filter, b: &Filter) -> bool {
    let is_same = |(a, b): (&Placed, &Placed)| (&a.step, a.color) == (&b.step, b.color);
    a.wires == b.wires
        && a.boxes.len() == b.boxes.len()
        && a.boxes.iter().zip(&b.boxes).all(is_same)
}

impl Default for Boxes {
    fn default() -> Self {
        Self::new(Filter::usual(), true)
    }
}

impl Boxes {
    fn new(filter: Filter, on: bool) -> Self {
        let snarl = to_snarl(&filter);
        Self {
            colors: colors_in(&snarl, &filter),
            snarl,
            on,
            outcomes: HashMap::new(),
            passed: HashMap::new(),
            focus_search: false,
            from: None,
            undo: Vec::new(),
            last: filter,
            last_looks: None,
            changed: Instant::now(),
            to_screen: TSTransform::IDENTITY,
            canvas: egui::Rect::ZERO,
            fit: true,
            by_hand: false,
            sizes: HashMap::new(),
            fitted: HashMap::new(),
            fitted_to: egui::Vec2::ZERO,
            loose: HashMap::new(),
            lists: Vec::new(),
            menu_at: egui::Pos2::ZERO,
            wire_clicked: None,
            offers: Vec::new(),
            painted: Vec::new(),
        }
    }

    /// How the filter that's there only for that makes nodes look. Others change some of them
    /// on purpose, so this is the one for tools to change. It's added if there is none.
    pub fn first_look(&mut self) -> &mut Appearance {
        let (filter, ids) = self.filter();
        let depths = filter.depths();
        let all = filter.boxes.iter().enumerate();
        let first = all
            .filter_map(|(i, b)| match &b.step {
                Step::Where(test) if b.step.is_passing() => Some((i, test.look.is_same())),
                _ => None,
            })
            // Without a wire, it does nothing.
            .filter(|(i, _)| filter.wires.iter().any(|w| w.to == *i))
            .min_by_key(|&(i, is_same)| (is_same, depths[i]));
        let id = match first {
            Some((i, _)) => ids[i],
            None => self.add_first(Step::Where(Where {
                look: Appearance::first(),
                ..Where::default()
            })),
        };
        match &mut self.snarl[id] {
            Step::Where(test) => &mut test.look,
            _ => unreachable!("it was found or made as one"),
        }
    }

    /// Say how nodes look, for what's from before boxes did.
    pub fn dress(&mut self, color: ColorBy, size: SizeBy) {
        *self.first_look() = Appearance { color, size };
        self.settle();
    }

    /// The boxes as they were saved. If they make no sense, the usual ones.
    pub fn restore(view: &BTreeMap<String, String>) -> Self {
        let filter = view.get("node graph").and_then(|text| older::read(text));
        let on = view.get("node graph on").is_none_or(|v| v != "false");
        let filter = filter.filter(|f| f.check().is_ok());
        let mut boxes = match filter {
            None => Self::default(),
            Some(mut filter) => {
                if !view.contains_key(HAS_SETTINGS) {
                    filter.add_settings();
                }
                let mut boxes = Self::new(filter, on);
                // Older projects don't say, so leave their boxes alone.
                boxes.by_hand = view.get(BY_HAND).is_none_or(|v| v != "false");
                // Unless some became other boxes, which take more room than there was.
                let is_older = |text: &String| toml::from_str::<Filter>(text).is_err();
                boxes.by_hand &= !view.get("node graph").is_some_and(is_older);
                boxes
            }
        };
        if !view.contains_key(HAS_TOOLS) {
            // What was found was about all nodes then, so these go first.
            let found = FOUND
                .iter()
                .rev()
                .filter(|(key, _)| view.contains_key(*key));
            for (_, analysis) in found {
                boxes.add_first(Step::Analyze(*analysis));
            }
            boxes.last = boxes.filter().0;
        }
        if view.get("arrangement").is_some_and(|a| a == "axes") {
            // In older projects, x, y and z were in a box of their own.
            boxes.make_room(&Step::Layout);
            boxes.last = boxes.filter().0;
        }
        boxes
    }

    /// Have a box to choose a folder in, unless a project was saved without.
    pub fn have_folders(&mut self, view: &BTreeMap<String, String>) {
        let is_there = self.snarl.nodes().any(|s| matches!(s, Step::Folder(_)));
        if !is_there && !view.contains_key(HAS_FOLDERS) {
            self.add_first(Step::Folder(String::new()));
            self.settle();
        }
    }

    /// The boxes with their colors, and which is which.
    fn filter(&self) -> (Filter, Vec<NodeId>) {
        let (mut filter, ids) = to_filter(&self.snarl);
        for (b, id) in filter.boxes.iter_mut().zip(&ids) {
            b.color = self.colors.get(id).copied();
        }
        (filter, ids)
    }

    /// Write down the boxes, unless they're as they always start.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        // Without any, there shouldn't be links when it's opened again.
        put(HAS_LINKS, "true".into());
        put(HAS_HISTORY, "true".into());
        put(HAS_APPEARANCE, "true".into());
        let (mut filter, _) = self.filter();
        if !self.by_hand {
            // Where they are then depends on the window, which is no change to save.
            filter.boxes.iter_mut().for_each(|b| b.at = [0.0; 2]);
            if same_logic(&filter, &Filter::usual()) {
                return;
            }
        }
        if let Ok(text) = toml::to_string(&filter) {
            put("node graph", text);
            put("node graph on", self.on.to_string());
            put(HAS_SETTINGS, "true".into());
            put(HAS_TOOLS, "true".into());
            put(HAS_FOLDERS, "true".into());
            put(BY_HAND, self.by_hand.to_string());
        }
    }

    /// The filters right before the result, last one first, and where that is. Only
    /// results that leave nodes out count.
    fn last_filters(&self) -> (Vec<NodeId>, Option<NodeId>) {
        let is_end = |step: &Step| matches!(step, Step::Show(Show::FadeRest | Show::HideRest));
        let mut ends = self.snarl.nodes_ids_data();
        let end = ends.find(|(_, b)| is_end(&b.value)).map(|(id, _)| id);
        let before = |mut node| {
            // Boxes that let everything through make no difference.
            loop {
                let wires = self.snarl.in_pin(InPinId { node, input: 0 }).remotes;
                // Where several come together, each decides only about a part.
                let [OutPinId { node: from, .. }] = wires[..] else {
                    return None;
                };
                node = from;
                let step = &self.snarl[node];
                // Without a folder, one can still be chosen there.
                if !step.is_passing() || matches!(step, Step::Folder(_)) {
                    break;
                }
            }
            let is_filter = matches!(
                self.snarl[node],
                Step::Where(_) | Step::Search(_) | Step::These(_) | Step::Near(_) | Step::Folder(_)
            );
            is_filter.then_some(node)
        };
        let filters = std::iter::successors(end.and_then(before), |&node| before(node));
        (filters.collect(), end)
    }

    /// Whether something picked from a list is one of the last filters.
    pub fn is_picked(&self, pick: &Pick) -> bool {
        if !self.on {
            return false;
        }
        self.last_filters().0.iter().any(|&b| {
            let mut step = pick.step();
            keep_look(&self.snarl[b], &mut step);
            self.snarl[b] == step
        })
    }

    /// The box for a kind of thing, if there is one and it's in use.
    fn box_for(&self, kind: &Pick) -> Option<&Step> {
        let (filters, _) = self.last_filters();
        let mut steps = filters.into_iter().map(|b| &self.snarl[b]);
        steps.find(|step| self.on && kind.is_kind(step))
    }

    /// The folder that was picked.
    #[cfg(test)]
    pub fn picked_folder(&self) -> Option<&str> {
        match self.box_for(&Pick::Folder(String::new()))? {
            Step::Folder(path) => Some(path).filter(|p| !p.is_empty()).map(String::as_str),
            _ => None,
        }
    }

    /// The nodes of the circle that was picked.
    pub fn picked_circle(&self) -> Option<&[String]> {
        match self.box_for(&Pick::Circle(Vec::new()))? {
            Step::These(these) => Some(&these.names),
            _ => None,
        }
    }

    /// Filter by something picked from a list: change the box for that kind of thing,
    /// or add one. Picking the same again takes it out.
    pub fn pick(&mut self, pick: &Pick) {
        if self.is_picked(pick) {
            self.unpick(pick);
            return;
        }
        self.on = true;
        let mut step = pick.step();
        let (filters, end) = self.last_filters();
        if let Some(&old) = filters.iter().find(|&&b| pick.is_kind(&self.snarl[b])) {
            keep_look(&self.snarl[old], &mut step);
            self.snarl[old] = step;
            return;
        }
        let end = end.unwrap_or_else(|| {
            let boxes = self.snarl.nodes_pos().map(|(at, _)| at.y);
            let below = boxes.reduce(f32::max).map_or(0.0, |y| y + BOX.y + 25.0);
            let at = egui::pos2(APART, below);
            self.snarl.insert_node(at, Step::Show(Show::FadeRest))
        });
        self.insert_before(end, step);
    }

    /// Take out the box for this kind of thing. The one for folders stays, for the next.
    pub fn unpick(&mut self, pick: &Pick) {
        let (filters, _) = self.last_filters();
        let found = filters.into_iter().find(|&b| pick.is_kind(&self.snarl[b]));
        let Some(node) = found else { return };
        match &mut self.snarl[node] {
            Step::Folder(path) => path.clear(),
            _ => self.take_out(node),
        }
    }

    /// Put a box right before another one. It takes over all wires that led there.
    fn insert_before(&mut self, end: NodeId, step: Step) -> NodeId {
        let input = |node| InPinId { node, input: 0 };
        let at = self.snarl.get_node_info(end).map(|b| b.pos);
        let at = at.unwrap_or(egui::Pos2::ZERO);
        let wires = self.snarl.in_pin(input(end)).remotes;
        let width = step_width(&step);
        let node = self.snarl.insert_node(at, step);
        if let Some(end) = self.snarl.get_node_info_mut(end) {
            end.pos.x += width;
        }
        for wire in wires {
            self.snarl.disconnect(wire, input(end));
            self.snarl.connect(wire, input(node));
        }
        self.snarl.connect(OutPinId { node, output: 0 }, input(end));
        self.fit = true;
        node
    }

    /// Put a box into the wire between `from` and `to`. Without `to`, it takes over every
    /// wire that leaves there.
    fn inject(&mut self, from: OutPinId, to: Option<InPinId>, step: Step) {
        let info = |id| self.snarl.get_node_info(id);
        let Some((left, before)) = info(from.node).map(|b| (b.pos, step_width(&b.value))) else {
            return;
        };
        let targets = match to {
            Some(to) => vec![to],
            None => self.snarl.out_pin(from).remotes,
        };
        let next = targets.iter().filter_map(|to| info(to.node));
        let next = next.map(|b| b.pos).reduce(egui::Pos2::min);
        let mut at = left + egui::vec2(before, 0.0);
        match next {
            Some(next) if next.x > left.x => {
                // Move what comes after along, if there isn't room.
                let missing = at.x + step_width(&step) - next.x;
                if missing > 0.0 {
                    let mut moved = self.after(from.node);
                    // Unless it's on another wire.
                    let reached: HashSet<NodeId> = targets
                        .iter()
                        .flat_map(|to| self.after(to.node).into_iter().chain([to.node]))
                        .collect();
                    moved.retain(|id| reached.contains(id));
                    for id in moved {
                        if let Some(b) = self.snarl.get_node_info_mut(id) {
                            b.pos.x += missing;
                        }
                    }
                }
            }
            // The wire goes back to the left, to the next row perhaps.
            Some(next) => at = snap(left + (next - left) / 2.0),
            None => {}
        }
        let node = self.snarl.insert_node(at, step);
        for to in targets {
            self.snarl.disconnect(from, to);
            self.snarl.connect(OutPinId { node, output: 0 }, to);
        }
        self.snarl.connect(from, InPinId { node, input: 0 });
        self.fit = true;
    }

    /// Put a box after this one, or before it if nothing comes out of it.
    fn inject_beside(&mut self, node: NodeId, step: Step) {
        let has_output = match self.snarl.get_node(node) {
            Some(step) => step.has_output(),
            None => return,
        };
        if has_output {
            self.inject(OutPinId { node, output: 0 }, None, step);
        } else {
            self.insert_before(node, step);
        }
    }

    /// Do what was chosen from the menu of a box or wire.
    fn change(&mut self, change: Change) {
        match change {
            Change::IntoWire(from, to, step) => self.inject(from, Some(to), step),
            Change::Beside(node, step) => self.inject_beside(node, step),
            Change::Cut(from, to) => {
                self.snarl.disconnect(from, to);
            }
        }
    }

    /// The menu of a wire that was right-clicked.
    fn wire_menu(&mut self, ui: &egui::Ui) {
        let Some((from, to, at)) = self.wire_clicked else {
            return;
        };
        let (mut open, mut chosen) = (true, None);
        egui::Popup::new(
            egui::Id::unique("wire menu"),
            ui.ctx().clone(),
            at,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_bool(&mut open)
        .show(|ui| {
            if let Some(step) = choose_injected(ui, &self.snarl, &self.offers) {
                chosen = Some(Change::IntoWire(from, to, step));
            }
            if ui.button("Delete").clicked() {
                chosen = Some(Change::Cut(from, to));
            }
        });
        if !open || chosen.is_some() {
            self.wire_clicked = None;
        }
        if let Some(change) = chosen {
            self.change(change);
        }
    }

    /// Notice changes, so they can be undone.
    fn remember(&mut self, filter: &Filter, looks: Option<Looks>) {
        let same_looks = self.last_looks.is_none() || looks == self.last_looks;
        if !same_logic(filter, &self.last) || !same_looks {
            // Typing a word is one change, but a new box is always one of its own.
            let is_new = filter.boxes.len() != self.last.boxes.len()
                || filter.wires != self.last.wires
                || self.changed.elapsed() > TOGETHER;
            if is_new {
                self.keep_for_undo();
            }
            self.changed = Instant::now();
        }
        self.last.clone_from(filter);
        self.last_looks = looks;
    }

    /// Remember how things were at the last look, to go back to.
    fn keep_for_undo(&mut self) {
        self.undo.push(Before {
            filter: self.last.clone(),
            looks: self.last_looks.clone(),
            by_hand: self.by_hand,
        });
        if self.undo.len() > MOST_UNDO {
            self.undo.remove(0);
        }
    }

    /// Put the boxes in order, and keep them like that until one is moved.
    fn tidy_up(&mut self) {
        // Moves aren't noticed by themselves.
        self.last = self.filter().0;
        self.keep_for_undo();
        self.by_hand = false;
        self.fit = true;
    }

    /// About how large a box is.
    fn size_of(&self, id: NodeId) -> egui::Vec2 {
        let known = self.sizes.get(&id).copied();
        known.unwrap_or_else(|| room_for(&self.snarl[id]))
    }

    /// Get ready to bring all boxes into view: put them in order first, unless someone
    /// did that by hand.
    fn prepare_fit(&mut self) {
        let (filter, ids) = self.filter();
        let sizes: Vec<egui::Vec2> = ids.iter().map(|id| self.size_of(*id)).collect();
        if !self.by_hand {
            let places = tidy(&sizes, &filter.depths(), self.canvas.size());
            for (id, at) in ids.iter().zip(places) {
                if let Some(b) = self.snarl.get_node_info_mut(*id) {
                    b.pos = at;
                }
            }
        }
        self.fitted = ids.into_iter().zip(sizes).collect();
        self.fitted_to = self.canvas.size();
    }

    /// Keep boxes on the grid while they're dragged. `before` is where they were drawn.
    fn keep_on_grid(&mut self, before: &HashMap<NodeId, egui::Pos2>, is_held: bool) {
        for (id, old) in before {
            let Some(b) = self.snarl.get_node_info_mut(*id) else {
                continue;
            };
            if b.pos != *old {
                // Small steps add up here, or none would ever reach the next line.
                let loose = self.loose.entry(*id).or_insert(*old);
                *loose += b.pos - *old;
                b.pos = snap(*loose);
                self.by_hand = true;
            }
        }
        if !is_held {
            self.loose.clear();
        }
    }

    /// Take back the last change. Returns the settings to go back to.
    fn undo(&mut self) -> Option<Looks> {
        let Before {
            filter,
            looks,
            by_hand,
        } = self.undo.pop()?;
        self.by_hand = by_hand;
        self.fit |= filter.boxes.len() != self.last.boxes.len();
        self.snarl = to_snarl(&filter);
        self.colors = colors_in(&self.snarl, &filter);
        self.wire_clicked = None;
        // Numbers of boxes may stand for others now.
        self.sizes.clear();
        self.last = filter;
        // Going back is no change to undo.
        self.last_looks = None;
        looks
    }

    /// Put a box right after the data, before anything is left out.
    pub fn add_first(&mut self, step: Step) -> NodeId {
        let mut boxes = self.snarl.nodes_ids_data();
        let start = boxes.find(|(_, b)| b.value == Step::Data);
        let Some((mut start, mut at)) = start.map(|(id, b)| (id, b.pos)) else {
            return self.add(step);
        };
        let mut from = OutPinId {
            node: start,
            output: 0,
        };
        // After those that make links, which shouldn't change with what's looked at. A
        // history comes before all of them.
        let is_history = matches!(step, Step::History(_));
        while let [to] = self.snarl.out_pin(from).remotes[..]
            && !is_history
            && matches!(self.snarl[to.node], Step::Link(_) | Step::History(_))
            && self.snarl.in_pin(to).remotes.len() == 1
        {
            start = to.node;
            from.node = start;
            if let Some(b) = self.snarl.get_node_info(start) {
                at = b.pos;
            }
        }
        let width = step_width(&step);
        for id in self.after(start) {
            if let Some(b) = self.snarl.get_node_info_mut(id) {
                b.pos.x += width;
            }
        }
        let right = step_width(&self.snarl[start]).max(240.0);
        let node = self.snarl.insert_node(at + egui::vec2(right, 0.0), step);
        for to in self.snarl.out_pin(from).remotes {
            self.snarl.disconnect(from, to);
            self.snarl.connect(OutPinId { node, output: 0 }, to);
        }
        self.snarl.connect(from, InPinId { node, input: 0 });
        self.fit = true;
        node
    }

    /// What each box for it looks for inside files.
    pub fn searches(&self) -> Vec<Search> {
        let searches = self.snarl.nodes().filter_map(|step| match step {
            Step::Search(search) => Some(search.clone()),
            _ => None,
        });
        searches.collect()
    }

    /// What this box looks for inside files, if that's what it does.
    pub fn search_in(&self, node: NodeId) -> Option<&Search> {
        match self.snarl.get_node(node)? {
            Step::Search(search) => Some(search),
            _ => None,
        }
    }

    /// The nodes that come out of a box that looks inside files.
    pub fn passed(&self, node: NodeId) -> Option<&Vec<bool>> {
        self.passed.get(&node)
    }

    /// Have a box to look inside files, ready to type in.
    pub fn start_search(&mut self) {
        if self.searches().is_empty() {
            self.add(Step::Search(Search::default()));
        }
        (self.on, self.focus_search, self.fit) = (true, true, true);
    }

    /// Whether there's a box that does exactly this.
    pub fn has_step(&self, step: &Step) -> bool {
        has(&self.snarl, step)
    }

    /// Have a box for a tool.
    pub fn add_tool(&mut self, analysis: Analysis) {
        if !self.has_tool(analysis) {
            self.add(Step::Analyze(analysis));
        }
    }

    pub fn has_tool(&self, analysis: Analysis) -> bool {
        has(&self.snarl, &Step::Analyze(analysis))
    }

    /// Every box that leads to a tool's box, directly or through others.
    fn before_tool(&self, analysis: Analysis) -> HashSet<NodeId> {
        let step = Step::Analyze(analysis);
        let boxes = self.snarl.nodes_ids_data();
        let at = boxes.filter(|(_, b)| b.value == step).map(|(id, _)| id);
        let mut open: Vec<NodeId> = at.collect();
        let mut found = HashSet::new();
        while let Some(node) = open.pop() {
            for input in 0..self.snarl[node].inputs() {
                let wires = self.snarl.in_pin(InPinId { node, input }).remotes;
                let from = wires.iter().map(|from| from.node);
                open.extend(from.filter(|&from| found.insert(from)));
            }
        }
        found
    }

    /// Whether a tool can run by itself whenever what it works on changes. Not if that
    /// may depend on what it finds, or it could go on forever. `groups` is the column
    /// that odd ones are compared by, and `maker` says which tool a column is from.
    pub fn settles(
        &self,
        analysis: Analysis,
        groups: Option<&str>,
        maker: impl Fn(&str) -> Option<Analysis>,
    ) -> bool {
        let before = self.before_tool(analysis);
        let tests = before.iter().filter_map(|&node| match &self.snarl[node] {
            Step::Where(test) => Some(test.tests()),
            _ => None,
        });
        let tested = tests.flatten().filter_map(|test| match &test.field {
            Field::Column(name) => Some(name.as_str()),
            _ => None,
        });
        let groups = groups.filter(|_| analysis == Analysis::Odd);
        let mut makers = tested.chain(groups).filter_map(maker);
        // Results of tools that come first are known before this one runs.
        makers.all(|from| {
            let step = Step::Analyze(from);
            from != analysis
                && (!self.has_tool(from) || before.iter().any(|&b| self.snarl[b] == step))
        })
    }

    /// Every column that boxes turn into something else, and into what.
    pub fn conversions(&self) -> Vec<(Convert, String)> {
        let tables = self.snarl.nodes().filter_map(|step| match step {
            Step::Table(columns) => Some(columns),
            _ => None,
        });
        let all = tables.flatten().map(|(name, how)| (*how, name.clone()));
        let mut all: Vec<_> = all.collect();
        // Two boxes can do the same.
        all.sort();
        all.dedup();
        all
    }

    /// Make room for all that a box can show, if what comes after is too near.
    pub fn make_room(&mut self, step: &Step) {
        let mut boxes = self.snarl.nodes_ids_data();
        let found = boxes.find(|(_, b)| b.value == *step);
        let Some((found, left)) = found.map(|(id, b)| (id, b.pos.x)) else {
            return;
        };
        let after = self.after(found);
        let places = after.iter().filter_map(|&id| self.snarl.get_node_info(id));
        let next = places.map(|b| b.pos.x).reduce(f32::min);
        let missing = next.map_or(0.0, |x| left + step_width(step) - x);
        if missing <= 0.0 {
            return;
        }
        for id in after {
            if let Some(b) = self.snarl.get_node_info_mut(id) {
                b.pos.x += missing;
            }
        }
        self.fit = true;
    }

    /// Count the boxes as they are now as nothing to undo.
    pub fn settle(&mut self) {
        self.last = self.filter().0;
    }

    /// Have a box for the fourth axis, and bring it into view.
    pub fn add_fourth_axis(&mut self) {
        if !has(&self.snarl, &Step::FourthAxis) {
            self.add(Step::FourthAxis);
        }
        self.fit = true;
    }

    /// All boxes that a box leads to, directly or through others.
    fn after(&self, node: NodeId) -> HashSet<NodeId> {
        let mut found = HashSet::new();
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            let next = self.snarl.out_pin(OutPinId { node, output: 0 }).remotes;
            let next = next.iter().map(|to| to.node);
            open.extend(next.filter(|&to| found.insert(to)));
        }
        found
    }

    /// Take out a box. If it's in the middle of a row, those beside it get joined.
    fn take_out(&mut self, node: NodeId) {
        let Some(taken) = self.snarl.get_node_info(node) else {
            return;
        };
        let (step, left) = (&taken.value, taken.pos.x);
        let width = step_width(step);
        if step.inputs() == 1 && step.has_output() {
            let before = self.snarl.in_pin(InPinId { node, input: 0 }).remotes;
            let after = self.snarl.out_pin(OutPinId { node, output: 0 }).remotes;
            if !before.is_empty() {
                for &to in &after {
                    // A box that keeps everything would drown out the others there.
                    let has_others = self.snarl.in_pin(to).remotes.len() > 1;
                    let joins = |f: &&OutPinId| !(has_others && is_everything(&self.snarl, **f));
                    let from: Vec<OutPinId> = before.iter().filter(joins).copied().collect();
                    for from in from {
                        self.snarl.connect(from, to);
                    }
                }
                // What comes after moves up, to close the gap.
                let next = after.iter().map(|to| self.snarl.get_node_info(to.node));
                let next = next.flatten().map(|b| b.pos.x).reduce(f32::min);
                let gap = next.map_or(0.0, |x| (x - left).clamp(0.0, width));
                for id in self.after(node) {
                    if let Some(b) = self.snarl.get_node_info_mut(id) {
                        b.pos.x -= gap;
                    }
                }
                self.fit = true;
            }
        }
        self.snarl.remove_node(node);
        // Its number may go to another box.
        self.colors.remove(&node);
        self.sizes.remove(&node);
    }

    /// Add a box. One that passes nodes on goes right before the end, if it's clear
    /// where that is; others go in the middle of what's in view.
    fn add(&mut self, step: Step) -> NodeId {
        let ends = self.snarl.nodes_ids_data();
        let mut ends = ends.filter(|(_, b)| matches!(b.value, Step::Show(_)));
        let end = match (ends.next(), ends.next()) {
            (Some((id, _)), None) => Some(id),
            _ => None,
        };
        match end {
            Some(end) if step.inputs() == 1 && step.has_output() => self.insert_before(end, step),
            _ => {
                let middle = self.to_screen.inverse() * self.canvas.center();
                self.snarl.insert_node(middle, step)
            }
        }
    }
}

/// The boxes as egui-snarl draws them.
fn to_snarl(filter: &Filter) -> Snarl<Step> {
    let mut snarl = Snarl::new();
    let insert = |b: &Placed| snarl.insert_node(b.at.into(), b.step.clone());
    let ids: Vec<NodeId> = filter.boxes.iter().map(insert).collect();
    for wire in &filter.wires {
        let from = OutPinId {
            node: ids[wire.from],
            output: 0,
        };
        let to = InPinId {
            node: ids[wire.to],
            input: wire.input,
        };
        snarl.connect(from, to);
    }
    snarl
}

/// The boxes as the analysis knows them, and which each one is on screen.
/// The colors that boxes have, once they're in `snarl`.
fn colors_in(snarl: &Snarl<Step>, filter: &Filter) -> HashMap<NodeId, [u8; 3]> {
    let ids = snarl.node_ids().map(|(id, _)| id);
    let all = ids.zip(&filter.boxes);
    all.filter_map(|(id, b)| Some((id, b.color?))).collect()
}

fn to_filter(snarl: &Snarl<Step>) -> (Filter, Vec<NodeId>) {
    let (mut boxes, mut ids) = (Vec::new(), Vec::new());
    for (id, node) in snarl.nodes_ids_data() {
        boxes.push(Placed::new(node.pos.into(), node.value.clone()));
        ids.push(id);
    }
    let number: HashMap<NodeId, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut wires: Vec<Wire> = snarl
        .wires()
        .map(|(from, to)| Wire {
            from: number[&from.node],
            to: number[&to.node],
            input: to.input,
        })
        .collect();
    // They come in any order, which would look like a change.
    wires.sort_by_key(|w| (w.to, w.input, w.from));
    (Filter { boxes, wires }, ids)
}

impl App {
    /// Work out the boxes again if anything they depend on changed.
    pub(super) fn update_boxes(&mut self) {
        let looks = self.looks();
        let (all_selected, all_pinned) = (self.selected_nodes(), self.pinned_nodes());
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        let (filter, ids) = self.boxes.filter();
        self.boxes.remember(&filter, looks);
        // Working it all out again takes a moment, so only for what makes a difference.
        let uses = |field: Field| {
            filter.boxes.iter().any(|b| match &b.step {
                Step::Where(test) => test.tests().any(|t| t.field == field),
                Step::Near(_) => field == Field::Selected,
                _ => false,
            })
        };
        let basis = Basis {
            pinned: if uses(Field::Pinned) {
                all_pinned
            } else {
                Vec::new()
            },
            selected: if uses(Field::Selected) {
                all_selected
            } else {
                Vec::new()
            },
            network: d.network.clone(),
            absent: d.not_drawn(),
            directed: d.directed_links(),
            reversed: d
                .layering
                .as_ref()
                .map_or(self.links_reversed, |l| l.reversed),
            on: self.boxes.on,
            answers: self.searching.answers(),
            filter,
        };
        // Going back to everything just before there's an answer would flicker.
        let is_like_before = |b: &Basis| {
            Arc::ptr_eq(&b.network, &basis.network) && b.absent == basis.absent && b.on == basis.on
        };
        if self.boxes.from.as_ref().is_some_and(is_like_before) && self.searching.is_nearly_there()
        {
            return;
        }
        if self.boxes.from.as_ref().is_some_and(|b| b.is_same(&basis)) {
            return;
        }
        // Which links there are can't change from version to version by what's shown then, so
        // this goes by all of them at once.
        let whole = d.network_for_places();
        let makings = basis.filter.makings(
            &World {
                network: &whole,
                absent: &vec![false; whole.names.len()],
                selected: &basis.selected,
                pinned: &basis.pinned,
                directed: 0,
                reversed: false,
                answers: &basis.answers,
            },
            |column| d.maker(column).is_some(),
        );
        let mut problems = HashMap::new();
        let mut wanted = Vec::new();
        for (i, making) in makings {
            match making {
                Ok(making) if !wanted.contains(&making) => wanted.push(making),
                Ok(_) => {}
                Err(why) => {
                    problems.insert(ids[i], why);
                }
            }
        }
        self.linking.wanted = Some(wanted);
        let histories = basis.filter.histories().into_iter();
        self.linking.histories = Some(histories.map(String::from).collect());
        let outcomes = basis.filter.evaluate(&World {
            network: &basis.network,
            absent: &basis.absent,
            selected: &basis.selected,
            pinned: &basis.pinned,
            directed: basis.directed,
            reversed: basis.reversed,
            answers: &basis.answers,
        });
        // All that are there counts as everything, whatever let them through.
        let is_all = |nodes: &[bool]| nodes.iter().zip(&basis.absent).all(|(n, a)| n != a);
        let mut wired: HashMap<Analysis, Nodes> = HashMap::new();
        for (b, outcome) in basis.filter.boxes.iter().zip(&outcomes) {
            if let (Step::Analyze(analysis), Ok(nodes)) = (&b.step, outcome) {
                let nodes = (!is_all(nodes)).then(|| nodes.clone());
                wired.insert(*analysis, nodes);
            }
        }
        let boxes = ids.iter().zip(&basis.filter.boxes).zip(&outcomes);
        let passed = boxes.filter_map(|((id, b), outcome)| match (&b.step, outcome) {
            (Step::Search(_), Ok(nodes)) => Some((*id, nodes.clone())),
            _ => None,
        });
        self.boxes.passed = passed.collect();
        let mut looks = basis.filter.looks(&outcomes);
        if !basis.on {
            // What's still there is what's for every node.
            looks.retain(|(_, _, nodes)| is_all(nodes));
        }
        let (painted, paint) = paint(d, &looks, &ids);
        let sizes = looks
            .iter()
            .map(|(_, look, nodes)| (look.size.clone(), nodes.to_vec()));
        let sizes: Vec<(SizeBy, Vec<bool>)> = sizes.collect();
        let is_restyled = paint != self.paint || sizes != d.sizes;
        (self.boxes.painted, self.paint) = (painted, paint);
        if sizes != d.sizes {
            d.sizes = sizes;
            d.resize();
        }
        let effect = Some(basis.filter.effect(&outcomes));
        let effect = effect.filter(|e| basis.on && !e.is_nothing(&basis.absent));
        let effect = effect.unwrap_or_default();
        let count = |nodes: Vec<bool>| nodes.iter().filter(|is_in| **is_in).count();
        let counts = outcomes.into_iter().map(|o| o.map(count));
        self.boxes.outcomes = ids.into_iter().zip(counts).collect();
        for (id, why) in problems {
            self.boxes.outcomes.insert(id, Err(why));
        }
        self.boxes.from = Some(basis);
        if d.effect == effect {
            self.rewire(wired);
            if is_restyled {
                self.recolor();
            }
            return;
        }
        table.passes = if effect.shown.is_empty() && effect.bright.is_empty() {
            Vec::new()
        } else {
            let nodes = 0..d.network.graph.node_count();
            nodes.map(|n| effect.passes(n)).collect()
        };
        d.effect = effect;
        table.update(&d.network);
        self.rewire(wired);
        self.recolor();
    }

    /// The node graph, with buttons above it.
    pub(super) fn graph(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        let Some(looks) = self.looks() else { return };
        let (choices, summaries) = (self.choices(), self.summaries());
        let can_run = self.can_find();
        let mut go_back = None;
        let boxes = &mut self.boxes;
        self.work.bar(ui, |ui| {
            ui.menu_button("Add", |ui| {
                if let Some(step) = choose_step(ui, &boxes.offers, |s| can_add(&boxes.snarl, s)) {
                    match step {
                        // Boxes that come after it can use what it reads.
                        Step::Table(_) | Step::Folder(_) | Step::Link(_) | Step::History(_) => {
                            boxes.add_first(step);
                        }
                        step => {
                            boxes.add(step);
                        }
                    }
                }
            });
            let undo = ui.add_enabled(!busy && !boxes.undo.is_empty(), egui::Button::new("Undo"));
            let typing = ui.ctx().egui_wants_keyboard_input();
            let keys = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
            if undo.clicked() || (!busy && !typing && ui.input_mut(|i| i.consume_shortcut(&keys))) {
                go_back = boxes.undo();
            }
            let hint = "Brings every box into view. Double-clicking the background does too.";
            let fit = ui.add_enabled(
                boxes.snarl.nodes().next().is_some(),
                egui::Button::new("Fit All"),
            );
            if fit.on_hover_text(hint).clicked() {
                boxes.fit = true;
            }
            let hint = "Puts the boxes in order, to suit the room there is. They stay that way \
                        until you move one.";
            if ui.button("Tidy Up").on_hover_text(hint).clicked() {
                boxes.tidy_up();
            }
            ui.checkbox(&mut boxes.on, "Use it")
                .on_hover_text("Uncheck to see every node again, and keep the boxes");
            // Not worth a line of its own, where lines wrap.
            if !ui.layout().main_wrap() {
                let hint = "Drag from dot to dot to connect. Right-click for more.";
                ui.add(egui::Label::new(egui::RichText::new(hint).weak()).truncate());
            }
        });

        // Everything that a tool found, next to the boxes.
        let listed = self.analyses.listed;
        let is_there = |listed: &Listed| match *listed {
            Listed::Tool(analysis) => self.boxes.has_tool(analysis),
            Listed::Search(node) => self.boxes.search_in(node).is_some(),
            Listed::HiddenPairs => self.dataset.as_ref().is_some_and(|d| d.files.is_some()),
            Listed::Pins => self.dataset.is_some(),
            Listed::Problems => self.dataset.as_ref().is_some_and(|d| d.problems.count > 0),
            Listed::Differences => self
                .dataset
                .as_ref()
                .is_some_and(|d| d.compared().is_some()),
        };
        if let Some(listed) = listed.filter(is_there) {
            let (name, width) = match listed {
                Listed::Differences => ("differences", 420.0),
                Listed::HiddenPairs => ("hidden pairs", 420.0),
                Listed::Tool(_) => ("found", 330.0),
                Listed::Pins => ("pins", 330.0),
                Listed::Problems => ("problems", 420.0),
                // Lines of code are long.
                Listed::Search(_) => ("lines", 560.0),
            };
            let room = ui.available_size();
            // Below the boxes if there's more room there.
            let panel = match room.x < room.y * 1.2 {
                true => egui::Panel::bottom((name, "below")).default_size(room.y * 0.4),
                false => egui::Panel::right(name).default_size(width),
            };
            let panel = panel.resizable(true).size_range(0.0..=f32::INFINITY);
            panel.show(ui, |ui| {
                any_size(ui, |ui| match listed {
                    Listed::Tool(analysis) => self.found_list(ui, analysis),
                    Listed::Search(node) => self.lines_found(ui, node),
                    Listed::HiddenPairs => {
                        if closing_title(ui, "Hidden pairs", "Close this list") {
                            self.analyses.listed = None;
                        }
                        self.pairs_list(ui);
                    }
                    Listed::Pins => {
                        if closing_title(ui, "Pins and notes", "Close this list") {
                            self.analyses.listed = None;
                        }
                        self.pins_section(ui);
                    }
                    Listed::Problems => {
                        if closing_title(ui, "To check", "Close this list") {
                            self.analyses.listed = None;
                        }
                        self.problems_list(ui);
                    }
                    Listed::Differences => {
                        if closing_title(ui, "What's different", "Close this list") {
                            self.analyses.listed = None;
                        }
                        scroll_both_ways(ui, |ui| self.compare_section(ui));
                    }
                })
            });
        }

        let legends = self.legends();
        let folders = self.folder_box();
        // What was clicked in there may have changed the boxes.
        let (Some(d), boxes) = (&self.dataset, &mut self.boxes) else {
            return;
        };
        let moment = window(self.timeline.as_ref());
        let were_open = self.legends_open.clone();
        let canvas = ui.available_rect_before_wrap();
        // Filling the window, a list next to it, or not anymore. Dragging an edge goes
        // in smaller steps.
        let change = canvas.size() - boxes.canvas.size();
        let is_resized = change.abs().max_elem() > MUCH_LARGER;
        // Boxes go along with the panel, or they'd stay behind when it moves.
        let shift = canvas.min - boxes.canvas.min;
        boxes.fit |= is_resized || shift.abs().max_elem() > MUCH_LARGER;
        // In order, they also follow an edge that's dragged slowly.
        let change = canvas.size() - boxes.fitted_to;
        boxes.fit |= !boxes.by_hand && change.abs().max_elem() > RESIZED;
        boxes.canvas = canvas;
        let fits = std::mem::take(&mut boxes.fit);
        if fits {
            boxes.prepare_fit();
        }
        // Scrolling over a list moves that, not all of the boxes.
        let is_over_list = |list: &egui::Rect| ui.rect_contains_pointer(*list);
        let mut scrolled = egui::Vec2::ZERO;
        if std::mem::take(&mut boxes.lists).iter().any(is_over_list) {
            ui.input_mut(|i| scrolled = std::mem::take(&mut i.smooth_scroll_delta));
        }
        // A menu may open here, and new boxes go to this place and not to the menu's. Clicks
        // in the menu itself aren't over the canvas.
        let clicked = ui.input(|i| {
            let p = &i.pointer;
            let is_click = p.secondary_pressed() || p.any_released();
            p.interact_pos().filter(|_| is_click)
        });
        if let Some(clicked) = clicked.filter(|_| ui.rect_contains_pointer(boxes.canvas)) {
            boxes.menu_at = boxes.to_screen.inverse() * clicked;
        }
        let places = boxes.snarl.nodes_ids_data();
        let places: HashMap<NodeId, egui::Pos2> = places.map(|(id, b)| (id, b.pos)).collect();
        let mut viewer = Viewer {
            network: &d.network,
            summaries: &d.summaries,
            controls: Controls {
                dataset: d,
                linking: self.linking.is_busy(),
                refused: self.history_refused,
                looks: looks.clone(),
                folders,
                scrolled,
                lists: Vec::new(),
                wish: None,
                legends,
                legends_open: std::mem::take(&mut self.legends_open),
                timeline: self.timeline.take(),
                choices: choices.clone(),
                summaries,
                searching: &self.searching,
                focus_search: std::mem::take(&mut boxes.focus_search),
                can_run,
                busy,
            },
            outcomes: &boxes.outcomes,
            passed: &boxes.passed,
            colors: &mut boxes.colors,
            to_screen: &mut boxes.to_screen,
            shift,
            fit: fits.then(|| fitting(boxes.canvas, &boxes.snarl, &boxes.fitted)),
            sizes: &mut boxes.sizes,
            has_grown: false,
            was_placed: false,
            menu_at: boxes.menu_at,
            offers: &boxes.offers,
            wire_clicked: None,
            change: None,
            removed: Vec::new(),
        };
        // Wires go behind boxes, except while one is being dragged. It would be hard to see
        // where that goes.
        let is_dragging = ui.data_mut(|data| data.remove_temp::<bool>(wire_dragged()));
        let wire_layer = match is_dragging {
            Some(true) => WireLayer::AboveNodes,
            _ => WireLayer::BehindNodes,
        };
        let style = SnarlStyle {
            wire_layer: Some(wire_layer),
            collapsible: Some(false),
            max_scale: Some(1.0),
            min_scale: Some(SMALLEST),
            pin_size: Some(15.0),
            bg_pattern: Some(BackgroundPattern::grid(egui::Vec2::splat(GRID_LINES), 0.0)),
            bg_pattern_stroke: Some(egui::Stroke::new(1.0, egui::Color32::from_gray(20))),
            ..SnarlStyle::new()
        };
        let id = egui::Id::unique("node graph");
        let canvas = SnarlWidget::new().id(id).style(style);
        // Text that can be selected would keep right-clicks from the box it's in.
        ui.scope(|ui| {
            ui.style_mut().interaction.selectable_labels = false;
            canvas.show(&mut boxes.snarl, &mut viewer, ui);
        });
        let has_grown = viewer.has_grown;
        let was_placed = viewer.was_placed;
        let (mut removed, change) = (viewer.removed, viewer.change);
        let wire_clicked = viewer.wire_clicked;
        let (chosen, wish) = (viewer.controls.looks, viewer.controls.wish);
        let new_choices = viewer.controls.choices;
        self.timeline = viewer.controls.timeline;
        self.legends_open = viewer.controls.legends_open;
        let lists = viewer.controls.lists.into_iter();
        boxes.lists = lists.map(|list| boxes.to_screen * list).collect();

        boxes.keep_on_grid(&places, ui.input(|i| i.pointer.any_down()));
        // Someone chose where it goes.
        boxes.by_hand |= was_placed;
        // Until boxes were drawn once, how large they are is a guess.
        let outgrown = boxes.sizes.iter().any(|(id, size)| {
            let room = boxes.fitted.get(id);
            room.is_none_or(|room| (*size - *room).max_elem() > SLACK)
        });
        boxes.fit |= outgrown && (fits || !boxes.by_hand);
        boxes.fit |= has_grown || self.legends_open != were_open;
        if boxes.fit {
            ui.ctx().request_repaint();
        }

        let is_over = ui.rect_contains_pointer(boxes.canvas);
        if is_over && !ui.ctx().egui_wants_keyboard_input() {
            let keys = [egui::Key::Delete, egui::Key::Backspace];
            if ui.input(|i| keys.iter().any(|k| i.key_pressed(*k))) {
                removed.extend(egui_snarl::ui::get_selected_nodes(id, ui.ctx()));
            }
        }
        for node in removed {
            boxes.take_out(node);
        }
        if let Some(change) = change {
            boxes.change(change);
        }
        boxes.wire_menu(ui);
        // From the next frame on, or this same click would close it again.
        if let Some((from, to)) = wire_clicked
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            boxes.wire_clicked = Some((from, to, at));
            ui.ctx().request_repaint();
        }
        if window(self.timeline.as_ref()) != moment {
            self.recolor();
        }
        let ctx = ui.ctx().clone();
        if let Some(before) = go_back {
            // They may be about numbers from a box that's back.
            self.update_values(&ctx);
            self.apply_looks(&ctx, &before, true);
        } else if chosen != looks {
            self.apply_looks(&ctx, &chosen, false);
        }
        // Those in the list may have changed too, so only if these did.
        if new_choices != choices {
            self.apply_choices(new_choices);
        }
        if let Some(wish) = wish {
            self.grant(&ctx, wish);
        }
    }

    /// Say that the node graph leaves some nodes out, with a way to stop that.
    pub(super) fn graph_status(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        // A box that can't work would otherwise go unnoticed while the table shows.
        let has_problem = self.boxes.on && self.boxes.outcomes.values().any(Result::is_err);
        if has_problem && self.work.tab != Tab::Graph {
            ui.weak("·");
            let warning = egui::RichText::new("A box can't work").color(ui.visuals().warn_fg_color);
            if ui
                .small_button(warning)
                .on_hover_text("Show the node graph")
                .clicked()
            {
                self.show_tab(Tab::Graph);
                return;
            }
        }
        if d.effect == Effect::default() {
            return;
        }
        // Of the same nodes as the number before it: those in this version.
        let passed = (0..d.network.graph.node_count())
            .filter(|&n| !d.absent[n as usize] && d.effect.passes(n))
            .count();
        let passed = with_commas(passed as u64);
        let text = format!("· {passed} pass the");
        ui.weak(text);
        if ui
            .small_button("node graph")
            .on_hover_text("Show it")
            .clicked()
        {
            self.show_tab(Tab::Graph);
        }
        if ui.small_button("Turn it off").clicked() {
            self.boxes.on = false;
        }
    }
}

/// The colors that boxes give, and which boxes those are. Later ones of `looks` go over
/// earlier ones.
fn paint(
    d: &Dataset,
    looks: &[(usize, Appearance, &[bool])],
    ids: &[NodeId],
) -> (Vec<NodeId>, Paint) {
    let mut painted = Vec::new();
    let mut layers = Vec::new();
    for (i, look, nodes) in looks {
        if let Some(coloring) = d.coloring_by(&look.color) {
            painted.push(ids[*i]);
            layers.push((coloring, *nodes));
        }
    }
    (painted, Paint::new(d.network.names.len(), layers))
}

/// About how much room a box takes.
fn room_for(step: &Step) -> egui::Vec2 {
    match step {
        Step::Layout | Step::Search(_) => TALL_BOX,
        Step::Link(Linker::PointsTo(_) | Linker::Same(_)) => TALL_BOX,
        Step::Analyze(_) => TOOL_BOX,
        Step::Folder(_) => FOLDER_BOX,
        Step::Data => DATA_BOX,
        Step::Table(_) => TABLE_BOX,
        Step::FourthAxis => WIDE_BOX,
        Step::Where(test) => FILTER_BOX + egui::vec2(0.0, MORE_ROOM * test.more.len() as f32),
        _ => BOX,
    }
}

/// How far after this box the next one goes.
fn step_width(step: &Step) -> f32 {
    room_for(step).x + APART - BOX.x
}

/// Whether there's a box that does this already.
fn has(snarl: &Snarl<Step>, step: &Step) -> bool {
    snarl.nodes().any(|s| s == step)
}

/// Whether another box like this makes sense. Some settings are the same for every node, and
/// what a tool found is kept once, so one box is enough for those.
fn can_add(snarl: &Snarl<Step>, step: &Step) -> bool {
    match step {
        Step::Data => !has(snarl, step),
        // Each can do something else, once that's chosen.
        Step::Where(_) | Step::Table(_) => true,
        step => !step.is_passing() || !has(snarl, step),
    }
}

/// Choose a box to put between others, from a menu inside a menu.
fn choose_injected(ui: &mut egui::Ui, snarl: &Snarl<Step>, offers: &[Step]) -> Option<Step> {
    let fits = |s: &Step| s.inputs() > 0 && s.has_output() && can_add(snarl, s);
    let menu = ui.menu_button("Inject", |ui| choose_step(ui, offers, fits));
    menu.inner.flatten()
}

/// Puts all boxes in the middle of the canvas, smaller if they need it.
fn fitting(
    canvas: egui::Rect,
    snarl: &Snarl<Step>,
    sizes: &HashMap<NodeId, egui::Vec2>,
) -> TSTransform {
    let boxes = snarl.nodes_ids_data().map(|(id, b)| {
        let size = sizes.get(&id).copied();
        egui::Rect::from_min_size(b.pos, size.unwrap_or_else(|| room_for(&b.value)))
    });
    let Some(all) = boxes.reduce(|a, b| a.union(b)) else {
        return TSTransform::from_translation(canvas.center().to_vec2());
    };
    let room = canvas.size() / (all.size() + egui::vec2(40.0, 24.0));
    let scale = room.min_elem().clamp(SMALLEST, 1.0);
    let shift = canvas.center().to_vec2() - scale * all.center().to_vec2();
    TSTransform::new(shift, scale)
}

/// A menu of boxes to add. `offers` are those that only make sense for what's open.
fn choose_step(ui: &mut egui::Ui, offers: &[Step], fits: impl Fn(&Step) -> bool) -> Option<Step> {
    let grow = Grow {
        along: Follow::Links,
        steps: 1,
        keep: true,
    };
    let steps = [
        (
            Step::Where(Where::default()),
            "Keep only nodes with a certain detail, or give them a color and size",
        ),
        (
            Step::Folder(String::new()),
            "Choose a folder, to keep only the files in it",
        ),
        (
            Step::Search(Search::default()),
            "Keep only files with some text in them",
        ),
        (
            Step::Near(grow),
            "Keep only what's linked to the selected nodes or folder",
        ),
        (Step::Grow(grow), "Add nodes that are linked"),
        (Step::Combine(Combine::Both), "Make one set of two"),
        (Step::Invert, "Everything that didn't come in"),
        (
            Step::Table(BTreeMap::new()),
            "Every column, to turn into something else: text into x and y, a color or a time",
        ),
        (Step::Data, "Everything that's open"),
        (
            Step::Show(Show::Color([255, 215, 74])),
            "Fade, hide or color",
        ),
        (
            Step::Layout,
            "What decides where nodes go: links, folders, or details for x, y and z",
        ),
        (
            Step::FourthAxis,
            "Play through a detail, such as a date, or through versions",
        ),
    ];
    let tools = Analysis::ALL.map(|a| (Step::Analyze(a), analyses::hint(a)));
    let linkers = linkers::all().map(|(linker, hint)| (Step::Link(linker), hint));
    let steps = steps.into_iter().chain(tools).chain(linkers);
    let steps = steps.map(|(step, hint)| (step, hint.to_string()));
    let offers = offers.iter().map(|step| {
        let hint = match step {
            Step::History(system) => {
                format!("Go by what {system} knows: who changed the files, and when")
            }
            step => format!("Link each {} file to those it uses", title(step)),
        };
        (step.clone(), hint)
    });
    let mut steps: Vec<_> = steps.chain(offers).filter(|(s, _)| fits(s)).collect();
    steps.sort_by_key(|(step, _)| (section(step), title(step)));
    let mut chosen = None;
    // Side by side, since there isn't always room for all of them in one column.
    ui.horizontal_top(|ui| {
        for column in Section::COLUMNS {
            let steps = steps.iter().filter(|(s, _)| column.contains(&section(s)));
            let steps: Vec<_> = steps.collect();
            if steps.is_empty() {
                continue;
            }
            ui.vertical(|ui| {
                let mut last = None;
                for (step, hint) in steps {
                    let section = section(step);
                    if last != Some(section) {
                        if last.is_some() {
                            ui.add_space(8.0);
                        }
                        ui.weak(section.title());
                        last = Some(section);
                    }
                    if ui.button(title(step)).on_hover_text(hint).clicked() {
                        chosen = Some(step.clone());
                        ui.close();
                    }
                }
            });
        }
    });
    chosen
}

/// The parts of the menu, in the order that boxes usually come in a graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Data,
    Nodes,
    Links,
    Patterns,
    Display,
}

impl Section {
    /// Which are above each other, from left to right.
    const COLUMNS: [&'static [Self]; 3] = [
        &[Self::Data, Self::Nodes],
        &[Self::Links],
        &[Self::Patterns, Self::Display],
    ];

    fn title(self) -> &'static str {
        match self {
            Section::Data => "Data",
            Section::Nodes => "Choose nodes",
            Section::Links => "Make links",
            Section::Patterns => "Find patterns",
            Section::Display => "Display",
        }
    }
}

/// Where in the menu a kind of box is.
fn section(step: &Step) -> Section {
    match step {
        Step::Data | Step::Table(_) | Step::History(_) => Section::Data,
        Step::Where(_)
        | Step::Folder(_)
        | Step::Search(_)
        | Step::These(_)
        | Step::Near(_)
        | Step::Grow(_)
        | Step::Combine(_)
        | Step::Invert => Section::Nodes,
        Step::Link(_) => Section::Links,
        Step::Analyze(_) => Section::Patterns,
        Step::Layout | Step::FourthAxis | Step::Show(_) => Section::Display,
    }
}

/// What a kind of box is called.
fn title(step: &Step) -> &'static str {
    match step {
        Step::Data => "Data",
        Step::Where(_) => "Filter",
        Step::Folder(_) => "Folder",
        Step::Search(_) => "Search in Files",
        Step::These(_) => "Only These",
        Step::Near(_) => "Near Selection",
        Step::Grow(_) => "Add Linked Nodes",
        Step::Combine(_) => "Combine",
        Step::Invert => "Invert",
        Step::Table(_) => "Table",
        Step::Layout => "Layout",
        Step::FourthAxis => "4th Axis",
        Step::Analyze(analysis) => analyses::title(*analysis),
        Step::Link(linker) => linkers::title(linker),
        Step::History(system) => histories::title(system),
        Step::Show(_) => "Result",
    }
}

/// Draws the boxes for egui-snarl.
struct Viewer<'a> {
    network: &'a Network,
    summaries: &'a [Summary],
    controls: Controls<'a>,
    outcomes: &'a HashMap<NodeId, Result<usize, String>>,
    passed: &'a HashMap<NodeId, Vec<bool>>,
    colors: &'a mut HashMap<NodeId, [u8; 3]>,
    to_screen: &'a mut TSTransform,
    /// How far the panel moved.
    shift: egui::Vec2,
    /// Where boxes go on screen, to bring them all into view.
    fit: Option<TSTransform>,
    /// How large each box turns out.
    sizes: &'a mut HashMap<NodeId, egui::Vec2>,
    /// A box was added at a place of someone's choice.
    was_placed: bool,
    /// Where that is: where the menu was opened.
    menu_at: egui::Pos2,
    /// Boxes that only make sense for what's open.
    offers: &'a [Step],
    /// A wire that was right-clicked.
    wire_clicked: Option<(OutPinId, InPinId)>,
    /// Something chosen from a menu, to do afterward.
    change: Option<Change>,
    /// A box got taller, so they may not fit anymore.
    has_grown: bool,
    /// Boxes to take out afterward.
    removed: Vec<NodeId>,
}

impl SnarlViewer<Step> for Viewer<'_> {
    fn title(&mut self, step: &Step) -> String {
        title(step).into()
    }

    fn inputs(&mut self, step: &Step) -> usize {
        step.inputs()
    }

    fn outputs(&mut self, step: &Step) -> usize {
        usize::from(step.has_output())
    }

    fn show_header(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        ui.strong(title(&snarl[node]));
        if snarl[node].can_color() {
            let mut color = self.colors.get(&node).copied();
            if color_button(ui, &mut color) {
                match color {
                    Some(color) => self.colors.insert(node, color),
                    None => self.colors.remove(&node),
                };
            }
        }
        if let Step::Where(test) = &mut snarl[node] {
            let button = ui.small_button("+").on_hover_text("Add another test");
            if button.clicked() {
                // Most likely about the same thing.
                test.more.push(Where {
                    field: test.field.clone(),
                    test: test.test,
                    ..Where::default()
                });
                self.has_grown = true;
            }
        }
        if ui.small_button("×").on_hover_text("Delete it").clicked() {
            self.removed.push(node);
        }
    }

    // Rust: `impl SnarlPin` says what it can do, not which type it is.
    #[allow(refining_impl_trait)]
    fn show_input(
        &mut self,
        pin: &InPin,
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) -> impl SnarlPin + 'static {
        if let Step::Combine(_) = snarl[pin.id.node] {
            ui.weak(["first", "second"][pin.id.input]);
        }
        dot()
    }

    #[allow(refining_impl_trait)]
    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) -> impl SnarlPin + 'static {
        if let Some(Ok(count)) = self.outcomes.get(&pin.id.node) {
            self.show_count(ui, *count);
        }
        let color = match &snarl[pin.id.node] {
            Step::Where(test) => match test.look.color {
                ColorBy::Custom(color) => Some(color),
                _ => None,
            },
            step if step.can_color() => self.colors.get(&pin.id.node).copied(),
            _ => None,
        };
        match color {
            Some([r, g, b]) => dot_in(egui::Color32::from_rgb(r, g, b)),
            None => dot(),
        }
    }

    fn has_body(&mut self, step: &Step) -> bool {
        !matches!(step, Step::Invert)
    }

    fn show_body(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        ui.vertical(|ui| {
            // Boxes grow with what's in them, so nothing has to go on a second line.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            match &mut snarl[node] {
                Step::Data => self.controls.source(ui),
                Step::Where(test) => {
                    self.show_tests(ui, test);
                    ui.separator();
                    self.controls.appearance(ui, node, &mut test.look);
                }
                Step::Folder(path) => self.controls.folders(ui, path),
                Step::Search(search) => {
                    let passed = self.passed.get(&node);
                    self.controls.search(ui, node, search, passed);
                }
                Step::These(these) => {
                    let nodes = with_commas(these.names.len() as u64);
                    let some: Vec<&str> = these.names.iter().take(20).map(String::as_str).collect();
                    ui.label(format!("{}: {nodes} nodes", these.what))
                        .on_hover_text(some.join("\n"));
                }
                Step::Near(grow) => show_grow(ui, grow, "keep the selection"),
                Step::Grow(grow) => show_grow(ui, grow, "keep where it began"),
                Step::Combine(how) => {
                    let choices = [
                        (Combine::Both, "in both"),
                        (Combine::Either, "in either"),
                        (Combine::FirstOnly, "only in the first"),
                    ];
                    choice(ui, "combine", how, &choices);
                }
                Step::Invert => {}
                Step::Layout => self.controls.layout(ui),
                Step::FourthAxis => self.controls.fourth_axis(ui),
                Step::Analyze(analysis) => self.controls.tool(ui, *analysis),
                Step::Link(linker) => self.controls.linker(ui, linker),
                Step::History(system) => self.controls.history(ui, system),
                Step::Table(columns) => self.controls.table(ui, columns),
                Step::Show(show) => {
                    show_result(ui, show);
                    if !matches!(show, Show::Color(_)) {
                        self.controls.links_shown(ui);
                    }
                }
            }
            match (self.outcomes.get(&node), &snarl[node]) {
                // It says so itself.
                (_, Step::Search(_)) => {}
                (Some(Err(problem)), _) => {
                    ui.colored_label(ui.visuals().warn_fg_color, problem);
                }
                (Some(Ok(count)), Step::Show(_)) => {
                    let mut text = format!("{} nodes", with_commas(*count as u64));
                    let wires = snarl.in_pin(InPinId { node, input: 0 }).remotes.len();
                    if wires > 1 {
                        // One can be hidden behind the boxes in between.
                        text += &format!(" from {wires} wires");
                    }
                    ui.weak(text);
                }
                _ => {}
            }
        });
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<Step>) {
        join(snarl, from.id, to.id);
    }

    /// A wire was right-clicked. That has a menu here, instead of taking it out.
    fn disconnect(&mut self, from: &OutPin, to: &InPin, _: &mut Snarl<Step>) {
        self.wire_clicked = Some((from.id, to.id));
    }

    fn has_graph_menu(&mut self, _: egui::Pos2, _: &mut Snarl<Step>) -> bool {
        true
    }

    /// The place it's given is the menu's, which can be anywhere there's room for that.
    fn show_graph_menu(&mut self, _: egui::Pos2, ui: &mut egui::Ui, snarl: &mut Snarl<Step>) {
        if let Some(step) = choose_step(ui, self.offers, |s| can_add(snarl, s)) {
            snarl.insert_node(snap(self.menu_at), step);
            self.was_placed = true;
        }
    }

    fn has_dropped_wire_menu(&mut self, _: AnyPins, _: &mut Snarl<Step>) -> bool {
        true
    }

    /// Add a box where a wire was let go of, and connect it.
    fn show_dropped_wire_menu(
        &mut self,
        _: egui::Pos2,
        ui: &mut egui::Ui,
        from: AnyPins,
        snarl: &mut Snarl<Step>,
    ) {
        match from {
            AnyPins::Out(pins) => {
                if let Some(step) =
                    choose_step(ui, self.offers, |s| s.inputs() > 0 && can_add(snarl, s))
                {
                    // Its dot goes where the wire ended.
                    let node = snarl.insert_node(snap(self.menu_at - FIRST_DOT), step);
                    self.was_placed = true;
                    let to = InPinId { node, input: 0 };
                    pins.iter().for_each(|&from| join(snarl, from, to));
                }
            }
            AnyPins::In(pins) => {
                if let Some(step) =
                    choose_step(ui, self.offers, |s| s.has_output() && can_add(snarl, s))
                {
                    let dot = egui::vec2(room_for(&step).x - FIRST_DOT.x, FIRST_DOT.y);
                    let node = snarl.insert_node(snap(self.menu_at - dot), step);
                    self.was_placed = true;
                    let from = OutPinId { node, output: 0 };
                    pins.iter().for_each(|&to| join(snarl, from, to));
                }
            }
        }
    }

    fn final_node_rect(
        &mut self,
        node: NodeId,
        rect: egui::Rect,
        _: &mut egui::Ui,
        _: &mut Snarl<Step>,
    ) {
        self.sizes.insert(node, rect.size());
    }

    fn has_node_menu(&mut self, _: &Step) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        if let Some(step) = choose_injected(ui, snarl, self.offers) {
            self.change = Some(Change::Beside(node, step));
        }
        if can_add(snarl, &snarl[node]) && ui.button("Duplicate").clicked() {
            if let Some(old) = snarl.get_node_info(node) {
                let (at, step) = (old.pos + egui::vec2(40.0, 40.0), old.value.clone());
                let copy = snarl.insert_node(at, step);
                if let Some(&color) = self.colors.get(&node) {
                    self.colors.insert(copy, color);
                }
            }
            ui.close();
        }
        if ui.button("Delete").clicked() {
            self.removed.push(node);
            ui.close();
        }
    }

    fn current_transform(&mut self, to_screen: &mut TSTransform, _: &mut Snarl<Step>) {
        match self.fit {
            Some(fit) => *to_screen = fit,
            None => to_screen.translation += self.shift,
        }
        *self.to_screen = *to_screen;
    }
}

impl Viewer<'_> {
    /// How many nodes come out.
    fn show_count(&self, ui: &mut egui::Ui, count: usize) {
        // As wide as the highest count, so boxes keep their size as counts change.
        let widest = with_commas(self.network.names.len() as u64).len();
        // Ordinary spaces at the start of a line would be left out.
        let count = format!("{:>widest$}", with_commas(count as u64));
        ui.label(count.replace(' ', "\u{a0}"))
            .on_hover_text("How many nodes it passes on");
    }

    /// All that a filter box tests.
    fn show_tests(&mut self, ui: &mut egui::Ui, test: &mut Where) {
        self.show_test(ui, test);
        let mut removed = None;
        for (i, other) in test.more.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let word = if test.any { "or" } else { "and" };
                    let hint = "Click to change between \"and\" and \"or\", for the whole box";
                    if ui.small_button(word).on_hover_text(hint).clicked() {
                        test.any = !test.any;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Drop this test")
                        .clicked()
                    {
                        removed = Some(i);
                    }
                });
                self.show_test(ui, other);
            });
        }
        if let Some(i) = removed {
            test.more.remove(i);
        }
    }

    /// One thing that a filter box tests.
    fn show_test(&mut self, ui: &mut egui::Ui, test: &mut Where) {
        let before = test.field.clone();
        let shown = match &test.field {
            Field::Name => "name",
            Field::Links => "links",
            Field::Selected => "selected",
            Field::Pinned => "pinned",
            Field::Column(name) => name,
        };
        egui::ComboBox::from_id_salt("field")
            .selected_text(shown.to_string())
            .width(170.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut test.field, Field::Name, "name");
                ui.selectable_value(&mut test.field, Field::Links, "links");
                ui.selectable_value(&mut test.field, Field::Selected, "selected")
                    .on_hover_text("Nodes that are selected, or in the selected folder");
                ui.selectable_value(&mut test.field, Field::Pinned, "pinned")
                    .on_hover_text("Nodes that have a pin");
                let columns = &self.network.columns;
                let widest = details::widest(columns);
                for column in columns {
                    let is_it = matches!(&test.field, Field::Column(c) if *c == column.name);
                    if details::line(ui, is_it, &column.name, column.values.example(), widest) {
                        test.field = Field::Column(column.name.clone());
                    }
                }
            });
        let place = match &test.field {
            Field::Column(name) => self.network.columns.iter().position(|c| c.name == *name),
            _ => None,
        };
        let values = place.map(|i| &self.network.columns[i].values);
        let choices: &[(Test, &str)] = match (&test.field, values) {
            (Field::Links, _) | (_, Some(Values::Number(_))) => &[
                (Test::AtLeast, "at least"),
                (Test::AtMost, "at most"),
                (Test::Is, "is"),
                (Test::Known, "is known"),
            ],
            (_, Some(Values::Time(_))) => &[
                (Test::Is, "in"),
                (Test::AtLeast, "from"),
                (Test::AtMost, "until"),
                (Test::Known, "is known"),
            ],
            _ => &[
                (Test::Is, "is"),
                (Test::Contains, "contains"),
                (Test::StartsWith, "starts with"),
                (Test::Within, "is in folder"),
                (Test::Known, "is known"),
            ],
        };
        if test.field != before {
            // What was typed was about something else.
            test.value.clear();
            let is_category = place.is_some_and(|i| self.summaries[i].kind == Kind::Category);
            test.test = match choices[0].0 {
                Test::Is
                    if values.is_none()
                        || (!is_category && matches!(values, Some(Values::Text(_)))) =>
                {
                    Test::Contains
                }
                first => first,
            };
        }
        if !test.compares() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut test.not, "not");
                let hint = "Lists all pins, with their notes";
                if test.field == Field::Pinned
                    && ui.small_button("List").on_hover_text(hint).clicked()
                {
                    self.controls.wish = Some(Wish::List(Listed::Pins));
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut test.not, "not");
            choice(ui, "test", &mut test.test, choices);
            if test.test == Test::Known {
                return;
            }
            let hint = match values {
                Some(Values::Time(_)) => "2020-03",
                Some(Values::Number(_)) => "a number",
                None if test.field == Field::Links => "a number",
                _ => "text",
            };
            let input = egui::TextEdit::singleline(&mut test.value);
            // Boxes tell what's in them that there's hardly any room, but they grow.
            let size = egui::vec2(120.0, ui.spacing().interact_size.y);
            ui.add_sized(size, input.hint_text(hint));
            if let Some(Values::Text(values)) = values {
                egui::ComboBox::from_id_salt("values")
                    .selected_text("")
                    .width(8.0)
                    .height(260.0)
                    .show_ui(ui, |ui| {
                        for (value, count) in values.commonest().into_iter().take(MOST_VALUES) {
                            let line = format!("{value} ({})", with_commas(count as u64));
                            let is_it = test.value == value;
                            if ui.selectable_label(is_it, line).clicked() {
                                test.value = value.into();
                            }
                        }
                    });
            }
        });
    }
}

fn show_grow(ui: &mut egui::Ui, grow: &mut Grow, keep: &str) {
    let choices = [
        (Follow::Links, "any link"),
        (Follow::Needs, "to what's needed"),
        (Follow::NeededBy, "to what needs it"),
    ];
    choice(ui, "along", &mut grow.along, &choices);
    ui.horizontal(|ui| {
        let steps = egui::DragValue::new(&mut grow.steps).range(0..=99);
        ui.add(steps.custom_formatter(|n, _| match n as u32 {
            0 => "all the way".into(),
            1 => "1 link far".into(),
            n => format!("{n} links far"),
        }))
        .on_hover_text("Drag, or click and type. 0 goes all the way.");
    });
    ui.checkbox(&mut grow.keep, keep);
}

fn show_result(ui: &mut egui::Ui, show: &mut Show) {
    let mut color = match show {
        Show::Color(color) => *color,
        _ => [255, 215, 74],
    };
    ui.horizontal(|ui| {
        let choices = [
            (Show::FadeRest, "fade the rest"),
            (Show::HideRest, "hide the rest"),
            (Show::Color(color), "color these"),
        ];
        choice(ui, "result", show, &choices);
        if matches!(show, Show::Color(_)) && ui.color_edit_button_srgb(&mut color).changed() {
            *show = Show::Color(color);
        }
    });
}

/// A list to choose one thing from.
fn choice<T: Copy + PartialEq>(ui: &mut egui::Ui, id: &str, now: &mut T, all: &[(T, &str)]) {
    let shown = all.iter().find(|(value, _)| value == now);
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown.map_or("", |(_, text)| text))
        .show_ui(ui, |ui| {
            for (value, text) in all {
                ui.selectable_value(now, *value, *text);
            }
        });
}

/// What wires are attached to.
struct Dot(PinInfo);

fn dot() -> Dot {
    dot_in(egui::Color32::from_gray(170))
}

fn dot_in(color: egui::Color32) -> Dot {
    Dot(PinInfo::circle().with_fill(color).with_wire_color(color))
}

impl SnarlPin for Dot {
    fn draw(
        self,
        snarl_style: &SnarlStyle,
        style: &egui::Style,
        rect: egui::Rect,
        painter: &egui::Painter,
    ) -> PinWireInfo {
        // The library doesn't tell when someone drags a wire, but that always begins here.
        let ctx = painter.ctx();
        if let Some(pressed) = ctx.input(|i| i.pointer.press_origin()) {
            let to_boxes = ctx.layer_transform_from_global(painter.layer_id());
            let pressed = to_boxes.map_or(pressed, |to_boxes| to_boxes * pressed);
            if rect.contains(pressed) {
                ctx.data_mut(|data| data.insert_temp(wire_dragged(), true));
            }
        }
        self.0.draw(snarl_style, style, rect, painter)
    }
}

/// Where to remember that a wire is being dragged.
fn wire_dragged() -> egui::Id {
    egui::Id::unique("wire dragged")
}

/// Shows the color that a box gives, or an empty ring, and lets it be chosen. Returns
/// whether it changed.
fn color_button(ui: &mut egui::Ui, color: &mut Option<[u8; 3]>) -> bool {
    let before = *color;
    let button = dot_button(ui, *color).on_hover_text("Color the nodes that it passes on");
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for row in COLORS.chunks(8) {
                ui.horizontal(|ui| {
                    for choice in row {
                        if dot_button(ui, Some(*choice)).clicked() {
                            *color = Some(*choice);
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            ui.menu_button("Other", |ui| {
                let [r, g, b] = color.unwrap_or(COLORS[0]);
                let mut other = egui::Color32::from_rgb(r, g, b);
                let opaque = egui::color_picker::Alpha::Opaque;
                if egui::color_picker::color_picker_color32(ui, &mut other, opaque) {
                    *color = Some([other.r(), other.g(), other.b()]);
                }
            });
            if ui
                .add_enabled(color.is_some(), egui::Button::new("No Color"))
                .clicked()
            {
                *color = None;
                ui.close();
            }
        });
    *color != before
}

/// A round button in a color, or a ring without one.
fn dot_button(ui: &mut egui::Ui, color: Option<[u8; 3]>) -> egui::Response {
    let (rect, button) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    let line = ui.style().interact(&button).fg_stroke;
    let radius = 6.0;
    match color {
        Some([r, g, b]) => {
            let fill = egui::Color32::from_rgb(r, g, b);
            ui.painter().circle_filled(rect.center(), radius, fill);
            if button.hovered() {
                ui.painter()
                    .circle_stroke(rect.center(), radius + 1.5, line);
            }
        }
        None => {
            ui.painter().circle_stroke(rect.center(), radius, line);
        }
    }
    button
}

/// Whether a wire comes straight from a box that begins with everything, apart from
/// boxes that let everything through on the way.
fn is_everything(snarl: &Snarl<Step>, from: OutPinId) -> bool {
    let step = &snarl[from.node];
    let input = InPinId {
        node: from.node,
        input: 0,
    };
    let before = || snarl.in_pin(input).remotes;
    // Without wires, those pass on everything too.
    *step == Step::Data || (step.is_passing() && before().iter().all(|w| is_everything(snarl, *w)))
}

/// Connect two boxes, unless that would go around in a circle. A result takes any number
/// of wires, and so do boxes for settings. Elsewhere a new one replaces the old, unless there
/// are several already.
fn join(snarl: &mut Snarl<Step>, from: OutPinId, to: InPinId) {
    let (filter, ids) = to_filter(snarl);
    let number = |node| ids.iter().position(|id| *id == node);
    let (Some(a), Some(b)) = (number(from.node), number(to.node)) else {
        return;
    };
    if !filter.would_loop(a, b) {
        let old = snarl.in_pin(to).remotes;
        let step = &snarl[to.node];
        let takes_many = matches!(step, Step::Show(_)) || step.is_settings();
        if !takes_many && old.len() < 2 {
            snarl.drop_inputs(to);
        }
        snarl.connect(from, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_one_search_ready_and_filters_around_it() {
        let mut boxes = Boxes::default();
        boxes.start_search();
        boxes.start_search();
        assert_eq!(boxes.searches(), [Search::default()]);
        // A folder that's picked comes after it, and picking another changes that box.
        let folder = |path: &str| Pick::Folder(path.into());
        boxes.pick(&folder("a"));
        boxes.pick(&folder("b"));
        assert_eq!(boxes.picked_folder(), Some("b"));
        assert_eq!(boxes.last_filters().0.len(), 2);
        // It's still there after saving.
        let mut view = std::collections::BTreeMap::new();
        boxes.save(&mut |name: &str, value| {
            view.insert(name.to_string(), value);
        });
        assert_eq!(Boxes::restore(&view).searches().len(), 1);
    }

    /// Boxes with nothing between the start and the end.
    fn plain() -> Boxes {
        Boxes::new(Filter::new(), true)
    }

    fn wires(boxes: &Boxes) -> Vec<(usize, usize, usize)> {
        let (filter, _) = to_filter(&boxes.snarl);
        assert_eq!(filter.check(), Ok(()));
        filter
            .wires
            .iter()
            .map(|w| (w.from, w.to, w.input))
            .collect()
    }

    #[test]
    fn a_new_box_goes_before_the_end() {
        let mut boxes = plain();
        assert_eq!(wires(&boxes), [(0, 1, 0)]);
        boxes.add(Step::Where(Where::default()));
        assert_eq!(wires(&boxes), [(2, 1, 0), (0, 2, 0)]);
        // These have no clear place, so they're left loose.
        boxes.add(Step::Data);
        boxes.add(Step::Show(Show::HideRest));
        boxes.add(Step::Invert);
        assert_eq!(wires(&boxes), [(2, 1, 0), (0, 2, 0)]);
    }

    #[test]
    fn tools_let_picks_through() {
        let mut boxes = plain();
        let folder = Pick::Folder("src".into());
        boxes.pick(&folder);
        // The tool works on what was picked, and picking again still takes it out.
        boxes.add_tool(Analysis::KeyNodes);
        boxes.add_tool(Analysis::KeyNodes);
        assert_eq!(wires(&boxes), [(3, 1, 0), (0, 2, 0), (2, 3, 0)]);
        assert!(boxes.is_picked(&folder));
        boxes.pick(&folder);
        assert!(!boxes.is_picked(&folder));
        assert!(boxes.has_tool(Analysis::KeyNodes));
    }

    #[test]
    fn older_projects_get_boxes_for_what_was_found() {
        let mut boxes = plain();
        boxes.pick(&Pick::Folder("src".into()));
        let mut view = view_of(&boxes);
        view.remove(HAS_TOOLS);
        view.insert("communities".into(), "found community".into());
        view.insert("layers 0".into(), "layer".into());
        let boxes = Boxes::restore(&view);
        assert!(boxes.has_tool(Analysis::Communities) && boxes.has_tool(Analysis::Dependencies));
        assert!(!boxes.has_tool(Analysis::Odd));
        // Both looked at all nodes, so nothing is left out before them.
        for tool in [Analysis::Communities, Analysis::Dependencies] {
            let mut before = boxes.before_tool(tool).into_iter();
            assert!(before.all(|b| !matches!(boxes.snarl[b], Step::Where(_))));
        }
        assert!(boxes.undo.is_empty() && boxes.is_picked(&Pick::Folder("src".into())));
    }

    #[test]
    fn tools_run_by_themselves_only_if_that_ends() {
        let maker = |column: &str| match column {
            "found community" => Some(Analysis::Communities),
            "paths" => Some(Analysis::KeyNodes),
            _ => None,
        };
        let settles = |boxes: &Boxes, tool| boxes.settles(tool, Some("found community"), maker);
        let mut boxes = plain();
        boxes.add_tool(Analysis::Communities);
        boxes.pick(&Pick::Community("found community".into(), "1".into()));
        boxes.add_tool(Analysis::KeyNodes);
        boxes.add_tool(Analysis::Odd);
        // Each only needs what comes before it.
        for tool in [Analysis::Communities, Analysis::KeyNodes, Analysis::Odd] {
            assert!(settles(&boxes, tool), "{tool:?}");
        }
        // Keeping nodes by what a later tool finds would go around and around.
        boxes.add_first(Step::Where(Where {
            field: Field::Column("paths".into()),
            ..Where::default()
        }));
        assert!(!settles(&boxes, Analysis::KeyNodes));
        assert!(!settles(&boxes, Analysis::Communities));
    }

    #[test]
    fn wires_replace_each_other_and_never_loop() {
        let mut boxes = plain();
        boxes.add(Step::Invert);
        let ids = to_filter(&boxes.snarl).1;
        let out = |i: usize, output| OutPinId {
            node: ids[i],
            output,
        };
        let input = |i: usize| InPinId {
            node: ids[i],
            input: 0,
        };
        let into = |boxes: &Boxes| boxes.snarl.in_pin(input(2)).remotes;
        join(&mut boxes.snarl, out(0, 0), input(2));
        assert_eq!(into(&boxes), [out(0, 0)]);
        join(&mut boxes.snarl, out(2, 0), input(2));
        assert_eq!(into(&boxes), [out(0, 0)]);
    }

    /// Keeps what's selected, or what has a pin.
    fn only(field: Field) -> Step {
        Step::Where(Where {
            field,
            ..Where::default()
        })
    }

    #[test]
    fn results_take_several_wires() {
        let mut boxes = plain();
        let ids = to_filter(&boxes.snarl).1;
        let mut insert = |field| boxes.snarl.insert_node(egui::Pos2::ZERO, only(field));
        let (selected, pinned) = (insert(Field::Selected), insert(Field::Pinned));
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        for node in [selected, pinned] {
            join(&mut boxes.snarl, out(ids[0]), input(node));
        }
        let ends = |boxes: &Boxes| -> Vec<(usize, usize)> {
            wires(boxes).iter().map(|w| (w.0, w.1)).collect()
        };
        // Every wire stays, even beside one with everything, until someone takes it out.
        let end = input(ids[1]);
        join(&mut boxes.snarl, out(pinned), end);
        assert_eq!(ends(&boxes), [(0, 1), (3, 1), (0, 2), (0, 3)]);
        boxes.snarl.disconnect(out(ids[0]), end);
        join(&mut boxes.snarl, out(selected), end);
        join(&mut boxes.snarl, out(selected), end);
        assert_eq!(ends(&boxes), [(2, 1), (3, 1), (0, 2), (0, 3)]);
        assert_eq!(
            to_filter(&Boxes::restore(&view_of(&boxes)).snarl).0.wires,
            to_filter(&boxes.snarl).0.wires
        );

        // A pick is about all of it, so it takes over both, and gives them back.
        let folder = Pick::Folder("src".into());
        boxes.pick(&folder);
        assert_eq!(ends(&boxes), [(4, 1), (0, 2), (0, 3), (2, 4), (3, 4)]);
        assert!(boxes.is_picked(&folder));
        // Without a folder it stays, and lets everything through.
        boxes.pick(&folder);
        assert_eq!(boxes.picked_folder(), None);
        let node = boxes.last_filters().0[0];
        assert!(boxes.snarl[node].is_passing());
        boxes.take_out(node);
        assert_eq!(ends(&boxes), [(2, 1), (3, 1), (0, 2), (0, 3)]);
    }

    #[test]
    fn injecting_splits_a_wire() {
        let mut boxes = plain();
        boxes.add(Step::Invert);
        let ids = boxes.filter().1;
        let out = |i: usize| OutPinId {
            node: ids[i],
            output: 0,
        };
        let input = |i: usize| InPinId {
            node: ids[i],
            input: 0,
        };
        // Into one wire of two.
        boxes.snarl.connect(out(0), input(1));
        assert_eq!(wires(&boxes), [(0, 1, 0), (2, 1, 0), (0, 2, 0)]);
        boxes.inject(out(0), Some(input(1)), Step::Layout);
        assert_eq!(wires(&boxes), [(2, 1, 0), (3, 1, 0), (0, 2, 0), (0, 3, 0)]);
        // After a box, and so into all of its wires.
        boxes.inject_beside(ids[0], Step::FourthAxis);
        let all = [(2, 1, 0), (3, 1, 0), (4, 2, 0), (4, 3, 0), (0, 4, 0)];
        assert_eq!(wires(&boxes), all);
        // Nothing comes after the result, so that goes before it.
        boxes.inject_beside(ids[1], Step::FourthAxis);
        assert_eq!(boxes.snarl.in_pin(input(1)).remotes.len(), 1);
        assert_eq!(boxes.filter().0.wires.len(), 6);
        // A box without wires gets one to the new box.
        let alone = boxes.snarl.insert_node(egui::Pos2::ZERO, Step::Invert);
        boxes.inject_beside(alone, Step::Where(Where::default()));
        let from = OutPinId {
            node: alone,
            output: 0,
        };
        assert_eq!(boxes.snarl.out_pin(from).remotes.len(), 1);
    }

    #[test]
    fn injecting_makes_room_only_if_it_has_to() {
        let mut boxes = plain();
        let ids = boxes.filter().1;
        let at = |boxes: &Boxes, id| boxes.snarl.get_node_info(id).unwrap().pos.x;
        let before = at(&boxes, ids[1]);
        boxes.inject_beside(ids[0], Step::Invert);
        let after = at(&boxes, ids[1]);
        assert!(after > before);
        // With plenty of it, the end stays where it is.
        boxes.snarl.get_node_info_mut(ids[1]).unwrap().pos.x = 5_000.0;
        let middle = boxes.filter().1[2];
        boxes.inject_beside(middle, Step::Invert);
        assert_eq!(at(&boxes, ids[1]), 5_000.0);
    }

    #[test]
    fn taking_out_one_branch_leaves_the_other() {
        let mut boxes = plain();
        // One that keeps everything would give way to the other.
        boxes.add(Step::Where(Where {
            value: "a".into(),
            ..Where::default()
        }));
        let start = to_filter(&boxes.snarl).1[0];
        let end = to_filter(&boxes.snarl).1[1];
        let other = boxes.snarl.insert_node(egui::Pos2::ZERO, Step::Invert);
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        join(&mut boxes.snarl, out(start), input(other));
        join(&mut boxes.snarl, out(other), input(end));
        assert_eq!(wires(&boxes), [(2, 1, 0), (3, 1, 0), (0, 2, 0), (0, 3, 0)]);
        boxes.take_out(other);
        assert_eq!(wires(&boxes), [(2, 1, 0), (0, 2, 0)]);
        // The last one leaves the usual wire.
        boxes.take_out(to_filter(&boxes.snarl).1[2]);
        assert_eq!(wires(&boxes), [(0, 1, 0)]);
    }

    #[test]
    fn repositories_get_a_box_for_folders_once() {
        let mut boxes = Boxes::default();
        boxes.have_folders(&view_of(&boxes));
        boxes.have_folders(&view_of(&boxes));
        let folders = |boxes: &Boxes| {
            let steps = boxes.snarl.nodes();
            steps.filter(|s| matches!(s, Step::Folder(_))).count()
        };
        assert_eq!((folders(&boxes), boxes.undo.len()), (1, 0));
        // It comes first, and picking a folder elsewhere uses it.
        boxes.pick(&Pick::Folder("src".into()));
        assert_eq!((folders(&boxes), boxes.picked_folder()), (1, Some("src")));
        // Taken out on purpose, it stays out.
        let node = boxes.last_filters().0[0];
        boxes.take_out(node);
        boxes.add(Step::Invert);
        let view = view_of(&boxes);
        let mut again = Boxes::restore(&view);
        again.have_folders(&view);
        assert_eq!(folders(&again), 0);
    }

    #[test]
    fn dragged_boxes_go_from_line_to_line() {
        let mut boxes = Boxes::default();
        let id = boxes.filter().1[0];
        let place = |boxes: &Boxes| boxes.snarl.get_node_info(id).unwrap().pos;
        let mut drag = |x: f32, is_held| {
            let before = HashMap::from([(id, place(&boxes))]);
            boxes.snarl.get_node_info_mut(id).unwrap().pos.x += x;
            boxes.keep_on_grid(&before, is_held);
            (place(&boxes).x, boxes.by_hand)
        };
        // Small steps add up.
        assert_eq!(drag(6.0, true), (0.0, true));
        assert_eq!(drag(6.0, true), (20.0, true));
        assert_eq!(drag(6.0, false), (20.0, true));
        // After letting go, it begins again from there.
        assert_eq!(drag(9.0, true), (20.0, true));
    }

    #[test]
    fn tools_change_the_filter_that_is_only_for_looks() {
        let looks = |boxes: &Boxes| -> Vec<Appearance> {
            let all = boxes.filter().0.boxes.into_iter();
            all.filter_map(|b| match b.step {
                Step::Where(test) => Some(test.look),
                _ => None,
            })
            .collect()
        };
        let mut boxes = Boxes::default();
        let (color, size) = (ColorBy::Column("kind".into()), SizeBy::Links);
        boxes.dress(color.clone(), size.clone());
        let dressed = Appearance { color, size };
        assert_eq!(looks(&boxes), std::slice::from_ref(&dressed));
        // A new one changes nothing yet, and tools go on with the first.
        boxes.add(Step::Where(Where::default()));
        boxes.first_look().size = SizeBy::Custom(2.0);
        assert_eq!(looks(&boxes)[0].size, SizeBy::Custom(2.0));
        assert_eq!(looks(&boxes)[1], Appearance::default());
        let opened = Boxes::restore(&view_of(&boxes));
        assert_eq!(looks(&opened), looks(&boxes));

        // One that tests something is for the nodes that pass, so tools get another. It goes
        // before that one, which keeps its color.
        let mut boxes = plain();
        let red = Appearance {
            color: ColorBy::Custom([255, 0, 0]),
            size: SizeBy::Same,
        };
        boxes.add(Step::Where(Where {
            field: Field::Selected,
            look: red.clone(),
            ..Where::default()
        }));
        *boxes.first_look() = dressed.clone();
        assert_eq!(looks(&boxes), [red, dressed]);
        assert_eq!(wires(&boxes), [(2, 1, 0), (3, 2, 0), (0, 3, 0)]);
    }

    #[test]
    fn picks_keep_the_look_of_their_box() {
        let community = |name: &str| Pick::Community("found community".into(), name.into());
        let mut boxes = plain();
        boxes.pick(&community("a"));
        let node = boxes.last_filters().0[0];
        let look = |boxes: &Boxes| match &boxes.snarl[node] {
            Step::Where(test) => test.look.clone(),
            _ => panic!("it's a filter"),
        };
        if let Step::Where(test) = &mut boxes.snarl[node] {
            test.look.size = SizeBy::Custom(3.0);
        }
        assert!(boxes.is_picked(&community("a")));
        boxes.pick(&community("b"));
        assert!(boxes.is_picked(&community("b")));
        assert_eq!(look(&boxes).size, SizeBy::Custom(3.0));
    }

    #[test]
    fn tables_say_what_to_convert_once() {
        let mut boxes = plain();
        let table = |all: &[(&str, Convert)]| {
            Step::Table(
                all.iter()
                    .map(|(name, how)| (name.to_string(), *how))
                    .collect(),
            )
        };
        boxes.add_first(table(&[("a", Convert::Xy), ("b", Convert::Time)]));
        boxes.add_first(table(&[("a", Convert::Xy), ("b", Convert::Text)]));
        let expected = [
            (Convert::Xy, "a".to_string()),
            (Convert::Time, "b".to_string()),
            (Convert::Text, "b".to_string()),
        ];
        assert_eq!(boxes.conversions(), expected);
        let again = Boxes::restore(&view_of(&boxes));
        assert_eq!(again.conversions(), expected);
    }

    #[test]
    fn tidying_is_no_change_to_save_and_can_be_undone() {
        let mut boxes = Boxes {
            canvas: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0)),
            ..Boxes::default()
        };
        let moved = boxes.filter().1[0];
        boxes.prepare_fit();
        assert_eq!(
            view_of(&boxes).keys().collect::<Vec<_>>(),
            [HAS_APPEARANCE, HAS_HISTORY, HAS_LINKS]
        );
        let far = egui::pos2(500.0, 700.0);
        boxes.snarl.get_node_info_mut(moved).unwrap().pos = far;
        boxes.by_hand = true;
        assert!(!view_of(&boxes).is_empty());
        // Bringing them into view leaves them there, but tidying doesn't.
        boxes.prepare_fit();
        assert_eq!(boxes.snarl.get_node_info(moved).unwrap().pos, far);
        boxes.tidy_up();
        boxes.prepare_fit();
        assert_eq!(
            boxes.snarl.get_node_info(moved).unwrap().pos,
            egui::Pos2::ZERO
        );
        boxes.undo();
        assert_eq!(boxes.snarl.get_node_info(moved).unwrap().pos, far);
        assert!(boxes.by_hand);
    }

    /// What's saved of the boxes.
    fn view_of(boxes: &Boxes) -> std::collections::BTreeMap<String, String> {
        let mut view = std::collections::BTreeMap::new();
        boxes.save(&mut |name: &str, value| {
            view.insert(name.to_string(), value);
        });
        view
    }

    #[test]
    fn boxes_survive_saving() {
        let mut boxes = Boxes::default();
        assert_eq!(
            view_of(&boxes).keys().collect::<Vec<_>>(),
            [HAS_APPEARANCE, HAS_HISTORY, HAS_LINKS]
        );
        boxes.add(Step::Where(Where {
            field: Field::Column("a \"b\"\n= c".into()),
            test: Test::AtMost,
            value: "2020".into(),
            not: true,
            more: vec![Where::default()],
            any: true,
            look: Appearance::first(),
        }));
        boxes.add(Step::Grow(Grow {
            along: Follow::NeededBy,
            steps: 3,
            keep: false,
        }));
        boxes.add(Step::Show(Show::Color([1, 2, 3])));
        boxes.on = false;
        boxes.by_hand = true;
        let again = Boxes::restore(&view_of(&boxes));
        assert_eq!(to_filter(&again.snarl).0, to_filter(&boxes.snarl).0);
        assert!(!again.on);

        let nonsense = [("node graph".to_string(), "boxes = 3".to_string())];
        let usual = Boxes::restore(&nonsense.into());
        assert_eq!(to_filter(&usual.snarl).0, Filter::usual());
    }

    #[test]
    fn colors_stay_with_their_box() {
        let mut boxes = plain();
        boxes.add(Step::Search(Search {
            text: "log(".into(),
            ..Search::default()
        }));
        boxes.add(Step::Invert);
        let ids = boxes.filter().1;
        boxes.remember(&boxes.filter().0, None);
        // Not right after adding it, since that would be one change.
        boxes.changed -= Duration::from_secs(10);
        boxes.colors.insert(ids[2], [1, 2, 3]);
        boxes.remember(&boxes.filter().0, None);
        boxes.by_hand = true;

        let again = Boxes::restore(&view_of(&boxes));
        assert_eq!(again.filter().0, boxes.filter().0);
        assert_eq!(again.filter().0.boxes[2].color, Some([1, 2, 3]));
        // A box that takes its place doesn't take its color.
        let mut other = again;
        other.take_out(other.filter().1[2]);
        other.add(Step::Invert);
        assert!(other.filter().0.boxes.iter().all(|b| b.color.is_none()));
        // Giving a color can be undone by itself.
        boxes.undo();
        assert_eq!(boxes.filter().0.boxes.len(), 4);
        assert!(boxes.colors.is_empty());
    }

    #[test]
    fn older_projects_get_boxes_for_settings() {
        let mut boxes = plain();
        boxes.pick(&Pick::Folder("src".into()));
        let mut view = view_of(&boxes);
        // Taken out on purpose, they stay out.
        assert_eq!(wires(&Boxes::restore(&view)).len(), 2);
        view.remove(HAS_SETTINGS);
        let boxes = Boxes::restore(&view);
        assert_eq!(wires(&boxes).len(), 4);
        assert!(boxes.is_picked(&Pick::Folder("src".into())));
    }

    #[test]
    fn results_keep_wires_from_every_kind_of_box() {
        let mut boxes = Boxes::default();
        let ids = to_filter(&boxes.snarl).1;
        let (end, look) = (ids[1], ids[3]);
        assert!(matches!(boxes.snarl[look], Step::Where(_)));
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        let mut all = vec![out(look)];
        for step in [
            Step::Invert,
            Step::Table(BTreeMap::new()),
            Step::Combine(Combine::Both),
            Step::Analyze(Analysis::Communities),
            Step::Link(Linker::File),
            only(Field::Selected),
        ] {
            let node = boxes.snarl.insert_node(egui::Pos2::ZERO, step);
            join(&mut boxes.snarl, out(look), input(node));
            join(&mut boxes.snarl, out(node), input(end));
            all.push(out(node));
        }
        all.push(out(ids[0]));
        join(&mut boxes.snarl, out(ids[0]), input(end));
        let mut there = boxes.snarl.in_pin(input(end)).remotes;
        there.sort();
        all.sort();
        assert_eq!(there, all);
    }

    #[test]
    fn the_layout_gets_room_for_its_axes() {
        let mut boxes = Boxes::default();
        let at = |boxes: &Boxes, step: Step| {
            let mut all = boxes.snarl.nodes_ids_data();
            all.find(|(_, b)| b.value == step).unwrap().1.pos.x
        };
        let gap = |boxes: &Boxes| {
            let look = Where {
                look: Appearance::first(),
                ..Where::default()
            };
            at(boxes, Step::Where(look)) - at(boxes, Step::Layout)
        };
        let start = at(&boxes, Step::Data);
        boxes.make_room(&Step::Layout);
        let wide = gap(&boxes);
        assert!(wide >= step_width(&Step::Layout));
        // Once is enough, and what comes before stays where it is.
        boxes.make_room(&Step::Layout);
        assert_eq!(gap(&boxes), wide);
        assert_eq!(at(&boxes, Step::Data), start);
    }

    #[test]
    fn projects_keep_the_names_of_boxes() {
        // As saved when the boxes were called Arrange, and Axes and Time.
        let filter: Filter = toml::from_str(
            "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep = \"Arrange\"\n\
             [[boxes]]\nat = [0.0, 0.0]\nstep = \"Axes\"\n",
        )
        .unwrap();
        let steps: Vec<&Step> = filter.boxes.iter().map(|b| &b.step).collect();
        assert_eq!(steps, [&Step::Layout, &Step::FourthAxis]);
    }

    #[test]
    fn one_box_for_each_kind_of_setting() {
        let mut boxes = Boxes::default();
        assert!(can_add(&boxes.snarl, &Step::Where(Where::default())));
        assert!(can_add(&boxes.snarl, &Step::FourthAxis) && can_add(&boxes.snarl, &Step::Invert));
        boxes.add_fourth_axis();
        boxes.add_fourth_axis();
        assert_eq!(to_filter(&boxes.snarl).0.boxes.len(), 5);
    }

    #[test]
    fn taking_out_a_box_joins_those_beside_it() {
        let mut boxes = plain();
        boxes.add(Step::Invert);
        boxes.add(Step::Where(Where::default()));
        let ids = to_filter(&boxes.snarl).1;
        boxes.take_out(ids[2]);
        // The filter moved up a place in the list.
        assert_eq!(wires(&boxes), [(2, 1, 0), (0, 2, 0)]);
        boxes.take_out(ids[3]);
        assert_eq!(wires(&boxes), [(0, 1, 0)]);
        // Twice does nothing more.
        boxes.take_out(ids[3]);
        assert_eq!(wires(&boxes), [(0, 1, 0)]);
    }

    #[test]
    fn undo_takes_back_one_change() {
        let mut boxes = plain();
        boxes.add(Step::Invert);
        boxes.remember(&to_filter(&boxes.snarl).0, None);
        let node = to_filter(&boxes.snarl).1[0];
        boxes.take_out(node);
        boxes.remember(&to_filter(&boxes.snarl).0, None);
        assert_eq!(wires(&boxes).len(), 1);
        boxes.undo();
        assert_eq!(wires(&boxes).len(), 2);
        boxes.undo();
        assert_eq!(to_filter(&boxes.snarl).0, Filter::new());
    }

    #[test]
    fn picks_from_lists_become_boxes() {
        let mut boxes = plain();
        let folder = |path: &str| Pick::Folder(path.into());
        let community = |name: &str| Pick::Community("found community".into(), name.into());
        boxes.pick(&folder("src"));
        assert!(boxes.is_picked(&folder("src")) && !boxes.is_picked(&folder("test")));
        // Another folder replaces it, and other kinds of things join it.
        boxes.pick(&folder("test"));
        assert!(boxes.is_picked(&folder("test")) && !boxes.is_picked(&folder("src")));
        boxes.pick(&community("a"));
        boxes.pick(&Pick::Near(Toward::Needs));
        boxes.pick(&Pick::Near(Toward::NeededBy));
        boxes.pick(&Pick::Circle(vec!["a".into(), "b".into()]));
        assert_eq!(wires(&boxes).len(), 5);
        assert!(boxes.is_picked(&folder("test")) && boxes.is_picked(&community("a")));
        assert!(boxes.is_picked(&Pick::Near(Toward::NeededBy)));
        assert!(!boxes.is_picked(&Pick::Near(Toward::Needs)));
        // The same again takes it out, wherever it is.
        boxes.pick(&folder("test"));
        boxes.unpick(&community(""));
        boxes.pick(&Pick::Near(Toward::NeededBy));
        // Nodes that were selected are another kind of thing, so both can be there.
        let chosen = Pick::Chosen(vec!["c".into()]);
        boxes.pick(&chosen);
        assert!(boxes.is_picked(&chosen) && boxes.picked_circle().is_some());
        boxes.pick(&chosen);
        assert!(!boxes.is_picked(&chosen), "again takes it out");
        boxes.unpick(&Pick::Circle(Vec::new()));
        // Only the box for folders is still there, ready for another.
        assert_eq!(wires(&boxes), [(2, 1, 0), (0, 2, 0)]);
        boxes.take_out(boxes.filter().1[2]);
        assert_eq!(to_filter(&boxes.snarl).0.boxes.len(), 2);
        assert_eq!(wires(&boxes), [(0, 1, 0)]);
        // And leaves no trace: the end is back where it was.
        let end = to_filter(&boxes.snarl).0.boxes[1].at[0];
        assert!(end <= APART, "{end}");
        // Picking while it's off turns it on.
        boxes.on = false;
        boxes.pick(&folder("src"));
        assert!(boxes.on && boxes.is_picked(&folder("src")));
    }

    #[test]
    fn picks_leave_earlier_boxes_alone() {
        let folder = |path: &str| Pick::Folder(path.into());
        let mut boxes = plain();
        boxes.pick(&folder("src"));
        boxes.add(Step::Grow(Grow {
            along: Follow::NeededBy,
            steps: 0,
            keep: true,
        }));
        // What needs "src" isn't the same as showing "src".
        assert!(!boxes.is_picked(&folder("src")));
        boxes.pick(&folder("test"));
        let steps = to_filter(&boxes.snarl).0.boxes;
        assert!(steps.iter().any(|b| b.step == folder("src").step()));
        assert!(boxes.is_picked(&folder("test")));
        // Without any end, there will be one.
        let mut empty = Boxes::new(Filter::default(), true);
        empty.pick(&folder("src"));
        assert_eq!(wires(&empty), [(1, 0, 0)]);
    }

    #[test]
    fn many_boxes_fit_a_low_panel() {
        let canvas = egui::Rect::from_min_size(egui::pos2(10.0, 700.0), egui::vec2(1000.0, 150.0));
        let mut snarl = Snarl::new();
        for i in 0..30 {
            let at = egui::pos2(APART * (i % 10) as f32, 150.0 * (i / 10) as f32);
            snarl.insert_node(at, Step::Invert);
        }
        let to_screen = fitting(canvas, &snarl, &HashMap::new());
        for (at, _) in snarl.nodes_pos() {
            let on_screen = to_screen * egui::Rect::from_min_size(at, BOX);
            assert!(canvas.contains_rect(on_screen), "{on_screen}");
        }
        // Few of them aren't blown up.
        let mut one = Snarl::new();
        one.insert_node(egui::Pos2::ZERO, Step::Invert);
        assert_eq!(fitting(canvas, &one, &HashMap::new()).scaling, 1.0);
    }
}
