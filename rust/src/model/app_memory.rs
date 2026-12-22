//! Which zone each app was last snapped into.
use super::geometry::RectD;
use super::zone_query;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppPlacement {
    pub monitor: String,
    /// The zone, or the union of several, as fractions of the monitor's work area.
    pub zone: RectD,
    /// Outer size before the window was snapped, given back when it is dragged out.
    #[serde(default)]
    pub original_size: Option<(i32, i32)>,
}

/// Identifies an app by its program file. Many apps live in a folder named after their version
/// ("app-1.0.9001"), so dotted numbers are left out: an update must not make an app a stranger.
pub fn app_key(path: &str) -> String {
    let chars: Vec<char> = path.to_lowercase().chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let (start, mut dotted) = (i, false);
        while i < chars.len() {
            if chars[i].is_ascii_digit() {
                i += 1;
            } else if chars[i] == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                dotted = true;
                i += 1;
            } else {
                break;
            }
        }
        if dotted {
            out.push('#');
        } else {
            out.extend(&chars[start..i]);
        }
    }
    out
}

/// Where a remembered zone is in the layout as it is now: the same place if zones still make it up, else the nearest zone.
pub fn resolve(zones: &[RectD], remembered: RectD) -> Option<RectD> {
    const EPS: f64 = 1e-6;
    let inside: Vec<usize> = (0..zones.len())
        .filter(|&i| {
            let (x, y) = (zones[i].center_x(), zones[i].center_y());
            x > remembered.x && x < remembered.right() && y > remembered.y && y < remembered.bottom()
        })
        .collect();
    if !inside.is_empty() {
        let u = zone_query::union(zones, &inside);
        let same = [(u.x, remembered.x), (u.y, remembered.y), (u.right(), remembered.right()), (u.bottom(), remembered.bottom())];
        if same.iter().all(|(a, b)| (a - b).abs() < EPS) {
            return Some(u);
        }
    }
    zone_query::nearest(zones, remembered).map(|i| zones[i])
}
