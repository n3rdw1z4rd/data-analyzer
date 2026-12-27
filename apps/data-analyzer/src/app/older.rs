//! Reads the node graph of a project, also one from an older version of the app.

use std::collections::{BTreeMap, HashMap};

use da_analysis::filter::{Appearance, Filter, Start, StartColors, Step};
use da_analysis::linking::{Linker, Same};

/// The settings of a project, by the names they have now. Some had British spelling.
pub fn view(view: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let named = view.into_iter().map(|(name, value)| match &name[..] {
        "colour by" => ("color by".into(), value),
        "colour by change" => ("color by change".into(), value),
        _ => (name, value),
    });
    named.collect()
}

/// The boxes and wires in a project's text. `None` if it makes no sense.
pub fn read(text: &str) -> Option<Filter> {
    let mut all: toml::Table = text.parse().ok()?;
    // Each start had one kind of nodes, where it now has an output for each kind.
    let mut kinds: HashMap<usize, Start> = HashMap::new();
    let boxes = all.get_mut("boxes").and_then(|b| b.as_array_mut());
    for (i, b) in boxes.into_iter().flatten().enumerate() {
        // Links were made by a tool. What it went by is elsewhere in the project.
        let connect = b.get_mut("step").filter(|step| {
            let tool = step.get("Analyze").and_then(toml::Value::as_str);
            tool == Some("Connect")
        });
        if let Some(step) = connect {
            *step = toml::Value::try_from(Step::Link(Linker::Same(Same::default()))).ok()?;
        }
        // One box decided how all nodes look. The project says elsewhere how.
        if let Some(step) = b.get_mut("step").filter(|s| s.as_str() == Some("Look")) {
            let first = Step::Appearance(Appearance::first());
            *step = toml::Value::try_from(first).ok()?;
        }
        let start = b.get_mut("step").and_then(|step| step.get_mut("Start"));
        let Some(start) = start else { continue };
        let kind = match start.as_str() {
            Some("Everything") => Start::Everything,
            Some("Selection") => Start::Selection,
            Some("Pins") => Start::Pins,
            _ => continue,
        };
        kinds.insert(i, kind);
        *start = toml::Value::Table(toml::Table::new());
    }
    let mut filter: Filter = all.try_into().ok()?;
    if !kinds.is_empty() {
        one_start(&mut filter, &kinds);
    }
    Some(filter)
}

/// Make one box of those that each began with one kind of nodes.
fn one_start(filter: &mut Filter, kinds: &HashMap<usize, Start>) {
    // The one that everything came from is where the rest expects it.
    let first = |kind| (0..filter.boxes.len()).find(|i| kinds.get(i) == Some(&kind));
    let Some(kept) = Start::ALL.into_iter().find_map(first) else {
        return;
    };
    let mut colors = StartColors::default();
    for (&i, kind) in kinds {
        let color = filter.boxes[i].color.take();
        match kind {
            Start::Everything => {}
            Start::Selection => colors.selection = colors.selection.or(color),
            Start::Pins => colors.pins = colors.pins.or(color),
        }
    }
    filter.boxes[kept].step = Step::Start(colors);
    for wire in &mut filter.wires {
        if let Some(kind) = kinds.get(&wire.from) {
            (wire.from, wire.output) = (kept, kind.output());
        }
    }
    // Two of a kind may have led to the same place.
    let mut wires = Vec::new();
    for wire in filter.wires.drain(..) {
        if !wires.contains(&wire) {
            wires.push(wire);
        }
    }
    filter.wires = wires;

    // Take out the others. Boxes after them move up a place.
    let goes = |i: usize| i != kept && kinds.contains_key(&i);
    let moved = |i: usize| i - kinds.keys().filter(|&&k| k < i && goes(k)).count();
    for wire in &mut filter.wires {
        (wire.from, wire.to) = (moved(wire.from), moved(wire.to));
    }
    let mut i = 0;
    filter.boxes.retain(|_| {
        i += 1;
        !goes(i - 1)
    });
}

#[cfg(test)]
mod tests {
    use da_analysis::filter::Show;

    use super::*;

    #[test]
    fn several_starts_become_one() {
        // Selection, pins and everything all lead to the end, everything by two boxes.
        let start = |kind: &str| format!("[[boxes]]\nat = [1.0, 2.0]\nstep.Start = \"{kind}\"\n");
        let mut text = start("Selection") + "colour = [1, 2, 3]\n";
        text += "[[boxes]]\nat = [9.0, 0.0]\nstep.Show = \"FadeRest\"\n";
        text += &["Everything", "Pins", "Everything"].map(start).concat();
        text += "[[boxes]]\nat = [9.0, 0.0]\nstep = \"Invert\"\n";
        for (from, to) in [(0, 1), (2, 5), (3, 1), (4, 5), (5, 1)] {
            text += &format!("[[wires]]\nfrom = {from}\nto = {to}\ninput = 0\n");
        }
        let filter = read(&text).unwrap();
        assert_eq!(filter.check(), Ok(()));
        assert_eq!(filter.boxes.len(), 3);
        let colors = StartColors {
            selection: Some([1, 2, 3]),
            pins: None,
        };
        assert_eq!(filter.boxes[1].step, Step::Start(colors));
        assert!(filter.boxes.iter().all(|b| b.color.is_none()));
        let wires: Vec<_> = filter
            .wires
            .iter()
            .map(|w| (w.from, w.output, w.to))
            .collect();
        assert_eq!(wires, [(1, 1, 0), (1, 0, 2), (1, 2, 0), (2, 0, 0)]);
        // Written as it is now, it stays the same.
        assert_eq!(read(&toml::to_string(&filter).unwrap()), Some(filter));
    }

    #[test]
    fn reads_what_was_spelled_another_way() {
        let text = "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep = \"Look\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Show.Colour = [1, 2, 3]\n";
        let steps: Vec<Step> = read(text)
            .unwrap()
            .boxes
            .into_iter()
            .map(|b| b.step)
            .collect();
        let first = Step::Appearance(Appearance::first());
        assert_eq!(steps, [first, Step::Show(Show::Color([1, 2, 3]))]);
        let old = BTreeMap::from([("colour by".to_string(), "kind".to_string())]);
        assert_eq!(view(old)["color by"], "kind");
    }

    #[test]
    fn refuses_nonsense() {
        assert_eq!(read("boxes = 3"), None);
        assert_eq!(read("[[boxes]]\nstep.Start = 7"), None);
        assert_eq!(read("wires = []").map(|f| f.boxes.len()), Some(0));
        // A wire from nowhere is for `check` to find.
        let text = "[[boxes]]\nat = [0.0, 0.0]\nstep.Start = \"Pins\"\n\
                    [[wires]]\nfrom = 7\nto = 9\ninput = 0\n";
        assert!(read(text).unwrap().check().is_err());
    }
}
