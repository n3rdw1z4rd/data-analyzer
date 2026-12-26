//! Measures drawing speed while the camera orbits, in the real window.

use std::time::Instant;

/// Frames in this time after a change don't count.
const SETTLE_S: f32 = 1.0;
/// The same, for scenes where the app is still finding the number of links.
const SETTLE_AUTOMATIC_S: f32 = 4.0;
const MEASURE_S: f32 = 5.0;
/// The target is 60. A 60 Hz display never shows quite that many, so allow for that.
const TARGET_FPS: f32 = 58.0;

/// One scene to measure.
pub struct Stage {
    pub name: &'static str,
    /// Share of links drawn, in percent.
    pub links_percent: f32,
    /// Let the app choose how many links to draw, as it does in normal use.
    pub automatic: bool,
    /// Eye distance, relative to showing the whole network.
    pub distance: f32,
    pub smooth: bool,
}

const WHOLE: f32 = 1.0;
/// The hard case: links cover the whole view, many deep.
const CLOSE: f32 = 0.35;

const fn automatic(name: &'static str, distance: f32) -> Stage {
    Stage {
        name,
        links_percent: 100.0,
        automatic: true,
        distance,
        smooth: true,
    }
}

const fn fixed(name: &'static str, links_percent: f32, distance: f32, smooth: bool) -> Stage {
    Stage {
        name,
        links_percent,
        automatic: false,
        distance,
        smooth,
    }
}

/// The first two decide whether the target is met.
const STAGES: [Stage; 8] = [
    automatic("automatic, whole network", WHOLE),
    automatic("automatic, close up", CLOSE),
    fixed("all links, whole network", 100.0, WHOLE, true),
    fixed("all links, close up", 100.0, CLOSE, true),
    fixed("all links, close up, not smooth", 100.0, CLOSE, false),
    fixed("strongest 25%, close up", 25.0, CLOSE, true),
    fixed("strongest 10%, close up", 10.0, CLOSE, true),
    fixed("no links, close up", 0.0, CLOSE, true),
];

/// One scene's results.
struct Row {
    name: &'static str,
    frames: usize,
    avg_ms: f32,
    p99_ms: f32,
    max_ms: f32,
    gpu_ms: Option<f32>,
    /// Links drawn in the last frame.
    links: u32,
}

impl Row {
    fn fps(&self) -> f32 {
        if self.frames == 0 {
            return 0.0;
        }
        1e3 / self.avg_ms.max(1e-3)
    }
}

/// A measurement in progress.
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

/// Turn a scene's frame times into one row.
fn summarise(name: &'static str, frames: &mut [f32], gpu: &mut [f32], links: u32) -> Row {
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
        links,
    }
}

impl Bench {
    /// Start from the first scene.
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

    /// For showing in the window.
    pub fn progress(&self) -> String {
        format!(
            "Measuring {} of {}",
            (self.stage + 1).min(STAGES.len()),
            STAGES.len()
        )
    }

    /// Count the frame that just started; the one before drew `links`. Returns what to draw, or `None` when
    /// everything has been measured.
    pub fn next(
        &mut self,
        gpu_ms: Option<f32>,
        focused: bool,
        links: u32,
    ) -> Option<&'static Stage> {
        let now = Instant::now();
        let frame_ms = (now - self.last).as_secs_f32() * 1e3;
        self.last = now;
        self.lost_focus |= !focused;
        let started = *self.started.get_or_insert(now);
        let t = (now - started).as_secs_f32();
        let settle = if self.is_automatic() {
            SETTLE_AUTOMATIC_S
        } else {
            SETTLE_S
        };
        if t > settle {
            self.frames_ms.push(frame_ms);
            self.gpu_ms.extend(gpu_ms);
        }
        if t > settle + MEASURE_S {
            let name = STAGES[self.stage].name;
            self.rows.push(summarise(
                name,
                &mut self.frames_ms,
                &mut self.gpu_ms,
                links,
            ));
            self.frames_ms.clear();
            self.gpu_ms.clear();
            self.started = None;
            self.stage += 1;
        }
        STAGES.get(self.stage)
    }

    /// Whether the app is choosing the number of links itself in this scene.
    pub fn is_automatic(&self) -> bool {
        STAGES.get(self.stage).is_some_and(|s| s.automatic)
    }

    /// The results as a Markdown table, lined up to read well as plain text too.
    pub fn report(&self, machine: &str, network: &str, view: [u32; 2]) -> String {
        let [width, height] = view;
        let mut s = format!("{machine}\n{network}, view {width} x {height} pixels\n\n");
        let mut row = |name: &str, cells: [String; 6]| {
            let cells: String = cells.iter().map(|c| format!(" {c:>7} |")).collect();
            s += &format!("| {name:<31} |{cells}\n");
        };
        let headings = ["FPS", "avg ms", "p99 ms", "max ms", "GPU ms", "links"];
        row("scene", headings.map(String::from));
        row(&"-".repeat(31), headings.map(|_| "------:".into()));
        for r in &self.rows {
            let cells = [
                format!("{:.0}", r.fps()),
                format!("{:.1}", r.avg_ms),
                format!("{:.1}", r.p99_ms),
                format!("{:.1}", r.max_ms),
                r.gpu_ms.map_or("n/a".into(), |ms| format!("{ms:.2}")),
                r.links.to_string(),
            ];
            row(r.name, cells);
        }
        let deciding = &self.rows[..self.rows.len().min(2)];
        let met = deciding.len() == 2 && deciding.iter().all(|r| r.fps() >= TARGET_FPS);
        let verdict = if met { "met" } else { "NOT met" };
        s += &format!("\nTarget (60 FPS in both automatic scenes): {verdict}\n");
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
        let r = summarise("x", &mut frames, &mut [3.0, 1.0, 2.0], 7);
        assert_eq!(
            (r.avg_ms, r.p99_ms, r.max_ms, r.gpu_ms),
            (100.5, 198.0, 200.0, Some(2.0))
        );
        let none = summarise("x", &mut [], &mut [], 0);
        assert_eq!((none.fps(), none.gpu_ms), (0.0, None));
    }

    #[test]
    fn the_verdict_needs_both_automatic_scenes() {
        let verdict = |ms: [f32; 2]| {
            let mut b = Bench::new();
            for (name, ms) in [("a", ms[0]), ("b", ms[1]), ("c", 1.0)] {
                b.rows.push(summarise(name, &mut [ms], &mut [], 0));
            }
            b.report("", "", [1, 1]).contains(": met")
        };
        assert!(verdict([10.0, 16.7]));
        assert!(!verdict([10.0, 18.0]));
        assert!(!Bench::new().report("", "", [1, 1]).contains(": met"));
    }
}
