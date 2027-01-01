//! Time as a filter: which nodes exist at the moment being looked at.

use da_core::{Values, time};

/// Bars in the overview of how many nodes there are over time.
const BARS: usize = 160;

/// A column used as time, and the moment being looked at.
#[derive(Clone)]
pub struct Timeline {
    /// The column it's from.
    pub column: usize,
    values: Vec<Option<f64>>,
    is_date: bool,
    low: f64,
    high: f64,
    /// The moment being looked at.
    pub at: f64,
    /// How far back from that moment nodes still show, unless building up.
    pub width: f64,
    /// Show everything up to the moment, instead of only the latest.
    pub building: bool,
    /// Whether the moment is moving by itself.
    pub playing: bool,
    /// How long playing everything takes, in seconds.
    pub duration: f32,
    /// How many nodes there are in each stretch of time, from 0 to 1.
    pub bars: Vec<f32>,
}

impl Timeline {
    /// Use a column of dates or numbers as time, starting with everything shown.
    /// `None` if it has nothing to go by.
    pub fn new(column: usize, values: &Values) -> Option<Self> {
        let (values, is_date): (Vec<Option<f64>>, bool) = match values {
            Values::Number(v) => (v.clone(), false),
            Values::Time(v) => (v.iter().map(|t| t.map(|t| t as f64)).collect(), true),
            Values::Text(_) => return None,
        };
        let known = || values.iter().flatten().copied();
        let low = known().fold(f64::INFINITY, f64::min);
        let high = known().fold(f64::NEG_INFINITY, f64::max);
        if low > high || !(high - low).is_finite() {
            return None;
        }
        let mut counts = vec![0u32; BARS];
        for value in known() {
            let place = (value - low) / (high - low).max(f64::MIN_POSITIVE) * BARS as f64;
            counts[(place as usize).min(BARS - 1)] += 1;
        }
        let most = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
        // Square roots keep quiet times visible beside busy ones.
        let bars = counts.iter().map(|&c| (c as f32 / most).sqrt()).collect();
        Some(Self {
            column,
            values,
            is_date,
            low,
            high,
            at: high,
            width: (high - low) / 20.0,
            building: true,
            playing: false,
            duration: 20.0,
            bars,
        })
    }

    /// Whether a node shows at this moment. Those without a time never do.
    pub fn shows(&self, node: u32) -> bool {
        let is_now = |v: f64| v <= self.at && (self.building || v >= self.at - self.width);
        self.values[node as usize].is_some_and(is_now)
    }

    /// How many nodes have no time.
    pub fn missing(&self) -> usize {
        self.values.iter().filter(|v| v.is_none()).count()
    }

    /// How many nodes show at this moment, besides those that are `hidden` anyway.
    pub fn count(&self, hidden: &[bool]) -> usize {
        let nodes = 0..self.values.len() as u32;
        nodes
            .filter(|&n| !hidden[n as usize] && self.shows(n))
            .count()
    }

    /// Start or pause. At the end, start over.
    pub fn toggle(&mut self) {
        self.playing = !self.playing;
        if self.playing && self.at >= self.high {
            self.at = self.low;
        }
    }

    /// Move on by `dt` seconds of playing. Returns whether anything changed.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.playing {
            return false;
        }
        self.at += (self.high - self.low) * (dt / self.duration.max(0.1)) as f64;
        if self.at >= self.high {
            self.at = self.high;
            self.playing = false;
        }
        true
    }

    /// The moment as a share of the whole, from 0 to 1.
    pub fn share(&self) -> f32 {
        ((self.at - self.low) / (self.high - self.low).max(f64::MIN_POSITIVE)) as f32
    }

    /// The start of what shows, as a share of the whole.
    pub fn start_share(&self) -> f32 {
        if self.building {
            return 0.0;
        }
        let width = self.width / (self.high - self.low).max(f64::MIN_POSITIVE);
        (self.share() - width as f32).max(0.0)
    }

    /// Look at the moment at a share of the whole.
    pub fn go_to_share(&mut self, share: f32) {
        self.at = self.low + (self.high - self.low) * share.clamp(0.0, 1.0) as f64;
    }

    /// Have the slice begin at a share of the whole. It still ends at the moment.
    pub fn begin_at_share(&mut self, share: f32) {
        let begin = self.low + (self.high - self.low) * share.clamp(0.0, 1.0) as f64;
        let widths = self.widths();
        self.width = (self.at - begin).clamp(*widths.start(), *widths.end());
    }

    /// Look at a moment, as near as there is one.
    pub fn go_to(&mut self, at: f64) {
        self.at = at.clamp(self.low, self.high);
    }

    /// Shortest and longest useful widths.
    pub fn widths(&self) -> std::ops::RangeInclusive<f64> {
        let all = (self.high - self.low).max(f64::MIN_POSITIVE);
        all / 1_000.0..=all
    }

    /// What's being looked at, in words.
    pub fn describe(&self) -> String {
        let to = self.show(self.at);
        if self.building {
            format!("up to {to}")
        } else {
            format!(
                "{} to {to}",
                self.show((self.at - self.width).max(self.low))
            )
        }
    }

    /// The width in words.
    pub fn describe_width(&self) -> String {
        if !self.is_date {
            return self.show(self.width);
        }
        let days = self.width / 86_400.0;
        match days {
            d if d >= 730.0 => format!("{:.1} years", d / 365.25),
            d if d >= 60.0 => format!("{:.1} months", d / 30.44),
            d if d >= 2.0 => format!("{d:.1} days"),
            d => format!("{:.1} hours", d * 24.0),
        }
    }

    fn show(&self, value: f64) -> String {
        if !self.is_date {
            return da_analysis::axes::show(value, (self.high - self.low) / 1_000.0);
        }
        // Over years, the time of day is only noise.
        let text = time::format(value as i64);
        if self.high - self.low > 90.0 * 86_400.0 {
            text.split(' ').next().unwrap_or_default().to_string()
        } else {
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Timeline {
        let values = [Some(0.0), Some(50.0), Some(100.0), None];
        Timeline::new(3, &Values::Number(values.to_vec())).unwrap()
    }

    fn shown(t: &Timeline) -> Vec<u32> {
        (0..4).filter(|&n| t.shows(n)).collect()
    }

    #[test]
    fn starts_with_everything_that_has_a_time() {
        let t = example();
        assert_eq!(shown(&t), [0, 1, 2]);
        assert_eq!((t.count(&[false; 4]), t.missing()), (3, 1));
        assert_eq!(t.count(&[true, false, false, false]), 2);
        assert_eq!((t.start_share(), t.share()), (0.0, 1.0));
    }

    #[test]
    fn a_window_leaves_the_past_behind() {
        let mut t = example();
        t.go_to_share(0.6);
        assert_eq!(shown(&t), [0, 1]);
        t.building = false;
        t.width = 20.0;
        assert_eq!(shown(&t), [1]);
        assert_eq!(t.describe(), "40.0 to 60.0");
        t.begin_at_share(0.1);
        assert!((t.width - 50.0).abs() < 0.001);
        // It can't begin after it ends.
        t.begin_at_share(0.9);
        assert_eq!(t.width, 0.1);
    }

    #[test]
    fn plays_once_and_can_start_over() {
        let mut t = example();
        t.toggle();
        assert_eq!((t.at, shown(&t)), (0.0, vec![0]));
        assert!(t.step(10.0));
        assert_eq!(t.at, 50.0);
        assert!(t.step(11.0) && !t.playing);
        assert_eq!(t.at, 100.0);
        assert!(!t.step(1.0));
    }

    #[test]
    fn dates_read_well() {
        let years = Values::Time(vec![Some(0), Some(86_400 * 3_653)]);
        let t = Timeline::new(0, &years).unwrap();
        assert_eq!(t.describe(), "up to 1980-01-02");
        assert_eq!(t.describe_width(), "6.0 months");
    }

    #[test]
    fn needs_something_to_go_by() {
        assert!(Timeline::new(0, &Values::Number(vec![None])).is_none());
        assert!(Timeline::new(0, &Values::Text(vec!["a"].into())).is_none());
        let single = Timeline::new(0, &Values::Number(vec![Some(5.0)])).unwrap();
        assert!(single.shows(0) && single.share().is_finite());
    }
}
