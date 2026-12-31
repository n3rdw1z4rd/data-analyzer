//! Colors for groups: random ones, but spread out so that similar ones rarely follow
//! each other.

use std::sync::LazyLock;

use da_core::Pcg32;

use crate::color::{COLORS, OTHER};

/// How many groups get a color each.
pub const MOST: usize = 1_000;
/// Random colors to choose each one from. More spread them more evenly.
const TRIES: usize = 24;
/// A color differs clearly from this many before it. Those groups are the ones listed near
/// it, and about as large.
const RECENT: usize = 24;
/// Darker colors would be lost on the background. 0 is black and 1 is white.
const DARKEST: f32 = 0.45;
/// Any number will do, as long as it stays: the same groups always get the same colors.
const SEED: u64 = 42;
/// Which random numbers these are.
const PALETTE: u64 = 0x9a1e;

// Rust: `LazyLock` works it out when it's first needed, and then keeps it.
static ALL: LazyLock<Vec<[u8; 3]>> = LazyLock::new(choose);

/// The color of a group, counting from 0. Gray after the last.
pub fn color(group: usize) -> [u8; 3] {
    ALL.get(group).copied().unwrap_or(OTHER)
}

/// Begin with the colors picked by hand. Then keep taking a few at random, and use the one
/// that's most unlike those there are.
fn choose() -> Vec<[u8; 3]> {
    let mut rng = Pcg32::keyed(SEED, PALETTE, &[]);
    let mut colors = COLORS.to_vec();
    let mut seen: Vec<[f32; 3]> = colors.iter().map(|c| as_seen(*c)).collect();
    // Gray and white mean something else.
    let taken = [OTHER, [255; 3]].map(as_seen);
    while colors.len() < MOST {
        let mut best = (0.0, None);
        for _ in 0..TRIES {
            let color = [(); 3].map(|()| rng.below(256) as u8);
            let new = as_seen(color);
            if new[0] < DARKEST {
                continue;
            }
            let closest = |others: &[[f32; 3]]| {
                let distances = others.iter().map(|o| distance(*o, new));
                distances.fold(f32::INFINITY, f32::min)
            };
            // With hundreds of colors some have to be alike, but not those next to
            // each other. So being close to a recent one counts for more.
            let recent = closest(&seen[seen.len() - RECENT..]);
            let unlike = closest(&seen).min(closest(&taken)).min(recent / 4.0);
            if unlike > best.0 {
                best = (unlike, Some((color, new)));
            }
        }
        if let (_, Some((color, new))) = best {
            colors.push(color);
            seen.push(new);
        }
    }
    colors
}

/// A color in the OKLab color space, where distances are about how different colors look.
/// The first number is how light it is.
fn as_seen(color: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = color.map(|c| {
        let c = f32::from(c) / 255.0;
        match c <= 0.04045 {
            true => c / 12.92,
            false => ((c + 0.055) / 1.055).powf(2.4),
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let parts = a.iter().zip(b).map(|(a, b)| (a - b).powi(2));
    parts.sum::<f32>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_its_own_color() {
        assert_eq!(ALL[..COLORS.len()], COLORS);
        assert_eq!(ALL.len(), MOST);
        let mut different = ALL.clone();
        different.sort_unstable();
        different.dedup();
        assert_eq!(different.len(), MOST);
        assert_eq!(color(MOST), OTHER);
        assert_eq!(choose(), *ALL, "always the same");
    }

    #[test]
    fn neighbors_look_different() {
        let seen: Vec<_> = ALL.iter().map(|c| as_seen(*c)).collect();
        let far = |a: usize, b: usize| distance(seen[a], seen[b]);
        assert!(seen[COLORS.len()..].iter().all(|c| c[0] >= DARKEST));
        // For comparison, the first two are 0.3 apart, and two shades that are just barely
        // different 0.02.
        for next in COLORS.len()..MOST {
            let least = (1..=8).map(|back| far(next, next - back));
            let least = least.fold(f32::INFINITY, f32::min);
            assert!(least > 0.06, "{next}: {least}");
        }
    }
}
