//! Places files by the folders they're in: every folder is a ball, with the balls
//! of its own folders inside.

use std::collections::BTreeMap;

use crate::place::{GOLDEN_ANGLE, in_crowd};

/// Distance between files in one folder.
const SPACING: f32 = 0.62;
/// Room between neighbouring folders, as a share of the smaller one's radius.
const GAP: f32 = 0.12;

/// A folder, as a ball.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    /// Its path, without a slash at the end. Empty for the top.
    pub path: String,
    /// The folder it's in. `None` for the top.
    pub parent: Option<usize>,
    /// The folders in it, by name.
    pub folders: Vec<usize>,
    /// The files right in it.
    pub files: Vec<u32>,
    /// The middle of its ball.
    pub centre: [f32; 3],
    /// How large its ball is.
    pub radius: f32,
}

impl Folder {
    /// The last part of its path.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Sort files into folders and find places for both. The first folder is the top,
/// and every folder comes after the one it's in.
pub fn arrange(paths: &[String]) -> (Vec<Folder>, Vec<[f32; 4]>) {
    let mut folders = sort(paths);
    // Where each folder is within the one it's in. Those farthest down come last,
    // so going backwards, what's in a folder is always known.
    let mut within = vec![[0.0f32; 3]; folders.len()];
    let mut loose = vec![[0.0f32; 3]; folders.len()];
    for i in (0..folders.len()).rev() {
        let inside = folders[i].folders.clone();
        let mut radii: Vec<f32> = inside.iter().map(|&f| folders[f].radius).collect();
        let files = folders[i].files.len();
        if files > 0 {
            radii.push(SPACING * (files as f32).cbrt() + 0.4);
        }
        let (places, radius) = pack(&radii);
        for (&f, place) in inside.iter().zip(&places) {
            within[f] = *place;
        }
        if files > 0 {
            loose[i] = places[places.len() - 1];
        }
        folders[i].radius = radius;
    }
    let mut at = vec![[0.0; 4]; paths.len()];
    for i in 0..folders.len() {
        let above = folders[i].parent.map_or([0.0; 3], |p| folders[p].centre);
        let centre = std::array::from_fn(|k| above[k] + within[i][k]);
        folders[i].centre = centre;
        for (n, &file) in (0u32..).zip(&folders[i].files) {
            let offset = in_crowd(n);
            let place = |k: usize| centre[k] + loose[i][k] + offset[k] * (SPACING / 0.2);
            at[file as usize] = [place(0), place(1), place(2), 0.0];
        }
    }
    (folders, at)
}

/// Sort files into folders, without places yet.
fn sort(paths: &[String]) -> Vec<Folder> {
    // Every folder and those it's in. Sorted, so each comes after its parent.
    let mut known: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    known.insert("", Vec::new());
    for (file, path) in (0u32..).zip(paths) {
        let mut folder = path.rsplit_once('/').map_or("", |(f, _)| f);
        known.entry(folder).or_default().push(file);
        while let Some((above, _)) = folder.rsplit_once('/') {
            folder = above;
            if known.contains_key(folder) {
                break;
            }
            known.insert(folder, Vec::new());
        }
    }
    let index: BTreeMap<&str, usize> = known.keys().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut folders: Vec<Folder> = Vec::with_capacity(known.len());
    for (i, (path, files)) in known.into_iter().enumerate() {
        let above = path.rsplit_once('/').map_or("", |(above, _)| above);
        let parent = (i > 0).then(|| index[above]);
        if let Some(parent) = parent {
            folders[parent].folders.push(i);
        }
        folders.push(Folder {
            path: path.into(),
            parent,
            folders: Vec::new(),
            files,
            centre: [0.0; 3],
            radius: 0.0,
        });
    }
    folders
}

/// Pack balls closely around a middle, largest first. Gives their places, and the
/// radius of a ball around all of them.
fn pack(radii: &[f32]) -> (Vec<[f32; 3]>, f32) {
    let mut places = vec![[0.0f32; 3]; radii.len()];
    // Something within something needs no more room.
    if radii.len() < 2 {
        return (places, radii.first().copied().unwrap_or(0.0));
    }
    let mut order: Vec<usize> = (0..radii.len()).collect();
    order.sort_by(|&a, &b| radii[b].total_cmp(&radii[a]).then(a.cmp(&b)));
    // Fewer directions to try with many balls, or it would take long.
    let tries = (40_000 / radii.len()).clamp(6, 96);
    let mut placed: Vec<([f32; 3], f32)> = Vec::new();
    let mut turn = 0;
    for i in order {
        let radius = radii[i] * (1.0 + GAP);
        let mut best = ([0.0; 3], f32::INFINITY);
        for n in 0..tries {
            turn += 1;
            let direction = direction(n, tries, turn as f32);
            let distance = first_gap(&placed, direction, radius);
            if distance < best.1 {
                best = (direction.map(|v| v * distance), distance);
            }
        }
        places[i] = best.0;
        placed.push((best.0, radius));
    }
    // Move the middle of it all to the centre.
    let volume: f32 = radii.iter().map(|r| r.powi(3)).sum();
    let middle: [f32; 3] = std::array::from_fn(|k| {
        let weighed = places.iter().zip(radii).map(|(p, r)| p[k] * r.powi(3));
        weighed.sum::<f32>() / volume
    });
    let mut most = 0.0f32;
    for (place, radius) in places.iter_mut().zip(radii) {
        (0..3).for_each(|k| place[k] -= middle[k]);
        most = most.max(length(*place) + radius);
    }
    (places, most * 1.04)
}

/// One of several directions spread evenly, turned a bit each time.
fn direction(n: usize, of: usize, turn: f32) -> [f32; 3] {
    let height = 1.0 - (2.0 * n as f32 + 1.0) / of as f32;
    let side = (1.0 - height * height).max(0.0).sqrt();
    let angle = (n as f32 + turn * 0.37) * GOLDEN_ANGLE;
    [side * angle.cos(), height, side * angle.sin()]
}

/// How far to go in a direction until a ball fits beside those that are there.
fn first_gap(placed: &[([f32; 3], f32)], direction: [f32; 3], radius: f32) -> f32 {
    // The stretches along the way in which it would touch each of them.
    let blocked = placed.iter().filter_map(|(at, other)| {
        let along: f32 = (0..3).map(|k| at[k] * direction[k]).sum();
        let aside = length(*at).powi(2) - along * along;
        let reach = (radius + other).powi(2) - aside;
        (reach > 0.0).then(|| (along - reach.sqrt(), along + reach.sqrt()))
    });
    let mut blocked: Vec<(f32, f32)> = blocked.collect();
    blocked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut distance = 0.0f32;
    for (from, to) in blocked {
        if from > distance {
            break;
        }
        distance = distance.max(to);
    }
    distance
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn between(a: [f32; 3], b: [f32; 3]) -> f32 {
        length(std::array::from_fn(|k| a[k] - b[k]))
    }

    /// A made-up tree with folders of all sizes.
    fn tree() -> Vec<String> {
        let mut paths = vec!["README".to_string(), "a/b/c/deep.rs".into()];
        for f in 0..40 {
            for n in 0..f * f / 8 + 1 {
                paths.push(format!("src/part{}/f{f}/{n}.rs", f % 5));
            }
        }
        paths
    }

    #[test]
    fn everything_is_inside_its_folder_and_apart_from_others() {
        let paths = tree();
        let (folders, at) = arrange(&paths);
        assert_eq!(folders[0].path, "");
        let mut seen = 0;
        for (i, folder) in folders.iter().enumerate() {
            for &file in &folder.files {
                let [x, y, z, _] = at[file as usize];
                assert!(
                    between([x, y, z], folder.centre) <= folder.radius,
                    "{}",
                    folder.path
                );
                assert_eq!(
                    paths[file as usize].rsplit_once('/').map_or("", |p| p.0),
                    folder.path
                );
                seen += 1;
            }
            if let Some(parent) = folder.parent {
                assert!(parent < i);
                let above = &folders[parent];
                let farthest = between(folder.centre, above.centre) + folder.radius;
                assert!(farthest <= above.radius * 1.001, "{}", folder.path);
            }
            for (n, &a) in folder.folders.iter().enumerate() {
                for &b in &folder.folders[..n] {
                    let (a, b) = (&folders[a], &folders[b]);
                    assert!(between(a.centre, b.centre) > a.radius + b.radius);
                }
            }
        }
        assert_eq!(seen, paths.len());
        // The same every time.
        assert!(arrange(&paths) == (folders, at));
    }

    #[test]
    fn files_keep_apart() {
        let paths: Vec<String> = (0..500).map(|n| format!("x/{n}")).collect();
        let (_, at) = arrange(&paths);
        for (i, a) in at.iter().enumerate() {
            for b in &at[..i] {
                let [x, y, z, _] = *a;
                let [u, v, w, _] = *b;
                assert!(between([x, y, z], [u, v, w]) > 0.1);
            }
        }
    }

    #[test]
    fn nothing_and_strange_paths_are_fine() {
        assert_eq!(arrange(&[]).0.len(), 1);
        let paths = ["", "/", "//a", "b//c"].map(String::from);
        let (folders, at) = arrange(&paths);
        assert_eq!(folders.iter().map(|f| f.files.len()).sum::<usize>(), 4);
        assert!(at.iter().flatten().all(|v| v.is_finite()));
    }
}
