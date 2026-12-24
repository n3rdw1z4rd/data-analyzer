//! Measures drawing speed while the camera orbits, in the real window.

use std::fmt::Write as _;
use std::time::Instant;

/// Frames in this time after a change don't count.
const SETTLE_S: f32 = 1.0;
const MEASURE_S: f32 = 5.0;
/// The plan's target.
const TARGET_FPS: f32 = 60.0;

pub struct Stage {
    pub name: &'static str,
    /// Share of links drawn, in percent.
    pub links_percent: f32,
    /// Eye distance, relative to showing the whole network.
    pub distance: f32,
    pub smooth: bool,
}

const fn stage(name: &'static str, links_percent: f32, distance: f32, smooth: bool) -> Stage {
    Stage {
        name,
        links_percent,
        distance,
        smooth,
    }
}

/// Close up is the hard case: links cover the whole view, many deep.
const STAGES: [Stage; 6] = [
    stage("all links, whole network", 100.0, 1.0, true),
    stage("all links, close up", 100.0, 0.35, true),
    stage("all links, close up, not smoothed", 100.0, 0.35, false),
    stage("strongest 25%, close up", 25.0, 0.35, true),
    stage("strongest 10%, close up", 10.0, 0.35, true),
    stage("no links, close up", 0.0, 0.35, true),
];

struct Row {
    name: &'static str,
    frames: usize,
    avg_ms: f32,
    p99_ms: f32,
    max_ms: f32,
    gpu_ms: Option<f32>,
}

pub struct Bench {
    stage: usize,
    /// When this stage drew its first frame.
    started: Option<Instant>,
    last: Instant,
    frames_ms: Vec<f32>,
    gpu_ms: Vec<f32>,
    rows: Vec<Row>,
    lost_focus: bool,
}

/// The middle value, or `None` for an empty list.
fn median(values: &mut [f32]) -> Option<f32> {
    values.sort_unstable_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

fn summarise(name: &'static str, frames: &mut [f32], gpu: &mut [f32]) -> Row {
    frames.sort_unstable_by(f32::total_cmp);
    let n = frames.len().max(1);
    Row {
        name,
        frames: frames.len(),
        avg_ms: frames.iter().sum::<f32>() / n as f32,
        p99_ms: frames
            .get((n * 99).div_ceil(100) - 1)
            .copied()
            .unwrap_or(0.0),
        max_ms: frames.last().copied().unwrap_or(0.0),
        gpu_ms: median(gpu),
    }
}

impl Bench {
    pub fn new() -> Self {
        Self {
            stage: 0,
            started: None,
            last: Instant::now(),
            frames_ms: Vec::new(),
            gpu_ms: Vec::new(),
            rows: Vec::new(),
            lost_focus: false,
        }
    }

    pub fn progress(&self) -> String {
        format!(
            "Measuring {} of {}",
            (self.stage + 1).min(STAGES.len()),
            STAGES.len()
        )
    }

    /// Count the frame that just started. Returns what to draw, or `None` when
    /// everything has been measured.
    pub fn next(&mut self, gpu_ms: Option<f32>, focused: bool) -> Option<&'static Stage> {
        let now = Instant::now();
        let frame_ms = (now - self.last).as_secs_f32() * 1e3;
        self.last = now;
        self.lost_focus |= !focused;
        let started = *self.started.get_or_insert(now);
        let t = (now - started).as_secs_f32();
        if t > SETTLE_S {
            self.frames_ms.push(frame_ms);
            self.gpu_ms.extend(gpu_ms);
        }
        if t > SETTLE_S + MEASURE_S {
            let name = STAGES[self.stage].name;
            self.rows
                .push(summarise(name, &mut self.frames_ms, &mut self.gpu_ms));
            self.frames_ms.clear();
            self.gpu_ms.clear();
            self.started = None;
            self.stage += 1;
        }
        STAGES.get(self.stage)
    }

    /// The results as a Markdown table.
    pub fn report(&self, machine: &str, network: &str, view: [u32; 2]) -> String {
        let mut s = format!(
            "{machine}\n{network}, view {} x {} pixels\n\n",
            view[0], view[1]
        );
        s += "| scene | FPS | frame avg / p99 / max | GPU |\n|---|---:|---|---:|\n";
        for r in &self.rows {
            let gpu = r.gpu_ms.map_or("n/a".into(), |ms| format!("{ms:.2} ms"));
            // Rust: writing to a `String` can't fail, so the result is ignored.
            let _ = writeln!(
                s,
                "| {} | {:.0} | {:.1} / {:.1} / {:.1} ms | {gpu} |",
                r.name,
                1e3 / r.avg_ms.max(1e-3),
                r.avg_ms,
                r.p99_ms,
                r.max_ms,
            );
        }
        let full = &self.rows[..self.rows.len().min(2)];
        let met = full.len() == 2
            && full
                .iter()
                .all(|r| r.frames > 0 && 1e3 / r.avg_ms >= TARGET_FPS);
        let verdict = if met { "met" } else { "NOT met" };
        let _ = writeln!(
            s,
            "\nTarget ({TARGET_FPS:.0} FPS with all links, both views): {verdict}"
        );
        if self.lost_focus {
            s += "Warning: the window wasn't in front the whole time, which can slow it down.\n";
        }
        if cfg!(debug_assertions) {
            s += "Warning: this is a debug build; use --release.\n";
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_are_right() {
        let mut frames: Vec<f32> = (1..=200).map(|v| v as f32).collect();
        let r = summarise("x", &mut frames, &mut [3.0, 1.0, 2.0]);
        assert_eq!(
            (r.avg_ms, r.p99_ms, r.max_ms, r.gpu_ms),
            (100.5, 198.0, 200.0, Some(2.0))
        );
        let none = summarise("x", &mut [], &mut []);
        assert_eq!((none.frames, none.gpu_ms), (0, None));
    }

    #[test]
    fn the_verdict_needs_both_full_views() {
        let verdict = |ms: [f32; 2]| {
            let mut b = Bench::new();
            for (name, ms) in [("a", ms[0]), ("b", ms[1]), ("c", 1.0)] {
                b.rows.push(summarise(name, &mut [ms], &mut []));
            }
            b.report("", "", [1, 1]).contains(": met")
        };
        assert!(verdict([10.0, 16.0]));
        assert!(!verdict([10.0, 17.0]));
        assert!(!Bench::new().report("", "", [1, 1]).contains(": met"));
    }
}
