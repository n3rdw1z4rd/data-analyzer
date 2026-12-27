//! Boxes that read numbers and times out of text. Those become details like any other, for as
//! long as the box is there.

use std::collections::BTreeMap;
use std::sync::Arc;

use da_analysis::{alike, extract};
use da_core::Values;
use da_core::time::format;
use eframe::egui;

use super::App;
use super::details;
use super::looks::Controls;
use super::matching::Matching;
use crate::columns;
use crate::dataset::{Along, Arrangement, Dataset};

/// What a box reads out of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reading {
    /// Every number there is.
    Numbers,
    /// One date, with or without a time.
    Times,
}

impl Reading {
    const ALL: [Self; 2] = [Self::Numbers, Self::Times];

    /// What its box is called.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Numbers => "To Values",
            Self::Times => "To Time",
        }
    }

    /// Where a project says which columns are from such boxes.
    fn key(self) -> &'static str {
        match self {
            Self::Numbers => "numbers from text",
            Self::Times => "times from text",
        }
    }
}

/// For everything that was read, and the column of text it's from: the new columns.
pub type Extracted = BTreeMap<(Reading, String), Vec<String>>;

/// The columns that a project's boxes made. Only those that are still there.
pub fn restore(d: &Dataset, view: &BTreeMap<String, String>) -> Extracted {
    let is_there = |name: &String| d.network.columns.iter().any(|c| c.name == *name);
    let mut all = Extracted::new();
    for reading in Reading::ALL {
        let read = view
            .get(reading.key())
            .and_then(|text| toml::from_str(text).ok());
        let found: BTreeMap<String, Vec<String>> = read.unwrap_or_default();
        let found = found
            .into_iter()
            .filter(|(_, made)| made.iter().all(is_there));
        all.extend(found.map(|(name, made)| ((reading, name), made)));
    }
    all
}

/// Write down which columns are from such boxes.
pub fn save(all: &Extracted, put: &mut impl FnMut(&str, String)) {
    for reading in Reading::ALL {
        let these = all.iter().filter(|((r, _), _)| *r == reading);
        let these: BTreeMap<_, _> = these.map(|((_, name), made)| (name, made)).collect();
        if let (false, Ok(text)) = (these.is_empty(), toml::to_string(&these)) {
            put(reading.key(), text);
        }
    }
}

impl Dataset {
    /// The text column with this name.
    fn text_column(&self, name: &str) -> Option<&da_core::Words> {
        let column = self.network.columns.iter().find(|c| c.name == name)?;
        match &column.values {
            Values::Text(texts) => Some(texts),
            _ => None,
        }
    }

    /// Read what's in a column of text, and add it as new ones.
    fn extract(&mut self, reading: Reading, name: &str) {
        let Some(texts) = self.text_column(name) else {
            return;
        };
        let is_numbers = reading == Reading::Numbers;
        let is_places = is_numbers && self.coordinates.is_none() && extract::has_points(texts);
        let (titles, found) = match reading {
            Reading::Numbers => {
                let found = extract::columns(texts);
                (extract::titles(name, found.len()), found)
            }
            Reading::Times => match extract::times(texts) {
                // Nothing in it was a time.
                Values::Time(times) if times.iter().all(Option::is_none) => Default::default(),
                times => (vec![format!("{name} time")], vec![times]),
            },
        };
        // Rust: copies the network only if something else still uses it.
        let network = Arc::make_mut(&mut self.network);
        let add = |(title, values): (&String, Values)| {
            let [place] = columns::put(network, None, [title], [values]);
            place
        };
        let places: Vec<usize> = titles.iter().zip(found).map(add).collect();
        let made = places.iter().map(|&p| network.columns[p].name.clone());
        self.extracted
            .insert((reading, name.into()), made.collect());
        if let ([x, y], true) = (&places[..], is_places) {
            // Latitude first.
            self.coordinates = Some((*y, *x));
        }
        self.columns_changed();
    }

    /// Take out columns. Whatever used them does without, and `moved` says where each of
    /// the others is now.
    fn drop_columns(&mut self, names: &[String]) -> Vec<Option<usize>> {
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
        // What the tools found is in columns of its own, which all stay.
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
        self.size_by = self.size_by.and_then(to);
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
    /// Read what boxes ask for, and take out what none asks for any more.
    pub(super) fn update_values(&mut self, ctx: &egui::Context) {
        // Something that's still being worked out would bring back the old columns.
        if !self.can_find() || self.bench.is_some() {
            return;
        }
        let Some(d) = &mut self.dataset else { return };
        let wanted = self.boxes.texts_to_read();
        let is_new = |text: &&(Reading, String)| !d.extracted.contains_key(*text);
        // Which columns there are is up to each version's file.
        let can_add = d.versions.is_none();
        let new: Vec<(Reading, String)> = wanted
            .iter()
            .filter(is_new)
            .filter(|(_, name)| can_add && d.text_column(name).is_some())
            .cloned()
            .collect();
        let old = d.extracted.keys().filter(|text| !wanted.contains(text));
        let old: Vec<(Reading, String)> = old.cloned().collect();
        if new.is_empty() && old.is_empty() {
            return;
        }

        let along = d.along;
        let (arrangement, coordinates) = (d.arrangement, d.coordinates);
        let gone: Vec<String> = old
            .iter()
            .flat_map(|text| d.extracted.remove(text).unwrap_or_default())
            .collect();
        if !gone.is_empty() {
            let moved = d.drop_columns(&gone);
            let to = |place: usize| moved[place];
            // Colours only go by text, so these are all still there.
            self.colouring.column = self.colouring.column.and_then(to);
            self.colour_before = self.colour_before.and_then(to);
            self.odd_by = self.odd_by.and_then(to);
            self.timeline = self.timeline.take().and_then(|mut t| {
                t.column = to(t.column)?;
                Some(t)
            });
            if let Some(table) = &mut self.table {
                table.columns_moved(&moved);
            }
        }
        for (reading, name) in &new {
            d.extract(*reading, name);
        }

        // Nodes can't stay along something that's gone.
        let is_flat = |all: [Along; 3]| all.map(|a| a == Along::Flat);
        let lost_axis = arrangement == Arrangement::Axes && is_flat(along) != is_flat(d.along);
        let lost_globe =
            arrangement == Arrangement::Globe && coordinates.is_some() && d.coordinates.is_none();
        let now = d.along;
        if let Some(table) = &mut self.table {
            table.update(&d.network);
        }
        // There may be more to match on now. What's ticked stays ticked.
        let mut ticked = BTreeMap::new();
        self.matching.save(|name, value| {
            ticked.insert(name.to_string(), value);
        });
        self.matching = Matching::new(d);
        self.matching.restore(&ticked);
        if lost_axis && now != [Along::Flat; 3] {
            self.arrange_on_axes(ctx, now);
        } else if lost_axis || lost_globe {
            self.scatter();
        }
        self.recolour();
        self.scan();
    }
}

impl Controls<'_> {
    /// Choosing the text to read, and what came of it.
    pub fn read_text(&mut self, ui: &mut egui::Ui, reading: Reading, from: &mut String) {
        let d = self.dataset;
        if d.versions.is_some() {
            ui.weak("Not in a network with versions");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("From");
            let shown = match from.as_str() {
                "" => "choose text",
                name => name,
            };
            egui::ComboBox::from_id_salt("text")
                .selected_text(shown.to_string())
                .show_ui(ui, |ui| {
                    let widest = details::widest(&d.network.columns);
                    for column in &d.network.columns {
                        let is_it = *from == column.name;
                        if matches!(column.values, Values::Text(_))
                            && details::line(
                                ui,
                                is_it,
                                &column.name,
                                column.values.example(),
                                widest,
                            )
                        {
                            from.clone_from(&column.name);
                        }
                    }
                });
        });
        match d.extracted.get(&(reading, from.clone())) {
            None => {}
            Some(made) if made.is_empty() => {
                let what = match reading {
                    Reading::Numbers => "There are no numbers in it",
                    Reading::Times => "There are no dates in it",
                };
                ui.colored_label(ui.visuals().warn_fg_color, what);
            }
            Some(made) => {
                for name in made {
                    let column = d.network.columns.iter().find(|c| c.name == *name);
                    match column.map(|c| &c.values) {
                        Some(Values::Number(numbers)) => {
                            let known = || numbers.iter().flatten().copied();
                            let low = known().fold(f64::INFINITY, f64::min);
                            let high = known().fold(f64::NEG_INFINITY, f64::max);
                            ui.weak(format!("{name}: {low} to {high}"));
                        }
                        Some(Values::Time(times)) => {
                            let known = || times.iter().flatten().copied();
                            if let (Some(first), Some(last)) = (known().min(), known().max()) {
                                ui.weak(format!("{name}:"));
                                // Two lines, or the box would cover the next one.
                                ui.weak(format!("{} to", format(first)));
                                ui.weak(format(last));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use da_core::sample::Sample;

    use super::*;
    use crate::dataset::Source;

    #[test]
    fn numbers_come_and_go_with_their_box() {
        let sample = Sample {
            rows: 100,
            ..Sample::default()
        };
        let mut d = Dataset::load(&Source::Sample(sample)).unwrap();
        let before = d.network.clone();
        assert_eq!(d.coordinates, None);
        d.extract(Reading::Numbers, "string3");
        let made = d.extracted[&(Reading::Numbers, "string3".to_string())].clone();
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
        d.size_by = Some(later);
        let column = |column| Along::Column {
            column,
            part: da_analysis::axes::Part::Whole,
            log: false,
        };
        d.along = [column(x), column(later), Along::Flat];
        let moved = d.drop_columns(&made);
        assert_eq!((moved[x], moved[later]), (None, Some(x)));
        assert_eq!((d.size_by, d.coordinates), (Some(x), None));
        assert_eq!(d.along, [Along::Flat, column(x), Along::Flat]);
        assert_eq!(d.network.columns[..x], before.columns[..]);
        assert_eq!(d.summaries.len(), d.network.columns.len());
    }

    #[test]
    fn which_ones_they_are_is_kept() {
        let mut d = Dataset::load(&Source::Sample(Sample::default())).unwrap();
        d.extract(Reading::Numbers, "string3");
        d.extract(Reading::Times, "time_stamp");
        let mut view = BTreeMap::new();
        save(&d.extracted, &mut |name, value| {
            view.insert(name.to_string(), value);
        });
        assert_eq!(restore(&d, &view), d.extracted);
        assert_eq!(d.extracted.len(), 2);
        let made = &d.extracted[&(Reading::Times, "time_stamp".to_string())];
        assert_eq!(made, &["time_stamp time"]);
        let last = d.network.columns.last().unwrap();
        assert!(matches!(&last.values, Values::Time(t) if t.iter().all(Option::is_some)));
        d.drop_columns(&["string3 y".to_string()]);
        // The time is still there.
        assert_eq!(restore(&d, &view).len(), 1);
        // Text without any dates makes no column.
        d.extract(Reading::Times, "string2");
        assert!(d.extracted[&(Reading::Times, "string2".to_string())].is_empty());
    }
}
