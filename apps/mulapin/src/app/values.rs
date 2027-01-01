//! Tools that turn columns into something else, such as text into x and y. Those become
//! details like any other, for as long as the tool is there.

use std::collections::BTreeMap;
use std::sync::Arc;

use da_analysis::extract::Convert;
use da_analysis::{alike, extract};
use da_core::time::format;
use da_core::{Column, Values};
use eframe::egui;

use super::App;
use super::details;
use super::looks::Controls;
use super::removing::Along3;
use crate::columns;
use crate::dataset::{Along, Dataset};

/// Where a project says which columns are from such tools.
fn key(how: Convert) -> String {
    match how {
        // From when each had a tool of its own.
        Convert::Numbers => "numbers from text".into(),
        Convert::Time => "times from text".into(),
        how => format!("converted to {}", how.title()),
    }
}

/// How tall a row of the table is.
const ROW: f32 = 24.0;
/// How tall the table gets before it scrolls.
const MOST_TALL: f32 = 300.0;
/// Longer names are cut off, in characters.
const LONGEST: usize = 24;

/// For everything that was converted, and the column it's from: the new columns.
pub type Extracted = BTreeMap<(Convert, String), Vec<String>>;

/// The columns that a project's tools made. Only those that are still there.
pub fn restore(d: &Dataset, view: &BTreeMap<String, String>) -> Extracted {
    let is_there = |name: &String| d.network.columns.iter().any(|c| c.name == *name);
    let mut all = Extracted::new();
    for how in Convert::ALL {
        let read = view
            .get(&key(how))
            .and_then(|text| toml::from_str(text).ok());
        let found: BTreeMap<String, Vec<String>> = read.unwrap_or_default();
        let found = found
            .into_iter()
            .filter(|(_, made)| made.iter().all(is_there));
        all.extend(found.map(|(name, made)| ((how, name), made)));
    }
    all
}

/// Write down which columns are from such tools.
pub fn save(all: &Extracted, put: &mut impl FnMut(&str, String)) {
    for how in Convert::ALL {
        let these = all.iter().filter(|((r, _), _)| *r == how);
        let these: BTreeMap<_, _> = these.map(|((_, name), made)| (name, made)).collect();
        if let (false, Ok(text)) = (these.is_empty(), toml::to_string(&these)) {
            put(&key(how), text);
        }
    }
}

impl Dataset {
    /// Convert a column, and add what comes of it as new ones.
    fn extract(&mut self, how: Convert, name: &str) {
        let Some(column) = self.network.columns.iter().find(|c| c.name == name) else {
            return;
        };
        let is_places = matches!(how, Convert::Numbers | Convert::Xy)
            && self.coordinates.is_none()
            && matches!(&column.values, Values::Text(texts) if extract::has_points(texts));
        let found = how.read(name, &column.values);
        // Rust: copies the network only if something else still uses it.
        let network = Arc::make_mut(&mut self.network);
        let add = |(title, values): (String, Values)| {
            let [place] = columns::put(network, None, [&title], [values]);
            place
        };
        let places: Vec<usize> = found.into_iter().map(add).collect();
        let made = places.iter().map(|&p| network.columns[p].name.clone());
        self.extracted.insert((how, name.into()), made.collect());
        if let ([x, y], true) = (&places[..], is_places) {
            // Latitude first.
            self.coordinates = Some((*y, *x));
        }
        self.columns_changed();
    }

    /// Take out columns. Whatever used them does without, and `moved` says where each of
    /// the others is now.
    pub(super) fn drop_columns(&mut self, names: &[String]) -> Vec<Option<usize>> {
        let mut left = 0;
        let mut moved = Vec::new();
        for column in &self.network.columns {
            let stays = !names.contains(&column.name);
            moved.push(stays.then_some(left));
            left += usize::from(stays);
        }
        Arc::make_mut(&mut self.network)
            .columns
            .retain(|c| !names.contains(&c.name));
        let to = |place: usize| moved[place];
        // What the analyses found is in columns of its own, which all stay.
        let shift = |place: &mut usize| *place = moved[*place].unwrap_or(*place);
        if let Some(groups) = &mut self.groups {
            shift(&mut groups.column);
            shift(&mut groups.certainty);
        }
        if let Some(keys) = &mut self.keys {
            keys.columns.iter_mut().for_each(shift);
        }
        if let Some(layering) = &mut self.layering {
            layering.columns.iter_mut().for_each(shift);
        }
        if let Some(odd) = &mut self.oddities {
            odd.columns.iter_mut().for_each(shift);
            shift(&mut odd.by);
        }
        self.coordinates = self.coordinates.and_then(|(a, b)| to(a).zip(to(b)));
        for along in &mut self.along {
            if let Along::Column { column, .. } = along {
                match to(*column) {
                    Some(place) => *column = place,
                    None => *along = Along::Flat,
                }
            }
        }
        self.columns_changed();
        moved
    }

    /// Look at the columns again.
    fn columns_changed(&mut self) {
        self.summaries = self.network.summaries();
        self.fields = alike::fields(&self.network, &self.summaries);
        self.resize();
    }
}

impl App {
    /// Read what tools ask for, and take out what none asks for anymore.
    pub(super) fn update_values(&mut self, ctx: &egui::Context) {
        // Something that's still being worked out would bring back the old columns.
        if !self.can_find() || self.bench.is_some() {
            return;
        }
        let Some(d) = &mut self.dataset else { return };
        let wanted = self.tools.conversions();
        let is_new = |text: &&(Convert, String)| !d.extracted.contains_key(*text);
        // Which columns there are is up to each version's file.
        let can_add = d.versions.is_none();
        let new: Vec<(Convert, String)> = wanted
            .iter()
            .filter(is_new)
            .filter(|(_, name)| can_add && d.network.columns.iter().any(|c| c.name == *name))
            .cloned()
            .collect();
        let old = d.extracted.keys().filter(|text| !wanted.contains(text));
        let old: Vec<(Convert, String)> = old.cloned().collect();
        if new.is_empty() && old.is_empty() {
            return;
        }

        let before = Along3::new(d);
        let gone: Vec<String> = old
            .iter()
            .flat_map(|text| d.extracted.remove(text).unwrap_or_default())
            .collect();
        if !gone.is_empty() {
            self.drop_columns(&gone);
        }
        let Some(d) = &mut self.dataset else { return };
        for (how, name) in &new {
            d.extract(*how, name);
        }
        self.columns_replaced(ctx, &before);
    }
}

impl Controls<'_> {
    /// Every column, with what to turn it into and what came of that. The last is left out
    /// if it has to be `narrow`.
    pub fn table(
        &mut self,
        ui: &mut egui::Ui,
        chosen: &mut BTreeMap<String, Convert>,
        narrow: bool,
    ) {
        let d = self.dataset;
        if d.versions.is_some() {
            ui.weak("Not in a network with versions");
            return;
        }
        // Those of the data itself, not what tools added.
        let columns = d.listed().map(|(_, column)| column);
        let columns: Vec<&Column> = columns.filter(|c| d.made_by(&c.name).is_none()).collect();
        let tall = (columns.len() as f32 * ROW).clamp(ROW, MOST_TALL);
        let list = egui::ScrollArea::vertical()
            .id_salt("columns")
            .max_height(tall)
            // Or it would shrink, as tools have no height to begin with.
            .min_scrolled_height(tall)
            .auto_shrink([true, false])
            .show(ui, |ui| {
                self.scroll_list(ui);
                egui::Grid::new("columns").num_columns(4).show(ui, |ui| {
                    for column in columns {
                        self.convert(ui, column, chosen, narrow);
                        ui.end_row();
                    }
                });
            });
        self.lists.push(list.inner_rect);
    }

    /// One row of that.
    fn convert(
        &self,
        ui: &mut egui::Ui,
        column: &Column,
        chosen: &mut BTreeMap<String, Convert>,
        narrow: bool,
    ) {
        let d = self.dataset;
        let name = &column.name;
        ui.label(details::cut(name, LONGEST)).on_hover_text(name);
        let example = column.values.example().unwrap_or_default();
        ui.weak(details::shorten(&example)).on_hover_text(example);
        let now = chosen.get(name).copied();
        let mut new = now;
        egui::ComboBox::from_id_salt(name)
            .selected_text(now.map_or("as it is", Convert::title))
            .height(300.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut new, None, "as it is");
                for &how in Convert::choices(&column.values) {
                    ui.selectable_value(&mut new, Some(how), how.title());
                }
            });
        if new != now {
            match new {
                Some(how) => chosen.insert(name.clone(), how),
                None => chosen.remove(name),
            };
        }
        let made = now.and_then(|how| d.extracted.get(&(how, name.clone())));
        match made {
            None => {
                ui.label("");
            }
            Some(made) if narrow => {
                // What goes wrong still shows, or it'd be a riddle.
                if made.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, "!")
                        .on_hover_text("nothing like that in it");
                }
            }
            Some(made) if made.is_empty() => {
                let color = ui.visuals().warn_fg_color;
                ui.colored_label(color, "nothing like that in it");
            }
            Some(made) => {
                // All begin with the name of the column, which is there already.
                let short = made
                    .iter()
                    .map(|m| m.strip_prefix(&name[..]).unwrap_or(m).trim());
                let short: Vec<&str> = short.collect();
                let all = made.iter().filter_map(|m| {
                    let column = d.network.columns.iter().find(|c| c.name == *m)?;
                    Some(range(column))
                });
                let all: Vec<String> = all.collect();
                ui.weak(format!("+ {}", short.join(", ")))
                    .on_hover_text(all.join("\n"));
            }
        }
    }
}

/// A column's name, and the lowest and highest of its values.
fn range(column: &Column) -> String {
    let name = &column.name;
    match &column.values {
        Values::Number(numbers) => {
            let known = || numbers.iter().flatten().copied();
            let low = known().fold(f64::INFINITY, f64::min);
            let high = known().fold(f64::NEG_INFINITY, f64::max);
            format!("{name}: {low} to {high}")
        }
        Values::Time(times) => {
            let known = || times.iter().flatten().copied();
            match (known().min(), known().max()) {
                (Some(first), Some(last)) => {
                    format!("{name}: {} to {}", format(first), format(last))
                }
                _ => name.clone(),
            }
        }
        Values::Text(_) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use da_core::sample::Sample;

    use super::*;
    use crate::dataset::Source;

    #[test]
    fn numbers_come_and_go_with_their_tool() {
        let sample = Sample {
            rows: 100,
            ..Sample::default()
        };
        let mut d = Dataset::load(&Source::Sample(sample)).unwrap();
        let before = d.network.clone();
        assert_eq!(d.coordinates, None);
        d.extract(Convert::Numbers, "string3");
        let made = d.extracted[&(Convert::Numbers, "string3".to_string())].clone();
        assert_eq!(made, ["string3 x", "string3 y"]);
        let (x, y) = (before.columns.len(), before.columns.len() + 1);
        assert_eq!(d.coordinates, Some((y, x)));
        let show = |c: usize| d.network.columns[c].values.show(0);
        let text = d.network.columns[8].values.show(0);
        let numbers = extract::numbers(&text);
        assert_eq!(
            (show(x), show(y)),
            (numbers[0].to_string(), numbers[1].to_string())
        );

        // Something added later moves up when the numbers go, and an axis along them
        // becomes flat.
        let more = Values::Number(vec![Some(1.0); 100]);
        let network = Arc::make_mut(&mut d.network);
        let [later] = columns::put(network, None, ["later"], [more]);
        d.columns_changed();
        let column = |column| Along::Column {
            column,
            part: da_analysis::axes::Part::Whole,
            log: false,
        };
        d.along = [column(x), column(later), Along::Flat];
        let moved = d.drop_columns(&made);
        assert_eq!((moved[x], moved[later]), (None, Some(x)));
        assert_eq!(d.coordinates, None);
        assert_eq!(d.along, [Along::Flat, column(x), Along::Flat]);
        assert_eq!(d.network.columns[..x], before.columns[..]);
        assert_eq!(d.summaries.len(), d.network.columns.len());
    }

    #[test]
    fn names_are_listed_first_and_kept_once() {
        let mut d = Dataset::load(&Source::Sample(Sample::default())).unwrap();
        let listed = |d: &Dataset| -> Vec<String> {
            let names = d.listed().map(|(_, c)| c.name.clone());
            names.take(2).collect()
        };
        assert_eq!(listed(&d), ["id", "int1"]);
        // As numbers, so they can go along an axis.
        let (place, names) = d.listed().next().unwrap();
        assert!(matches!(&names.values, Values::Number(n) if n[4] == Some(5.0)));
        assert_eq!(d.about().count(), d.network.columns.len() - 1);
        assert!(d.made_by("id").is_none());

        // Saved and opened again, there's still just one.
        let count = d.network.columns.len();
        let file =
            std::env::temp_dir().join(format!("mulapin-names-{}.network", std::process::id()));
        let view = BTreeMap::from([("names are".to_string(), "id".to_string())]);
        da_io::project::save(&file, &d.network, &d.places, &view, None, None).unwrap();
        let again = Dataset::load(&Source::File(file.clone())).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            (again.names_are.as_str(), listed(&again)),
            ("id", listed(&d))
        );
        assert_eq!(again.network.columns.len(), count);

        // One that a tool made says what it's from, and going away takes nothing along.
        d.extract(Convert::Xy, "string3");
        assert_eq!(d.source_of("string3 x"), Some("string3"));
        assert_eq!(d.source_of("string3"), None);
        d.drop_columns(&["int1".to_string()]);
        assert_eq!(d.listed().next().unwrap().0, place - 1);
    }

    #[test]
    fn which_ones_they_are_is_kept() {
        let mut d = Dataset::load(&Source::Sample(Sample::default())).unwrap();
        d.extract(Convert::Numbers, "string3");
        d.extract(Convert::Time, "time_stamp");
        let mut view = BTreeMap::new();
        save(&d.extracted, &mut |name, value| {
            view.insert(name.to_string(), value);
        });
        assert_eq!(restore(&d, &view), d.extracted);
        assert_eq!(d.extracted.len(), 2);
        let made = &d.extracted[&(Convert::Time, "time_stamp".to_string())];
        assert_eq!(made, &["time_stamp time"]);
        let last = d.network.columns.last().unwrap();
        assert!(matches!(&last.values, Values::Time(t) if t.iter().all(Option::is_some)));
        d.drop_columns(&["string3 y".to_string()]);
        // The time is still there.
        assert_eq!(restore(&d, &view).len(), 1);
        // What's newer has a line of its own in the project.
        d.extract(Convert::Rgb, "string1");
        save(&d.extracted, &mut |name, value| {
            view.insert(name.to_string(), value);
        });
        let made = &restore(&d, &view)[&(Convert::Rgb, "string1".to_string())];
        assert_eq!(made.last().unwrap(), "string1 color");
        // Text without any dates makes no column.
        d.extract(Convert::Time, "string2");
        assert!(d.extracted[&(Convert::Time, "string2".to_string())].is_empty());
    }
}
