//! Switching single tools off and on. A tool that's off stays where it is, and nodes go
//! through it as if it weren't there. What it had decided is kept until it's on again.

use std::collections::BTreeMap;

use da_analysis::filter::Step;
use eframe::egui;

use super::App;
use super::looks::Looks;
use super::removing::Present;
use crate::timeline::Timeline;

/// What projects put before the names of settings that are kept for a tool that's off.
const OFF: &str = "off ";

/// What tools that are off had decided.
#[derive(Default)]
pub(super) struct Resting {
    /// Where nodes were. Also if that went by a column that another tool made.
    pub layout: Option<Looks>,
    pub time: Option<Moment>,
    /// The version that was looked at, and the one it was compared with.
    version: Option<(usize, Option<usize>)>,
    /// A tool was switched on, so bring back what's possible. It may have to wait for what
    /// an analysis finds.
    is_back: bool,
}

/// Where a Timeline tool was.
pub(super) struct Moment {
    /// The column it goes by.
    pub column: String,
    at: f64,
    width: f64,
    building: bool,
    /// All of it, unless it's from a project that was opened.
    pub timeline: Option<Timeline>,
}

impl Moment {
    fn new(column: String, timeline: &Timeline) -> Self {
        Self {
            column,
            at: timeline.at,
            width: timeline.width,
            building: timeline.building,
            timeline: Some(timeline.clone()),
        }
    }
}

impl Resting {
    /// Write it down for a project or a node graph.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        let mut put = |name: &str, value: String| put(&format!("{OFF}{name}"), value);
        if let Some(looks) = &self.layout {
            looks.save(&mut put);
        }
        // After the layout's settings, which have a time of their own.
        if let Some(time) = &self.time {
            put("time", time.column.clone());
            put("time at", time.at.to_string());
            put("time width", time.width.to_string());
            put("time builds up", time.building.to_string());
        }
    }

    /// What was written down. `now` is for settings that are missing.
    pub fn read(settings: &BTreeMap<String, String>, now: Looks) -> Self {
        let own = settings.iter().filter_map(|(name, value)| {
            let name = name.strip_prefix(OFF)?;
            Some((name.to_string(), value.clone()))
        });
        let own: BTreeMap<String, String> = own.collect();
        let number = |name: &str| {
            let number: f64 = own.get(name)?.parse().ok()?;
            number.is_finite().then_some(number)
        };
        let time = own.get("time").and_then(|column| {
            Some(Moment {
                column: column.clone(),
                at: number("time at")?,
                width: number("time width")?,
                building: own.get("time builds up").is_none_or(|v| v != "false"),
                timeline: None,
            })
        });
        let has_layout = own.contains_key("arrangement");
        Self {
            layout: has_layout.then(|| Looks::read(&own, now).without_time()),
            time,
            ..Self::default()
        }
    }
}

impl App {
    /// Keep what tools had decided that were just switched off, and get ready to bring back
    /// what those had that are on again. `looks` is how things were before that.
    pub(super) fn follow_switches(&mut self, before: &Present, looks: &Looks, is_undo: bool) {
        let now = Present::new(&self.tools);
        let is_new_in = |step: &&Step, old: &[Step]| !old.contains(step);
        for step in now.off.iter().filter(|s| is_new_in(s, &before.off)) {
            self.keep_for(step, looks);
        }
        if is_undo {
            // Undo brings back the rest by itself.
            if now.off.is_empty() {
                self.resting = Resting::default();
            }
            return;
        }
        for step in before.off.iter().filter(|s| is_new_in(s, &now.off)) {
            // Or it was taken out.
            if !now.used.contains(step) {
                continue;
            }
            self.resting.is_back = true;
            match step {
                Step::Analyze(analysis) => {
                    self.removed.again.insert(*analysis);
                }
                Step::Layout => {
                    // Where nodes go may have to wait, but this doesn't.
                    if let (Some(kept), Some(d)) = (&self.resting.layout, &mut self.dataset) {
                        d.spread = kept.spread;
                        let scale = kept.scale;
                        self.set_scale(scale);
                    }
                }
                _ => {}
            }
        }
    }

    /// Keep what a tool that was switched off had decided, or what others decided by a
    /// column of it.
    fn keep_for(&mut self, step: &Step, looks: &Looks) {
        let Some(d) = &self.dataset else { return };
        let makes_columns = step.makes_columns();
        let is_made = |name: &String| makes_columns && d.made_by(name).is_some();
        let is_missing = |name: &String| !d.network.columns.iter().any(|c| c.name == *name);

        // If it's still waiting for a column, what's there now is only a stopgap.
        let kept = self.resting.layout.as_ref();
        let is_waiting = kept.is_some_and(|l| l.place_columns().iter().any(is_missing));
        // With the columns that a globe goes by, so that it can wait for them too.
        let looks = &looks.clone().with_globe_of(d);
        let goes_by_it = looks.place_columns().iter().any(is_made);
        if goes_by_it || (*step == Step::Layout && !is_waiting) {
            self.resting.layout = Some(looks.clone());
            self.resting.is_back = false;
        }

        if (*step == Step::Timeline || looks.time.as_ref().is_some_and(is_made))
            && let (Some(column), Some(t)) = (&looks.time, &self.timeline)
        {
            self.resting.time = Some(Moment::new(column.clone(), t));
            self.resting.is_back = false;
        }
        if *step == Step::Timeline {
            let versions = d.several_versions();
            let version = versions.map(|v| (v.now, v.compared.as_ref().map(|c| c.base)));
            self.resting.version = version;
        }
    }

    /// Someone chose something else, so there's no need to bring back what was.
    pub(super) fn forget_resting(&mut self, chosen: &Looks, before: &Looks) {
        if !chosen.has_same_places(before) {
            self.resting.layout = None;
        }
        if chosen.time != before.time {
            self.resting.time = None;
        }
    }

    /// Bring back what tools had decided that are on again, once the columns for that are.
    pub(super) fn resume(&mut self, ctx: &egui::Context) {
        if !self.resting.is_back || self.graph_opening.is_some() || !self.can_find() {
            return;
        }
        let Some(now) = self.looks() else { return };
        let Some(d) = &self.dataset else { return };
        let is_there = |name: &String| d.network.columns.iter().any(|c| c.name == *name);
        let (has_layout, has_timeline) = (
            self.tools.uses(&Step::Layout),
            self.tools.uses(&Step::Timeline),
        );
        let can_place = |l: &mut Looks| has_layout && l.place_columns().iter().all(is_there);
        let can_go = |m: &mut Moment| has_timeline && is_there(&m.column);
        let layout = self.resting.layout.take_if(can_place);
        let time = self.resting.time.take_if(can_go);
        let version = self.resting.version.take_if(|_| has_timeline);

        if let (Some(layout), Some(d)) = (layout, &self.dataset) {
            let looks = now.with_places_of(&layout).that_fit(d);
            self.apply_looks(ctx, &looks, true);
        }
        if let Some(time) = time {
            self.go_back_to(time);
        }
        if let Some((version, base)) = version
            && let Some(count) = self.dataset.as_ref().and_then(|d| d.several_versions())
            && version < count.count()
        {
            self.choose_version(version);
            self.compare_with(base);
        }
        let r = &self.resting;
        self.resting.is_back = r.layout.is_some() || r.time.is_some() || r.version.is_some();
    }

    /// Have the timeline where it was.
    fn go_back_to(&mut self, moment: Moment) {
        let Some(column) = self.column_named(&moment.column) else {
            return;
        };
        if let Some(mut t) = moment.timeline {
            (t.column, t.playing) = (column, false);
            self.timeline = Some(t);
        } else {
            self.set_time(Some(column));
            if let Some(t) = &mut self.timeline {
                t.width = moment.width.clamp(*t.widths().start(), *t.widths().end());
                t.go_to(moment.at);
                t.building = moment.building;
            }
        }
        self.recolor();
    }
}

/// A small switch. Returns whether it was clicked.
pub(super) fn switch(ui: &mut egui::Ui, is_on: bool) -> bool {
    let (rect, button) = ui.allocate_exact_size(egui::vec2(24.0, 14.0), egui::Sense::click());
    let track = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 13.0));
    let radius = track.height() / 2.0;
    let line = ui.style().interact(&button).fg_stroke.color;
    let (fill, knob, x) = match is_on {
        true => (
            ui.visuals().selection.bg_fill,
            egui::Color32::WHITE,
            track.right() - radius,
        ),
        false => (egui::Color32::from_gray(50), line, track.left() + radius),
    };
    let painter = ui.painter();
    painter.rect_filled(track, radius, fill);
    if button.hovered() {
        let edge = egui::Stroke::new(1.0, line);
        painter.rect_stroke(track, radius, edge, egui::StrokeKind::Outside);
    }
    painter.circle_filled(egui::pos2(x, track.center().y), radius - 2.5, knob);
    let hint = match is_on {
        true => "Switch it off. Nodes then go through as if it weren't there.",
        false => "Switch it on",
    };
    button.on_hover_text(hint).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_rests_is_kept_in_projects() {
        let now = Looks::for_tests();
        let kept = now.with_places_of(&Looks::along_for_tests("column|0|0|string3 x"));
        let resting = Resting {
            layout: Some(kept.clone()),
            time: Some(Moment {
                column: "year".into(),
                at: 5.0,
                width: 2.0,
                building: false,
                timeline: None,
            }),
            ..Resting::default()
        };
        let mut view = BTreeMap::new();
        resting.save(&mut |name, value| {
            assert!(view.insert(name.to_string(), value).is_none());
        });
        assert!(view.keys().all(|name| name.starts_with(OFF)));
        let again = Resting::read(&view, now.clone());
        assert_eq!(again.layout, Some(kept));
        let time = again.time.unwrap();
        assert_eq!((time.at, time.width, time.building), (5.0, 2.0, false));

        let nothing = Resting::read(&BTreeMap::new(), now);
        assert!(nothing.layout.is_none() && nothing.time.is_none());
    }
}
