//! The versions of a network, and which one is being looked at.

use std::sync::Arc;

use crate::comparison::Compared;
use da_core::history::{Change, Span, Version};
use da_core::{History, Network, time};

/// Bars in the overview, at most. With more versions, several share one.
const BARS: usize = 240;
/// Most stays listed for one node.
const MAX_STAYS: usize = 4;

/// A network's versions.
pub struct Versions {
    /// All of them. Shared, to save it in the background.
    pub history: Arc<History>,
    /// Everything there ever was, at once. Nodes get their places by this, so they
    /// stay put from version to version.
    pub whole: Arc<Network>,
    /// The one being looked at.
    pub now: usize,
    /// How much each changed.
    changes: Vec<Change>,
    /// Whether they're going by themselves.
    pub playing: bool,
    /// How long playing all of them takes, in seconds.
    pub duration: f32,
    /// How far playing is on the way to the next one, from 0 to 1.
    progress: f32,
    /// How much changed over time, from 0 to 1.
    pub bars: Vec<f32>,
    /// How it differs from another one, while comparing.
    pub compared: Option<Compared>,
}

impl Versions {
    /// Start at the latest.
    pub fn new(history: History) -> Self {
        let changes = history.changes();
        let count = changes.len();
        let mut totals = vec![0u32; count.min(BARS)];
        for (i, change) in changes.iter().enumerate() {
            let bar = &mut totals[i * count.min(BARS) / count];
            // The largest rather than the sum, so a busy one stands out.
            *bar = change.total().max(*bar);
        }
        let most = totals.iter().copied().max().unwrap_or(1).max(1) as f32;
        // Square roots keep small changes visible beside large ones.
        let bars = totals.iter().map(|&c| (c as f32 / most).sqrt()).collect();
        Self {
            whole: Arc::new(history.whole()),
            now: count - 1,
            changes,
            playing: false,
            duration: (count as f32 / 8.0).clamp(5.0, 60.0),
            progress: 0.0,
            bars,
            compared: None,
            history: Arc::new(history),
        }
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.history.versions.len()
    }

    /// The one being looked at.
    pub fn version(&self) -> &Version {
        &self.history.versions[self.now]
    }

    /// Start or pause. At the end, `true` says to start over from the first.
    pub fn toggle(&mut self) -> bool {
        self.playing = !self.playing;
        self.progress = 0.0;
        self.playing && self.now + 1 == self.count()
    }

    /// Play on for `dt` seconds. Returns the version to go to, if it's another.
    pub fn step(&mut self, dt: f32) -> Option<usize> {
        if !self.playing {
            return None;
        }
        self.progress += dt * self.count() as f32 / self.duration.max(0.1);
        let steps = self.progress.floor();
        self.progress -= steps;
        let to = (self.now + steps as usize).min(self.count() - 1);
        self.playing = to + 1 < self.count();
        (to != self.now).then_some(to)
    }

    /// The version at a share of the way through, from 0 to 1.
    pub fn at_share(&self, share: f32) -> usize {
        let at = share.clamp(0.0, 1.0) * self.count() as f32;
        (at as usize).min(self.count() - 1)
    }

    /// The bar a version is in.
    pub fn bar_of(&self, version: usize) -> usize {
        version * self.bars.len() / self.count()
    }

    /// Which one this is, in words.
    pub fn describe(&self) -> String {
        let place = format!("{} of {}", self.now + 1, self.count());
        match self.version().time {
            Some(t) => format!("{place}, {}", day(t)),
            None => place,
        }
    }

    /// A version's number, date and name.
    pub fn name_of(&self, version: usize) -> String {
        let v = &self.history.versions[version];
        let date = v.time.map_or(String::new(), |t| format!(" ({})", day(t)));
        format!("{}{date}: {}", version + 1, v.name)
    }

    /// What's different from the version before, in words.
    pub fn describe_change(&self) -> String {
        if self.now == 0 {
            return "the first version".into();
        }
        let c = self.changes[self.now];
        let mut parts = Vec::new();
        for (added, removed, what) in [
            (c.nodes_added, c.nodes_removed, "nodes"),
            (c.links_added, c.links_removed, "links"),
        ] {
            match (added, removed) {
                (0, 0) => {}
                (a, 0) => parts.push(format!("+{a} {what}")),
                (0, r) => parts.push(format!("-{r} {what}")),
                (a, r) => parts.push(format!("+{a} -{r} {what}")),
            }
        }
        if c.nodes_changed > 0 {
            parts.push(format!("{} changed", c.nodes_changed));
        }
        match parts.is_empty() {
            true => "nothing changed".into(),
            false => parts.join(", "),
        }
    }

    /// When a node was there, in words.
    pub fn describe_stays(&self, node: u32) -> String {
        let stays = self.history.stays(node);
        let last = self.count() as u32 - 1;
        if stays[..] == [Span { first: 0, last }] {
            return "In every version.".into();
        }
        let name = |i: u32| match self.history.versions[i as usize].time {
            Some(t) => format!("{} ({})", i + 1, day(t)),
            None => format!("{}", i + 1),
        };
        let stay = |s: &Span| match (s.first == s.last, s.last == last) {
            (true, _) => format!("only {}", name(s.first)),
            (_, true) => format!("since {}", name(s.first)),
            _ => format!("{} to {}", name(s.first), name(s.last)),
        };
        let mut parts: Vec<String> = stays.iter().take(MAX_STAYS).map(stay).collect();
        if stays.len() > MAX_STAYS {
            parts.push(format!("{} more times", stays.len() - MAX_STAYS));
        }
        format!("In versions: {}.", parts.join("; "))
    }
}

/// The date of a moment, without the time of day.
fn day(seconds: i64) -> String {
    let text = time::format(seconds);
    text.split(' ').next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use da_core::Graph;
    use da_core::history::Recorder;

    use super::*;

    /// Five versions. `a` is always there, `b` in versions 2, 3 and 5.
    fn example() -> Versions {
        let mut recorder = Recorder::default();
        for (i, names) in [&["a"][..], &["a", "b"], &["a", "b"], &["a"], &["a", "b"]]
            .into_iter()
            .enumerate()
        {
            let links: Vec<[u32; 2]> = (1..names.len() as u32).map(|n| [0, n]).collect();
            let network = Network::new(
                Graph::new(names.len() as u32, links.clone()).unwrap(),
                names.iter().map(|n| n.to_string()).collect(),
                vec![1.0; links.len()],
                vec![],
            );
            let version = Version {
                name: format!("v{i}"),
                time: Some(i as i64 * 86_400),
            };
            recorder.add(version, &network.unwrap());
        }
        Versions::new(recorder.finish())
    }

    #[test]
    fn says_what_changed_and_when() {
        let mut v = example();
        assert_eq!(v.describe(), "5 of 5, 1970-01-05");
        assert_eq!(v.describe_change(), "+1 nodes, +1 links");
        v.now = 3;
        assert_eq!(v.describe_change(), "-1 nodes, -1 links");
        v.now = 2;
        assert_eq!(v.describe_change(), "nothing changed");
        v.now = 0;
        assert_eq!(v.describe_change(), "the first version");
        assert_eq!(v.describe_stays(0), "In every version.");
        assert_eq!(
            v.describe_stays(1),
            "In versions: 2 (1970-01-02) to 3 (1970-01-03); only 5 (1970-01-05)."
        );
        assert_eq!(v.bars, [0.0, 1.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn plays_to_the_end_and_stops() {
        let mut v = example();
        assert_eq!(v.step(1.0), None, "not playing");
        assert!(v.toggle(), "starts over from the end");
        (v.now, v.duration) = (0, 5.0);
        assert_eq!(v.step(0.5), None);
        assert_eq!(v.step(0.6), Some(1));
        v.now = 1;
        assert_eq!(v.step(100.0), Some(4));
        assert!(!v.playing);
        assert_eq!([0.0, 0.19, 0.5, 1.0].map(|s| v.at_share(s)), [0, 0, 2, 4]);
    }
}
