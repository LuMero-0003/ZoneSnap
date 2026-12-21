use super::geometry::{Orientation, RectD};

/// An internal dividing line: at `pos` on its own axis, running from `start` to `end` on the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub orientation: Orientation,
    pub pos: f64,
    pub start: f64,
    pub end: f64,
}

pub const MIN_SIZE: f64 = 0.05;
const EPS: f64 = 1e-6;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS
}

/// Splits `zones[index]` at absolute coordinate `at`. Returns an unchanged copy when a piece would be smaller than MIN_SIZE.
pub fn split(zones: &[RectD], index: usize, o: Orientation, at: f64) -> Vec<RectD> {
    let mut result = zones.to_vec();
    let Some(&z) = zones.get(index) else { return result };
    if o == Orientation::Vertical {
        if at - z.x < MIN_SIZE - EPS || z.right() - at < MIN_SIZE - EPS {
            return result;
        }
        result[index] = RectD::new(z.x, z.y, at - z.x, z.h);
        result.insert(index + 1, RectD::new(at, z.y, z.right() - at, z.h));
    } else {
        if at - z.y < MIN_SIZE - EPS || z.bottom() - at < MIN_SIZE - EPS {
            return result;
        }
        result[index] = RectD::new(z.x, z.y, z.w, at - z.y);
        result.insert(index + 1, RectD::new(z.x, at, z.w, z.bottom() - at));
    }
    result
}

/// Internal dividing lines, with collinear touching pieces merged into maximal segments.
pub fn find_edges(zones: &[RectD]) -> Vec<Edge> {
    let mut edges = Vec::new();
    for o in [Orientation::Vertical, Orientation::Horizontal] {
        let v = o == Orientation::Vertical;
        let mut pieces: Vec<(f64, f64, f64)> = Vec::new(); // pos, start, end
        for z in zones {
            let (near_side, far_side) = if v { (z.x, z.right()) } else { (z.y, z.bottom()) };
            let (start, end) = if v { (z.y, z.bottom()) } else { (z.x, z.right()) };
            if near_side > EPS {
                pieces.push((near_side, start, end));
            }
            if far_side < 1.0 - EPS {
                pieces.push((far_side, start, end));
            }
        }
        pieces.sort_by(|a, b| if near(a.0, b.0) { a.1.total_cmp(&b.1) } else { a.0.total_cmp(&b.0) });
        let mut i = 0;
        while i < pieces.len() {
            let (pos, start, mut end) = pieces[i];
            let mut j = i + 1;
            while j < pieces.len() && near(pieces[j].0, pos) && pieces[j].1 <= end + EPS {
                end = end.max(pieces[j].2);
                j += 1;
            }
            edges.push(Edge { orientation: o, pos, start, end });
            i = j;
        }
    }
    edges
}

/// Moves an edge, resizing every zone that touches it. The position is clamped so no zone drops below MIN_SIZE.
pub fn move_edge(zones: &[RectD], e: Edge, new_pos: f64) -> Vec<RectD> {
    let v = e.orientation == Orientation::Vertical;
    let mut before = Vec::new(); // zones ending at the edge (left of / above it)
    let mut after = Vec::new(); // zones starting at the edge
    for (i, z) in zones.iter().enumerate() {
        let (start, end) = if v { (z.y, z.bottom()) } else { (z.x, z.right()) };
        if start < e.start - EPS || end > e.end + EPS {
            continue;
        }
        if near(if v { z.right() } else { z.bottom() }, e.pos) {
            before.push(i);
        } else if near(if v { z.x } else { z.y }, e.pos) {
            after.push(i);
        }
    }

    let (mut min, mut max) = (f64::MIN, f64::MAX);
    for &i in &before {
        min = min.max(if v { zones[i].x } else { zones[i].y } + MIN_SIZE);
    }
    for &i in &after {
        max = max.min(if v { zones[i].right() } else { zones[i].bottom() } - MIN_SIZE);
    }
    let mut result = zones.to_vec();
    if min > max {
        return result;
    }
    let new_pos = new_pos.clamp(min, max);

    for &i in &before {
        let z = zones[i];
        result[i] = if v { RectD::new(z.x, z.y, new_pos - z.x, z.h) } else { RectD::new(z.x, z.y, z.w, new_pos - z.y) };
    }
    for &i in &after {
        let z = zones[i];
        result[i] = if v {
            RectD::new(new_pos, z.y, z.right() - new_pos, z.h)
        } else {
            RectD::new(z.x, new_pos, z.w, z.bottom() - new_pos)
        };
    }
    result
}

/// Merges the two zones meeting at the given point of a dividing line, if together they form a rectangle.
pub fn merge_at(zones: &[RectD], o: Orientation, pos: f64, along: f64) -> Option<Vec<RectD>> {
    let v = o == Orientation::Vertical;
    let (mut a, mut b) = (None, None);
    for (i, z) in zones.iter().enumerate() {
        let (start, end) = if v { (z.y, z.bottom()) } else { (z.x, z.right()) };
        if along < start - EPS || along > end + EPS {
            continue;
        }
        if a.is_none() && near(if v { z.right() } else { z.bottom() }, pos) {
            a = Some(i);
        } else if b.is_none() && near(if v { z.x } else { z.y }, pos) {
            b = Some(i);
        }
    }
    let (a, b) = (a?, b?);
    let (za, zb) = (zones[a], zones[b]);
    let same_span = if v { near(za.y, zb.y) && near(za.h, zb.h) } else { near(za.x, zb.x) && near(za.w, zb.w) };
    if !same_span {
        return None;
    }

    let mut result = zones.to_vec();
    result[a] = if v {
        RectD::new(za.x, za.y, zb.right() - za.x, za.h)
    } else {
        RectD::new(za.x, za.y, za.w, zb.bottom() - za.y)
    };
    result.remove(b);
    Some(result)
}

/// The candidate closest to `v` within `tol`, or `v` itself.
pub fn snap_value(v: f64, candidates: impl IntoIterator<Item = f64>, tol: f64) -> f64 {
    let (mut best, mut best_dist) = (v, tol);
    for c in candidates {
        let d = (c - v).abs();
        if d <= best_dist {
            best = c;
            best_dist = d;
        }
    }
    best
}
