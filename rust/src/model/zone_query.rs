use super::geometry::{Direction, RectD};

const EPS: f64 = 1e-6;

/// Indices (ascending) of every zone that contains (x,y) once inflated by the tolerance.
pub fn hit_test(zones: &[RectD], x: f64, y: f64, tol_x: f64, tol_y: f64) -> Vec<usize> {
    zones
        .iter()
        .enumerate()
        .filter(|(_, z)| x >= z.x - tol_x && x <= z.right() + tol_x && y >= z.y - tol_y && y <= z.bottom() + tol_y)
        .map(|(i, _)| i)
        .collect()
}

/// The rectangle enclosing the given zones. `indices` must not be empty and must be in range.
pub fn union(zones: &[RectD], indices: &[usize]) -> RectD {
    let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &i in indices {
        let z = zones[i];
        left = left.min(z.x);
        top = top.min(z.y);
        right = right.max(z.right());
        bottom = bottom.max(z.bottom());
    }
    RectD::new(left, top, right - left, bottom - top)
}

/// Closest zone lying in `dir` that overlaps on the perpendicular axis; ties go to the larger overlap, then the lower index.
pub fn neighbor(zones: &[RectD], current: usize, dir: Direction) -> Option<usize> {
    let c = *zones.get(current)?;
    let mut best = None;
    let (mut best_dist, mut best_overlap) = (f64::MAX, 0.0);
    for (i, z) in zones.iter().enumerate() {
        if i == current {
            continue;
        }
        let dist = match dir {
            Direction::Right => z.x - c.right(),
            Direction::Left => c.x - z.right(),
            Direction::Down => z.y - c.bottom(),
            Direction::Up => c.y - z.bottom(),
        };
        if dist < -EPS {
            continue;
        }
        let overlap = match dir {
            Direction::Left | Direction::Right => c.bottom().min(z.bottom()) - c.y.max(z.y),
            _ => c.right().min(z.right()) - c.x.max(z.x),
        };
        if overlap <= EPS {
            continue;
        }
        if dist < best_dist - EPS || ((dist - best_dist).abs() <= EPS && overlap > best_overlap + EPS) {
            best = Some(i);
            best_dist = dist;
            best_overlap = overlap;
        }
    }
    best
}

/// Zone with the largest overlap with `window`; without overlap, the closest centre. None when there are no zones.
pub fn nearest(zones: &[RectD], window: RectD) -> Option<usize> {
    let mut best = None;
    let mut best_area = 0.0;
    for (i, z) in zones.iter().enumerate() {
        let w = z.right().min(window.right()) - z.x.max(window.x);
        let h = z.bottom().min(window.bottom()) - z.y.max(window.y);
        if w > 0.0 && h > 0.0 && w * h > best_area + EPS {
            best = Some(i);
            best_area = w * h;
        }
    }
    if best.is_some() {
        return best;
    }

    let mut best_dist = f64::MAX;
    for (i, z) in zones.iter().enumerate() {
        let (dx, dy) = (z.center_x() - window.center_x(), z.center_y() - window.center_y());
        let d = dx * dx + dy * dy;
        if d < best_dist - EPS {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

/// Zone a window lands in when it enters this monitor travelling in `dir`: one touching the edge it comes
/// through, closest to `along` (0..1 on the perpendicular axis). None when there are no zones.
pub fn entry_zone(zones: &[RectD], dir: Direction, along: f64) -> Option<usize> {
    let mut best = None;
    let (mut best_edge, mut best_along) = (f64::MAX, f64::MAX);
    for (i, z) in zones.iter().enumerate() {
        let edge = match dir {
            Direction::Right => z.x,
            Direction::Left => 1.0 - z.right(),
            Direction::Down => z.y,
            Direction::Up => 1.0 - z.bottom(),
        };
        let horizontal = matches!(dir, Direction::Left | Direction::Right);
        let (lo, hi) = if horizontal { (z.y, z.bottom()) } else { (z.x, z.right()) };
        let off = if along < lo {
            lo - along
        } else if along > hi {
            along - hi
        } else {
            0.0
        };
        if edge < best_edge - EPS || ((edge - best_edge).abs() <= EPS && off < best_along - EPS) {
            best = Some(i);
            best_edge = edge;
            best_along = off;
        }
    }
    best
}
