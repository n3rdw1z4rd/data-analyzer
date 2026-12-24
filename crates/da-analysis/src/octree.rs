//! A tree of nested cubes for adding up the push of many points at once. A far
//! group of points acts almost like one heavy point at its centre (Barnes and
//! Hut's method), so n points need about n·log n steps instead of n².

/// Cubes with this many points or fewer aren't split.
const LEAF: usize = 8;
/// Points in the same place can't be separated, so stop splitting here.
const MAX_DEPTH: u32 = 32;

pub type Point = [f32; 3];

struct Cube {
    /// Centre of mass.
    centre: Point,
    mass: f32,
    /// Side length, squared.
    size2: f32,
    /// Where to go on when this cube is treated as one point: the next cube
    /// that isn't inside it.
    skip: u32,
    /// The points inside, if the cube isn't split. Otherwise empty.
    points: std::ops::Range<u32>,
}

/// The tree. Cubes are stored so that a cube's insides directly follow it, which
/// lets a walk go straight through the list without a stack.
#[derive(Default)]
pub struct Octree {
    cubes: Vec<Cube>,
    /// Points and masses, grouped by cube.
    bodies: Vec<(Point, f32)>,
    /// Space for sorting, kept between builds.
    scratch: Vec<(Point, f32)>,
}

impl Octree {
    /// Rebuild for these points, reusing the memory.
    pub fn build(&mut self, points: &[Point], masses: &[f32]) {
        self.cubes.clear();
        self.bodies.clear();
        self.bodies
            .extend(points.iter().copied().zip(masses.iter().copied()));
        self.scratch.clone_from(&self.bodies);
        if points.is_empty() {
            return;
        }
        let (mut low, mut high) = (points[0], points[0]);
        for p in points {
            for i in 0..3 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        let size = (0..3).fold(0.0f32, |s, i| s.max(high[i] - low[i]));
        let middle = std::array::from_fn(|i| (low[i] + high[i]) * 0.5);
        self.add(0..points.len(), middle, size, 0);
    }

    /// Add the cube holding `range`, and everything inside it.
    fn add(&mut self, range: std::ops::Range<usize>, middle: Point, size: f32, depth: u32) {
        let mut mass = 0.0;
        let mut centre = [0.0; 3];
        for (p, m) in &self.bodies[range.clone()] {
            mass += m;
            for i in 0..3 {
                centre[i] += p[i] * m;
            }
        }
        let leaf = range.len() <= LEAF || depth == MAX_DEPTH;
        let index = self.cubes.len();
        self.cubes.push(Cube {
            centre: centre.map(|v| v / mass),
            mass,
            size2: size * size,
            skip: 0,
            points: if leaf {
                range.start as u32..range.end as u32
            } else {
                0..0
            },
        });
        if !leaf {
            let starts = self.sort_by_octant(range, middle);
            for octant in 0..8 {
                let inside = starts[octant]..starts[octant + 1];
                if inside.is_empty() {
                    continue;
                }
                let quarter = size * 0.25;
                let side = |i: usize| {
                    if octant >> i & 1 == 1 {
                        quarter
                    } else {
                        -quarter
                    }
                };
                let middle = std::array::from_fn(|i| middle[i] + side(i));
                self.add(inside, middle, size * 0.5, depth + 1);
            }
        }
        self.cubes[index].skip = self.cubes.len() as u32;
    }

    /// Group `range` by which eighth of the cube each point is in. Returns where
    /// each group starts, and where the last ends.
    fn sort_by_octant(&mut self, range: std::ops::Range<usize>, middle: Point) -> [usize; 9] {
        let octant = |p: &Point| (0..3).fold(0, |o, i| o | usize::from(p[i] >= middle[i]) << i);
        let mut starts = [0usize; 9];
        for (p, _) in &self.bodies[range.clone()] {
            starts[octant(p) + 1] += 1;
        }
        starts[0] = range.start;
        for i in 1..9 {
            starts[i] += starts[i - 1];
        }
        let mut next = starts;
        self.scratch[range.clone()].copy_from_slice(&self.bodies[range.clone()]);
        for body in &self.scratch[range] {
            let slot = &mut next[octant(&body.0)];
            self.bodies[*slot] = *body;
            *slot += 1;
        }
        starts
    }

    /// The push on something at `at`: from every point, mass / distance, away
    /// from it. A cube counts as one point if it looks smaller than `accuracy`
    /// (its size over its distance).
    pub fn push(&self, at: Point, accuracy: f32) -> Point {
        let limit = accuracy * accuracy;
        let mut push = [0.0; 3];
        let mut add = |from: &Point, mass: f32| {
            let d: Point = std::array::from_fn(|i| at[i] - from[i]);
            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            // Skips the point itself. The small extra keeps near misses finite.
            if d2 > 0.0 {
                let f = mass / (d2 + 1e-6);
                for i in 0..3 {
                    push[i] += d[i] * f;
                }
            }
        };
        let mut i = 0;
        while let Some(cube) = self.cubes.get(i) {
            if !cube.points.is_empty() {
                let points = cube.points.start as usize..cube.points.end as usize;
                for (p, m) in &self.bodies[points] {
                    add(p, *m);
                }
                i = cube.skip as usize;
                continue;
            }
            let c = &cube.centre;
            let d2 = (0..3).fold(0.0, |s, i| s + (at[i] - c[i]) * (at[i] - c[i]));
            if cube.size2 < limit * d2 {
                add(c, cube.mass);
                i = cube.skip as usize;
            } else {
                i += 1;
            }
        }
        push
    }
}

#[cfg(test)]
mod tests {
    use da_core::Pcg32;

    use super::*;

    fn cloud(n: usize) -> (Vec<Point>, Vec<f32>) {
        let mut rng = Pcg32::new(1, 1);
        let points = (0..n)
            .map(|_| std::array::from_fn(|_| rng.bell() * 100.0))
            .collect();
        (points, (0..n).map(|_| 1.0 + rng.next_f32()).collect())
    }

    #[test]
    fn zero_accuracy_adds_up_every_point() {
        let (points, masses) = cloud(500);
        let mut tree = Octree::default();
        tree.build(&points, &masses);
        for at in &points[..20] {
            let mut exact = [0.0f64; 3];
            for (p, m) in points.iter().zip(&masses) {
                let d: [f64; 3] = std::array::from_fn(|i| (at[i] - p[i]) as f64);
                let d2 = d.iter().map(|v| v * v).sum::<f64>();
                if d2 > 0.0 {
                    (0..3).for_each(|i| exact[i] += d[i] * *m as f64 / (d2 + 1e-6));
                }
            }
            let push = tree.push(*at, 0.0);
            for i in 0..3 {
                assert!(
                    (push[i] as f64 - exact[i]).abs() < 1e-2,
                    "{push:?} {exact:?}"
                );
            }
        }
    }

    #[test]
    fn grouping_changes_little() {
        let (points, masses) = cloud(5_000);
        let mut tree = Octree::default();
        tree.build(&points, &masses);
        let length = |v: Point| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let (mut error, mut total) = (0.0, 0.0);
        for &at in points.iter().step_by(50) {
            let (exact, fast) = (tree.push(at, 0.0), tree.push(at, 1.0));
            error += length(std::array::from_fn(|i| exact[i] - fast[i]));
            total += length(exact);
        }
        assert!(error / total < 0.05, "{}", error / total);
    }

    #[test]
    fn odd_points_work() {
        let mut tree = Octree::default();
        tree.build(&[], &[]);
        assert_eq!(tree.push([1.0; 3], 1.0), [0.0; 3]);
        // More than fit in one cube, all in the same place.
        tree.build(&[[2.0; 3]; 50], &[1.0; 50]);
        assert_eq!(tree.push([2.0; 3], 1.0), [0.0; 3]);
        let push = tree.push([3.0, 2.0, 2.0], 0.5);
        assert!((push[0] - 50.0).abs() < 0.1 && push[1] == 0.0, "{push:?}");
    }
}
