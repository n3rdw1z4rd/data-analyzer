//! Puts the tools of the node graph in order: in rows along the wires, like lines of
//! text, however wide or tall the room for them is.

use eframe::egui::{Pos2, Vec2, pos2, vec2};

/// Tools snap to multiples of this.
pub(super) const GRID: f32 = 20.0;
/// Room between tools: sideways for the wires, and up and down.
const GAPS: Vec2 = vec2(50.0, 40.0);
/// Another way to break rows has to make tools this much larger to be worth it.
const WORTH_IT: f32 = 1.1;

/// The nearest place on the grid.
pub(super) fn snap(at: Pos2) -> Pos2 {
    pos2((at.x / GRID).round() * GRID, (at.y / GRID).round() * GRID)
}

/// Up to the next line of the grid.
fn up(length: f32) -> f32 {
    (length / GRID).ceil() * GRID
}

/// Where tools go. `sizes` has how large each is, `depths` how many tools come before
/// it, and `room` is what they should fill as well as they can.
pub(super) fn tidy(sizes: &[Vec2], depths: &[usize], room: Vec2) -> Vec<Pos2> {
    // Tools as deep as each other are above each other.
    let mut columns: Vec<Vec<usize>> = Vec::new();
    for (i, &depth) in depths.iter().enumerate() {
        if columns.len() <= depth {
            columns.resize(depth + 1, Vec::new());
        }
        columns[depth].push(i);
    }
    let size_of = |column: &Vec<usize>| {
        let sizes = column.iter().map(|&i| sizes[i]);
        sizes.fold(Vec2::ZERO, |all, size| {
            vec2(all.x.max(up(size.x + GAPS.x)), all.y + up(size.y + GAPS.y))
        })
    };
    let column_sizes: Vec<Vec2> = columns.iter().map(size_of).collect();
    let row_size = |row: &[Vec2]| {
        let all = row.iter();
        all.fold(Vec2::ZERO, |all, size| {
            vec2(all.x + size.x, all.y.max(size.y))
        })
    };
    // How large tools can be drawn with this many columns in each row.
    let scale = |per_row: usize| {
        let rows = column_sizes.chunks(per_row).map(row_size);
        let all = rows.fold(Vec2::ZERO, |all, row| vec2(all.x.max(row.x), all.y + row.y));
        (room / all.max(vec2(1.0, 1.0))).min_elem().min(1.0)
    };
    let mut best = columns.len().max(1);
    // Few rows first, as they're easier to follow.
    for per_row in (1..best).rev() {
        if scale(per_row) > scale(best) * WORTH_IT {
            best = per_row;
        }
    }

    let mut places = vec![Pos2::ZERO; sizes.len()];
    let mut top = 0.0;
    for (row, sizes_in_row) in columns.chunks(best).zip(column_sizes.chunks(best)) {
        let mut left = 0.0;
        for (column, size) in row.iter().zip(sizes_in_row) {
            let mut y = top;
            for &i in column {
                places[i] = pos2(left, y);
                y += up(sizes[i].y + GAPS.y);
            }
            left += size.x;
        }
        top += row_size(sizes_in_row).y;
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Rect;

    const TOOL: Vec2 = vec2(230.0, 90.0);

    #[test]
    fn a_wide_room_gets_one_row_and_a_tall_one_several() {
        let depths: Vec<usize> = (0..6).collect();
        let rows = |room| {
            let places = tidy(&[TOOL; 6], &depths, room);
            let mut tops: Vec<f32> = places.iter().map(|p| p.y).collect();
            tops.dedup();
            tops.len()
        };
        assert_eq!(rows(vec2(1800.0, 200.0)), 1);
        assert_eq!(rows(vec2(620.0, 800.0)), 3);
        assert_eq!(rows(vec2(300.0, 2000.0)), 6);
    }

    #[test]
    fn tools_never_overlap_and_are_on_the_grid() {
        let sizes: Vec<Vec2> = (0..12)
            .map(|i| vec2(150.0 + 37.0 * i as f32, 60.0 + 23.0 * (i % 5) as f32))
            .collect();
        let depths = [0, 0, 0, 1, 1, 2, 3, 3, 3, 4, 5, 6];
        for room in [vec2(1400.0, 250.0), vec2(600.0, 900.0), vec2(1.0, 1.0)] {
            let places = tidy(&sizes, &depths, room);
            let rects = places.iter().zip(&sizes);
            let rects: Vec<Rect> = rects.map(|(p, s)| Rect::from_min_size(*p, *s)).collect();
            for (i, a) in rects.iter().enumerate() {
                assert_eq!(snap(a.min), a.min);
                assert!(rects[..i].iter().all(|b| !a.intersects(*b)), "{room} {i}");
            }
        }
        assert!(tidy(&[], &[], vec2(100.0, 100.0)).is_empty());
    }
}
