//! Decides how many links to draw while the view is moving.
//!
//! Drawing every link of a big network can take longer than one frame of a
//! 60 FPS animation, which looks jittery. So while the view moves, only as many
//! links as the GPU can keep up with are drawn, spread evenly over all of them.
//! Once it stops, all of them are drawn.
//!
//! The number is found by watching how long frames take: more links while every
//! frame is on time, fewer when frames are late.

/// Frames looked at before each decision.
const WINDOW: usize = 20;
/// Frames ignored after a change, while the old ones work their way through.
const SKIP: usize = 3;
/// A frame longer than this missed its turn on a 60 Hz display.
const LATE_MS: f32 = 22.0;
/// 60 FPS.
const TARGET_MS: f32 = 1000.0 / 60.0;
/// Never fewer links than this, however slow the GPU is.
const FEWEST: f32 = 2_000.0;
/// Where the search starts. Modest, so the first movement is smooth.
const START: f32 = 50_000.0;

/// Finds how many links can be drawn at 60 FPS.
pub struct Detail {
    /// Links to draw while moving.
    budget: f32,
    /// The smallest number that turned out to be too many. Staying below it
    /// keeps the search from repeatedly causing the late frames it avoids.
    too_many: f32,
    /// Frame times since the last decision, in milliseconds.
    frames_ms: Vec<f32>,
    /// Frames still to ignore.
    skip: usize,
}

impl Detail {
    /// Start searching from a modest number of links.
    pub fn new() -> Self {
        Self {
            budget: START,
            too_many: f32::INFINITY,
            frames_ms: Vec::new(),
            skip: SKIP,
        }
    }

    /// How many links to draw while moving, out of `total`.
    pub fn links(&self, total: u32) -> u32 {
        // Rust: `as` from a float to an integer saturates; it never wraps.
        total.min(self.budget as u32)
    }

    /// The view stopped or started moving, so nearby frame times mean nothing.
    pub fn pause(&mut self) {
        self.frames_ms.clear();
        self.skip = SKIP;
    }

    /// The cost per link changed, by zooming for example. Keep the current
    /// number, but allow the search to go higher again.
    pub fn forget_limit(&mut self) {
        self.too_many = f32::INFINITY;
        self.pause();
    }

    /// Learn from one frame drawn while moving.
    pub fn record(&mut self, frame_ms: f32, total: u32) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        self.frames_ms.push(frame_ms);
        if self.frames_ms.len() < WINDOW {
            return;
        }
        let average = self.frames_ms.iter().sum::<f32>() / WINDOW as f32;
        let late = self.frames_ms.iter().filter(|&&ms| ms > LATE_MS).count();
        // One late frame can be chance (another program, say). Two are a pattern.
        if late >= 2 || average > TARGET_MS * 1.08 {
            let drawn = self.budget.min(total as f32);
            self.too_many = drawn;
            self.budget = (drawn * (TARGET_MS / average).clamp(0.3, 1.0) * 0.8).max(FEWEST);
        } else if late == 0 && average < TARGET_MS * 1.03 && self.budget < total as f32 {
            self.budget = (self.budget * 1.3)
                .min(self.too_many * 0.85)
                .max(self.budget);
        }
        self.pause();
    }
}

/// How see-through links should be when only `shown` of `total` are drawn, so
/// the picture keeps about the same brightness as with all of them.
pub fn matching_opacity(opacity: f32, shown: u32, total: u32) -> f32 {
    if shown == 0 || shown >= total {
        return opacity;
    }
    // Stacking n layers of opacity a lets (1 − a)^n of the light through. One
    // link now stands for total / shown links, so it blocks as much as they did.
    1.0 - (1.0 - opacity).powf(total as f32 / shown as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run against a made-up GPU for a while. Returns the links drawn per frame.
    fn simulate(ms_per_link: f32, display_ms: f32, total: u32) -> Vec<u32> {
        let mut d = Detail::new();
        (0..2_000)
            .map(|_| {
                let links = d.links(total);
                // A frame waits for the display's next refresh.
                let work = 2.0 + links as f32 * ms_per_link;
                d.record((work / display_ms).ceil().max(1.0) * display_ms, total);
                links
            })
            .collect()
    }

    #[test]
    fn settles_on_a_smooth_number_and_stays() {
        // 100 ms for all 500,000 links, like an M5 close up; about 73,000 fit.
        let links = simulate(0.0002, TARGET_MS, 500_000);
        let end = &links[1_000..];
        assert!(
            end.iter().all(|&n| n == end[0]),
            "still changing: {:?}",
            &end[..5]
        );
        assert!((50_000..73_500).contains(&end[0]), "{}", end[0]);
    }

    #[test]
    fn fast_gpus_draw_everything() {
        for display_ms in [TARGET_MS, 1000.0 / 120.0] {
            assert_eq!(
                *simulate(0.00001, display_ms, 500_000).last().unwrap(),
                500_000
            );
        }
    }

    #[test]
    fn slow_gpus_keep_a_few_links() {
        assert_eq!(
            *simulate(1.0, TARGET_MS, 500_000).last().unwrap(),
            FEWEST as u32
        );
        assert_eq!(*simulate(1.0, TARGET_MS, 100).last().unwrap(), 100);
    }

    #[test]
    fn one_late_frame_changes_nothing() {
        let mut d = Detail::new();
        d.too_many = START / 0.85;
        for i in 0..200 {
            d.record(if i % 50 == 10 { 40.0 } else { TARGET_MS }, 500_000);
        }
        assert!(d.budget >= START - 1.0, "{}", d.budget);
    }

    #[test]
    fn fewer_links_are_less_see_through() {
        assert_eq!(matching_opacity(0.06, 10, 10), 0.06);
        assert_eq!(matching_opacity(0.06, 0, 10), 0.06);
        let a = matching_opacity(0.1, 5, 10);
        assert!((a - 0.19).abs() < 1e-5, "{a}");
        assert!(matching_opacity(0.5, 1, 1_000_000) <= 1.0);
    }
}
