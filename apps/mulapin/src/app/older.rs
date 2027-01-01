//! Reads the node graph of a project, also one from an older version of the app.

use std::collections::BTreeMap;

use da_analysis::extract::Convert;
use da_analysis::filter::{Appearance, Conversion, Field, Filter, Step, Where};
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

/// The tools and wires in a project's text. `None` if it makes no sense.
pub fn read(text: &str) -> Option<Filter> {
    let mut all: Table = text.parse().ok()?;
    let list = |all: &mut Table, name| match all.remove(name) {
        Some(Value::Array(list)) => Some(list),
        Some(_) => None,
        None => Some(Vec::new()),
    };
    let (mut tools, mut wires) = (list(&mut all, "boxes")?, list(&mut all, "wires")?);
    split_starts(&mut tools, &mut wires)?;
    for b in &mut tools {
        update(b)?;
    }
    split_looks(&mut tools, &mut wires)?;
    all.insert("boxes".into(), Value::Array(tools));
    all.insert("wires".into(), Value::Array(wires));
    all.try_into().ok()
}

/// Bring one tool up to date.
fn update(b: &mut Value) -> Option<()> {
    let b = b.as_table_mut()?;
    let step = b.get("step")?.clone();
    let inside = |name: &str| step.get(name);
    let new = if step.as_str() == Some("Look") {
        // One tool decided how all nodes look. The project says elsewhere how.
        Value::try_from(Step::Appearance(Appearance::first())).ok()?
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
    Some(())
}

/// For a while, filters also said what decides how the nodes look that pass. Now a tool
/// after them does, and filters only have one color, as others do.
fn split_looks(tools: &mut Vec<Value>, wires: &mut Vec<Value>) -> Option<()> {
    for i in 0..tools.len() {
        let test = tools[i].get_mut("step").and_then(|s| s.get_mut("Where"));
        let look = test.and_then(Value::as_table_mut);
        let Some(look) = look.and_then(|test| test.remove("look")) else {
            continue;
        };
        let look: Appearance = look.try_into().ok()?;
        let filter: Step = tools[i].get("step")?.clone().try_into().ok()?;
        let look_step = Value::try_from(Step::Appearance(look.clone())).ok()?;
        if filter.is_passing() {
            // It was only there for the look.
            tools[i].as_table_mut()?.insert("step".into(), look_step);
            continue;
        }
        if look.is_same() {
            continue;
        }
        let new = tools.len();
        // Everything that came out of the filter goes through the new tool.
        for w in wires.iter_mut().filter_map(Value::as_table_mut) {
            if w.get("from").and_then(Value::as_integer) == Some(i as i64) {
                w.insert("from".into(), Value::Integer(new as i64));
            }
        }
        let [x, y] = place_of(&tools[i])?;
        tools.push(new_tool([x + 380.0, y], look_step));
        wires.push(wire(i, new));
    }
    Some(())
}

/// A wire into a tool's first input.
fn wire(from: usize, to: usize) -> Value {
    let ends = [("from", from), ("to", to), ("input", 0)];
    let ends = ends.map(|(name, i)| (name.to_string(), Value::Integer(i as i64)));
    Value::Table(Table::from_iter(ends))
}

fn new_tool(at: [f64; 2], step: Value) -> Value {
    let at = Value::Array(at.map(Value::Float).to_vec());
    Value::Table(Table::from_iter([("at".into(), at), ("step".into(), step)]))
}

/// Where a tool is.
fn place_of(b: &Value) -> Option<[f64; 2]> {
    let at = |axis: usize| {
        let at = b.get("at")?.get(axis)?;
        at.as_float().or(at.as_integer().map(|n| n as f64))
    };
    Some([at(0)?, at(1)?])
}

/// The tool that reads this out of a column.
fn convert(name: &str, how: Convert) -> Option<Value> {
    let is_chosen = !name.is_empty();
    let columns = is_chosen.then(|| Conversion {
        column: name.into(),
        to: Some(how),
    });
    Value::try_from(Step::Table(columns.into_iter().collect())).ok()
}

/// The first tool could begin with the selection or with pins too, by an output for each.
/// Before that, there was a tool for each. Filters do that now.
fn split_starts(tools: &mut Vec<Value>, wires: &mut Vec<Value>) -> Option<()> {
    const KINDS: [&str; 3] = ["Everything", "Selection", "Pins"];
    let start = |b: &Value| b.get("step").and_then(|s| s.get("Start")).cloned();
    let starts: Vec<(usize, Value)> = (0..)
        .zip(&*tools)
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

    // The one that everything comes from.
    let is_everything = |v: &Value| v.is_table() || v.as_str() == Some(KINDS[0]);
    let data = match starts.iter().find(|(_, v)| is_everything(v)) {
        Some((i, _)) => *i,
        None => {
            tools.push(new_tool([0.0; 2], step(Step::Data)?));
            tools.len() - 1
        }
    };
    for (i, start) in &starts {
        if let Some(kind) = start.as_str() {
            let kind = KINDS.iter().position(|k| *k == kind)?;
            if *i != data {
                tools[*i].as_table_mut()?.insert("step".into(), only(kind)?);
                wires.push(wire(data, *i));
            }
            continue;
        }
        let [x, y] = place_of(&tools[*i])?;
        for (kind, name) in [(1, "selection"), (2, "pins")] {
            let new = tools.len();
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
            let mut b = new_tool([x + 240.0, y + 260.0 * kind as f64], only(kind)?);
            if let Some(color) = color {
                b.as_table_mut()?.insert("color".into(), color.clone());
            }
            tools.push(b);
            wires.push(wire(*i, new));
        }
        if *i != data {
            // There can't have been two, but a file can say anything.
            tools[*i].as_table_mut()?.insert("step".into(), only(0)?);
            wires.push(wire(data, *i));
        }
    }
    let data = tools[data].as_table_mut()?;
    data.insert("step".into(), step(Step::Data)?);
    data.remove("color");
    data.remove("colour");
    Some(())
}

#[cfg(test)]
mod tests {
    use da_analysis::filter::{ColorBy, Show, SizeBy};

    use super::*;

    fn wires(filter: &Filter) -> Vec<(usize, usize)> {
        filter.wires.iter().map(|w| (w.from, w.to)).collect()
    }

    /// A filter for one of these.
    fn only(field: Field) -> Step {
        Step::Where(Where {
            field,
            ..Where::default()
        })
    }

    fn colored(color: [u8; 3]) -> Step {
        Step::Appearance(Appearance {
            color: ColorBy::Custom(color),
            ..Appearance::default()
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
        let steps: Vec<&Step> = filter.tools.iter().map(|b| &b.step).collect();
        let selected = only(Field::Selected);
        let pinned = only(Field::Pinned);
        let end = Step::Show(Show::FadeRest);
        assert_eq!(steps, [&selected, &end, &Step::Data, &pinned]);
        assert_eq!(filter.tools[0].color, Some([1, 2, 3]));
        assert_eq!(wires(&filter), [(0, 1), (2, 1), (3, 1), (2, 0), (2, 3)]);
        // Written as it is now, it stays the same.
        assert_eq!(read(&toml::to_string(&filter).unwrap()), Some(filter));

        // With pins alone, there was nothing with everything in it.
        let filter = read(&start("Pins")).unwrap();
        assert_eq!((filter.tools.len(), wires(&filter)), (2, vec![(1, 0)]));
        assert_eq!(filter.tools[1].step, Step::Data);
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
        let steps: Vec<&Step> = filter.tools.iter().map(|b| &b.step).collect();
        assert_eq!(steps[0], &Step::Data);
        // The selection only had a color, and the pins only a wire.
        assert_eq!(steps[3], &only(Field::Selected));
        assert_eq!(steps[4], &only(Field::Pinned));
        let colors: Vec<_> = filter.tools[2..].iter().map(|b| b.color).collect();
        assert_eq!(colors, [Some([7; 3]), Some([0, 9, 9]), None]);
        assert_eq!(wires(&filter), [(0, 1), (4, 2), (0, 3), (0, 4)]);
        let Step::Where(test) = steps[2] else {
            panic!("it's a filter")
        };
        assert_eq!(test.value, "a");
    }

    #[test]
    fn tools_of_their_own_become_part_of_others() {
        let text = "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep.Values = \"spot\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Times = \"when\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Times = \"\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\n\
                    step.Appearance = { color = { Column = \"kind\" }, size = \"Links\" }\n";
        let filter = read(text).unwrap();
        let steps: Vec<Step> = filter.tools.into_iter().map(|b| b.step).collect();
        let one = |name: &str, how| Conversion {
            column: name.into(),
            to: Some(how),
        };
        let table = |name: &str, how| Step::Table(vec![one(name, how)]);
        assert_eq!(steps[0], table("spot", Convert::Numbers));
        assert_eq!(steps[1], table("when", Convert::Time));
        assert_eq!(steps[2], Step::Table(vec![Conversion::default()]));
        let look = Appearance {
            color: ColorBy::Column("kind".into()),
            size: SizeBy::Links,
            ..Appearance::default()
        };
        assert_eq!(steps[3], Step::Appearance(look));

        // Later the tool listed every column, and projects said which to convert by name.
        let text = "wires = []\n[[boxes]]\nat = [0.0, 0.0]\n\
                    step.Table = { spot = \"XY\", when = \"TIME\" }\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Table = {}\n";
        let filter = read(text).unwrap();
        let both = vec![one("spot", Convert::Xy), one("when", Convert::Time)];
        assert_eq!(filter.tools[0].step, Step::Table(both));
        assert_eq!(filter.tools[1].step, steps[2]);
        // As they're saved now, unfinished lines are kept too.
        let mut again = filter.clone();
        let mut lines = vec![one("spot", Convert::Xy), one("spot", Convert::Int)];
        lines.push(Conversion::default());
        again.tools[0].step = Step::Table(lines);
        let text = toml::to_string(&again).unwrap();
        assert_eq!(read(&text), Some(again), "{text}");
    }

    #[test]
    fn looks_of_filters_get_a_tool_of_their_own() {
        let filter = |value: &str, look: &str| {
            format!(
                "[[boxes]]\nat = [0.0, 0.0]\nstep.Where = {{ field = \"Name\", \
                 test = \"Is\", value = \"{value}\", not = false{look} }}\n"
            )
        };
        let red = ", look = { color = { Custom = [255, 0, 0] } }";
        let mut text = filter("", red) + &filter("a", red) + &filter("b", "");
        text += "[[boxes]]\nat = [900.0, 0.0]\nstep.Show = \"FadeRest\"\n";
        for (from, to) in [(0, 1), (0, 2), (1, 3), (2, 3)] {
            text += &format!("[[wires]]\nfrom = {from}\nto = {to}\ninput = 0\n");
        }
        let filter = read(&text).unwrap();
        assert_eq!(filter.check(), Ok(()));
        // The first was only there for its look.
        assert_eq!(filter.tools[0].step, colored([255, 0, 0]));
        assert!(matches!(filter.tools[1].step, Step::Where(_)));
        assert_eq!(filter.tools[4].step, colored([255, 0, 0]));
        assert_eq!(wires(&filter), [(0, 1), (0, 2), (4, 3), (2, 3), (1, 4)]);
        assert_eq!(read(&toml::to_string(&filter).unwrap()), Some(filter));
    }

    #[test]
    fn reads_what_was_spelled_another_way() {
        let text = "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep = \"Look\"\n\
                    [[boxes]]\nat = [0.0, 0.0]\nstep.Show.Colour = [1, 2, 3]\n";
        let steps: Vec<Step> = read(text)
            .unwrap()
            .tools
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
        assert_eq!(read("wires = []").map(|f| f.tools.len()), Some(0));
        // A wire from nowhere is for `check` to find.
        let text = "[[boxes]]\nat = [0.0, 0.0]\nstep.Start = \"Pins\"\n\
                    [[wires]]\nfrom = 7\nto = 9\ninput = 0\n";
        assert!(read(text).unwrap().check().is_err());
    }
}
