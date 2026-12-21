mod common;
use common::*;
use zonesnap::model::layout::builtin_layouts;
use zonesnap::model::{PixelRect, RectD};

#[test]
fn all_layouts_tile_unit_square() {
    for l in builtin_layouts() {
        let sum: f64 = l.zones.iter().map(|z| z.w * z.h).sum();
        assert_close(1.0, sum, 1e-9);
        for z in &l.zones {
            assert!(z.x >= 0.0 && z.y >= 0.0 && z.right() <= 1.0 + 1e-9 && z.bottom() <= 1.0 + 1e-9, "{z:?}");
        }
    }
}

#[test]
fn has_four_builtins_with_expected_zone_counts() {
    let counts: Vec<usize> = builtin_layouts().iter().map(|l| l.zones.len()).collect();
    assert_eq!(vec![2, 3, 3, 4], counts);
}

#[test]
fn builtin_ids_are_stable() {
    let ids: Vec<String> = builtin_layouts().into_iter().map(|l| l.id).collect();
    assert_eq!(vec!["builtin-2col", "builtin-3col", "builtin-wide-left", "builtin-2x2"], ids);
}

#[test]
fn to_pixels_adjacent_zones_share_edge_on_odd_width() {
    let area = PixelRect::new(-1921, 0, 1921, 1040);
    let a = RectD::new(0.0, 0.0, 0.5, 1.0).to_pixels(area);
    let b = RectD::new(0.5, 0.0, 0.5, 1.0).to_pixels(area);
    assert_eq!(a.right(), b.x);
    assert_eq!(area.x, a.x);
    assert_eq!(area.right(), b.right());
    assert_eq!(1040, a.h);
}
