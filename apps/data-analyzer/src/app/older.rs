//! Reads the node graph of a project, also one from an older version of the app.

use std::collections::BTreeMap;

use da_analysis::extract::Convert;
use da_analysis::filter::{Appearance, ColorBy, Field, Filter, Step, Where};
use da_analysis::linking::{Linker, Same};
use toml::{Table, Value};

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
    let mut all: Table = text.parse().ok()?;
    let list = |all: &mut Table, name| match all.remove(name) {
        Some(Value::Array(list)) => Some(list),
        Some(_) => None,
        None => Some(Vec::new()),
    };
    let (mut boxes, mut wires) = (list(&mut all, "boxes")?, list(&mut all, "wires")?);
    split_starts(&mut boxes, &mut wires)?;
    for b in &mut boxes {
        update(b)?;
    }
    all.insert("boxes".into(), Value::Array(boxes));
    all.insert("wires".into(), Value::Array(wires));
    all.try_into().ok()
}

/// Bring one box up to date.
fn update(b: &mut Value) -> Option<()> {
    let b = b.as_table_mut()?;
    let step = b.get("step")?.clone();
    let inside = |name: &str| step.get(name);
    let look = if step.as_str() == Some("Look") {
        // One box decided how all nodes look. The project says elsewhere how.
        Some(Value::try_from(Appearance::first()).ok()?)
    } else {
        // Then each had a box of its own, where filters say it now.
        inside("Appearance").cloned()
    };
    let new = if let Some(look) = look {
        let mut test = Table::try_from(Where::default()).ok()?;
        test.insert("look".into(), look);
        Value::Table(Table::from_iter([(
            "Where".to_string(),
            Value::Table(test),
        )]))
    } else if inside("Analyze").and_then(Value::as_str) == Some("Connect") {
        // Links were made by a tool. What it went by is elsewhere in the project.
        Value::try_from(Step::Link(Linker::Same(Same::default()))).ok()?
    } else if let Some(name) = inside("Values").and_then(Value::as_str) {
        convert(name, Convert::Numbers)?
    } else if let Some(name) = inside("Times").and_then(Value::as_str) {
        convert(name, Convert::Time)?
    } else {
        step
    };
    b.insert("step".into(), new);

    // Filters had a ring for their color, as other boxes still do.
    let test = b.get_mut("step").and_then(|s| s.get_mut("Where"));
    if test.is_some() {
        let color = b.remove("color").or(b.remove("colour"));
        let color: Option<[u8; 3]> = color.and_then(|c| c.try_into().ok());
        let test = b.get_mut("step").and_then(|s| s.get_mut("Where"));
        if let (Some(color), Some(Value::Table(test))) = (color, test) {
            let look = Appearance {
                color: ColorBy::Custom(color),
                ..Appearance::default()
            };
            test.insert("look".into(), Value::try_from(look).ok()?);
        }
    }
    Some(())
}

/// The box that reads this out of a column.
fn convert(name: &str, how: Convert) -> Option<Value> {
    let is_chosen = !name.is_empty();
    let columns = is_chosen.then(|| (name.to_string(), how));
    Value::try_from(Step::Table(columns.into_iter().collect())).ok()
}

/// The first box could begin with the selection or with pins too, by an output for each.
/// Before that, there was a box for each. Filters do that now.
fn split_starts(boxes: &mut Vec<Value>, wires: &mut Vec<Value>) -> Option<()> {
    const KINDS: [&str; 3] = ["Everything", "Selection", "Pins"];
    let start = |b: &Value| b.get("step").and_then(|s| s.get("Start")).cloned();
    let starts: Vec<(usize, Value)> = (0..)
        .zip(&*boxes)
        .filter_map(|(i, b)| Some((i, start(b)?)))
        .collect();
    if starts.is_empty() {
        return Some(());
    }
    let step = |step: Step| Value::try_from(step).ok();
    let only = |kind: usize| {
        let field = match kind {
            1 => Field::Selected,
            2 => Field::Pinned,
            // Lets everything through.
            _ => Field::Name,
        };
        step(Step::Where(Where {
            field,
            ..Where::default()
        }))
    };
    let wire = |from: usize, to: usize| {
        let ends = [("from", from), ("to", to), ("input", 0)];
        let ends = ends.map(|(name, i)| (name.to_string(), Value::Integer(i as i64)));
        Value::Table(Table::from_iter(ends))
    };
    let new_box = |at: [f64; 2], step: Value| {
        let at = Value::Array(at.map(Value::Float).to_vec());
        Value::Table(Table::from_iter([("at".into(), at), ("step".into(), step)]))
    };

    // The one that everything comes from.
    let is_everything = |v: &Value| v.is_table() || v.as_str() == Some(KINDS[0]);
    let data = match starts.iter().find(|(_, v)| is_everything(v)) {
        Some((i, _)) => *i,
        None => {
            boxes.push(new_box([0.0; 2], step(Step::Data)?));
            boxes.len() - 1
        }
    };
    for (i, start) in &starts {
        if let Some(kind) = start.as_str() {
            let kind = KINDS.iter().position(|k| *k == kind)?;
            if *i != data {
                boxes[*i].as_table_mut()?.insert("step".into(), only(kind)?);
                wires.push(wire(data, *i));
            }
            continue;
        }
        let at = |axis: usize| {
            let at = boxes[*i].get("at")?.get(axis)?;
            at.as_float().or(at.as_integer().map(|n| n as f64))
        };
        let (x, y) = (at(0)?, at(1)?);
        for (kind, name) in [(1, "selection"), (2, "pins")] {
            let new = boxes.len();
            let mut is_used = false;
            for w in wires.iter_mut().filter_map(Value::as_table_mut) {
                let is = |name: &str, i: usize| {
                    w.get(name).and_then(Value::as_integer) == Some(i as i64)
                };
                if is("from", *i) && is("output", kind) {
                    w.insert("from".into(), Value::Integer(new as i64));
                    is_used = true;
                }
            }
            let color = start.get(name);
            if !is_used && color.is_none() {
                continue;
            }
            let mut b = new_box([x + 240.0, y + 260.0 * kind as f64], only(kind)?);
            if let Some(color) = color {
                b.as_table_mut()?.insert("color".into(), color.clone());
            }
            boxes.push(b);
            wires.push(wire(*i, new));
        }
        if *i != data {
            // There can't have been two, but a file can say anything.
            boxes[*i].as_table_mut()?.insert("step".into(), only(0)?);
            wires.push(wire(data, *i));
        }
    }
    let data = boxes[data].as_table_mut()?;
    data.insert("step".into(), step(Step::Data)?);
    data.remove("color");
    data.remove("colour");
    Some(())
}

#[cfg(test)]
mod tests {
    use da_analysis::filter::{Show, SizeBy};

    use super::*;

    fn wires(filter: &Filter) -> Vec<(usize, usize)> {
        filter.wires.iter().map(|w| (w.from, w.to)).collect()
    }

    /// A filter for one of these, perhaps in a color.
    fn only(field: Field, color: Option<[u8; 3]>) -> Step {
        let mut look = Appearance::default();
        if let Some(color) = color {
            look.color = ColorBy::Custom(color);
        }
        Step::Where(Where {
            field,
            look,
            ..Where::default()
        })
    }

    #[test]
    fn a_start_for_each_kind_becomes_filters() {
        // Selection, pins and everything all lead to the end.
        let start = |kind: &str| format!("[[boxes]]\nat = [1.0, 2.0]\nstep.Start = \"{kind}\"\n");
        let mut text = start("Selection") + "colour = [1, 2, 3]\n";
        text += "[[boxes]]\nat = [9.0, 0.0]\nstep.Show = \"FadeRest\"\n";
        text += &["Everything", "Pins"].map(start).concat();
        for (from, to) in [(0, 1), (2, 1), (3, 1)] {
            text += &format!("[[wires]]\nfrom = {from}\nto = {to}\ninput = 0\n");
        }
        let filter = read(&text).unwrap();
        assert_eq!(filter.check(), Ok(()));
        let steps: Vec<&Step> = filter.boxes.iter().map(|b| &b.step).collect();
        let selected = only(Field::Selected, Some([1, 2, 3]));
        let pinned = only(Field::Pinned, None);
        let end = Step::Show(Show::FadeRest);
        assert_eq!(steps, [&selected, &end, &Step::Data, &pinned]);
        assert!(filter.boxes.iter().all(|b| b.color.is_none()));
        assert_eq!(wires(&filter), [(0, 1), (2, 1), (3, 1), (2, 0), (2, 3)]);
        // Written as it is now, it stays the same.
        assert_eq!(read(&toml::to_string(&filter).unwrap()), Some(filter));

        // With pins alone, there was nothing with everything in it.
        let filter = read(&start("Pins")).unwrap();
        assert_eq!((filter.boxes.len(), wires(&filter)), (2, vec![(1, 0)]));
        assert_eq!(filter.boxes[1].step, Step::Data);
    }

    #[test]
    fn outputs_of_the_start_become_filters() {
        let text = "[[boxes]]\nat = [0.0, 0.0]\nstep.Start = { selection = [0, 9, 9] }\n\
                    [[boxes]]\nat = [300.0, 0.0]\nstep.Show = \"FadeRest\"\n\
                    [[boxes]]\nat = [300.0, 90.0]\ncolor = [7, 7, 7]\n\
                    step.Where = { field = \"Name\", test = \"Is\", value = \"a\", not = false }\n\
                    [[wires]]\nfrom = 0\nto = 1\ninput = 0\n\
                    [[wires]]\nfrom = 0\noutput = 2\nto = 2\ninput = 0\n";
        let filter = read(text).unwrap();
        assert_eq!(filter.check(), Ok(()));
        let steps: Vec<&Step> = filter.boxes.iter().map(|b| &b.step).collect();
        assert_eq!(steps[0], &Step::Data);
        // The selection only had a color, and the pins only a wire.
        assert_eq!(steps[3], &only(Field::Selected, Some([0, 9, 9])));
        assert_eq!(steps[4], &only(Field::Pinned, None));
        assert_eq!(wires(&filter), [(0, 1), (4, 2), (0, 3), (0, 4)]);
        let Step::Where(test) = steps[2] else {
            panic!("it's a filter")
        };
        assert_eq!(test.look.color, ColorBy::Custom([7; 3]));
        assert_eq!((&test.value[..], filter.boxes[2].color), ("a", None));
    }

    #[test]
    fn boxes_of_their_own_become_part_of_others() {
        let text = "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep.Values = \"spot\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Times = \"when\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Times = \"\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\n\
                    step.Appearance = { color = { Column = \"kind\" }, size = \"Links\" }\n";
        let filter = read(text).unwrap();
        let steps: Vec<Step> = filter.boxes.into_iter().map(|b| b.step).collect();
        let table = |name: &str, how| Step::Table(BTreeMap::from([(name.to_string(), how)]));
        assert_eq!(steps[0], table("spot", Convert::Numbers));
        assert_eq!(steps[1], table("when", Convert::Time));
        assert_eq!(steps[2], Step::Table(BTreeMap::new()));
        let look = Appearance {
            color: ColorBy::Column("kind".into()),
            size: SizeBy::Links,
        };
        let looks = Where {
            look,
            ..Where::default()
        };
        assert_eq!(steps[3], Step::Where(looks));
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
        let first = Step::Where(Where {
            look: Appearance::first(),
            ..Where::default()
        });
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
