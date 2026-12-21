mod common;
use common::*;
use zonesnap::model::layout_ops::*;
use zonesnap::model::{Orientation, RectD};

fn one() -> Vec<RectD> {
    vec![RectD::new(0.0, 0.0, 1.0, 1.0)]
}

fn sum_area(z: &[RectD]) -> f64 {
    z.iter().map(|z| z.w * z.h).sum()
}

#[test]
fn split_vertical() {
    assert_rects(&[RectD::new(0.0, 0.0, 0.3, 1.0), RectD::new(0.3, 0.0, 0.7, 1.0)], &split(&one(), 0, Orientation::Vertical, 0.3));
}
#[test]
fn split_horizontal() {
    assert_rects(&[RectD::new(0.0, 0.0, 1.0, 0.5), RectD::new(0.0, 0.5, 1.0, 0.5)], &split(&one(), 0, Orientation::Horizontal, 0.5));
}
#[test]
fn split_too_small_is_noop() {
    assert_rects(&one(), &split(&one(), 0, Orientation::Vertical, 0.02));
}
#[test]
fn split_keeps_other_zones_and_order() {
    let r = split(&wide_left(), 1, Orientation::Vertical, 0.8);
    assert_rects(
        &[RectD::new(0.0, 0.0, 0.6, 1.0), RectD::new(0.6, 0.0, 0.2, 0.5), RectD::new(0.8, 0.0, 0.2, 0.5), RectD::new(0.6, 0.5, 0.4, 0.5)],
        &r,
    );
}
#[test]
fn split_bad_index_is_noop() {
    assert_rects(&one(), &split(&one(), 5, Orientation::Vertical, 0.5));
}

#[test]
fn find_edges_2x2_has_two_full_length_edges() {
    let e = find_edges(&grid_2x2());
    assert_eq!(2, e.len());
    assert!(e.iter().any(|x| x.orientation == Orientation::Vertical && near(x.pos, 0.5) && near(x.start, 0.0) && near(x.end, 1.0)));
    assert!(e.iter().any(|x| x.orientation == Orientation::Horizontal && near(x.pos, 0.5) && near(x.start, 0.0) && near(x.end, 1.0)));
}

#[test]
fn find_edges_wide_left_has_partial_horizontal_edge() {
    let e = find_edges(&wide_left());
    assert_eq!(2, e.len());
    assert!(e.iter().any(|x| x.orientation == Orientation::Horizontal && near(x.pos, 0.5) && near(x.start, 0.6) && near(x.end, 1.0)));
}

#[test]
fn find_edges_single_zone_has_none() {
    assert!(find_edges(&one()).is_empty());
}

fn single_edge(zones: &[RectD], o: Orientation) -> Edge {
    let mut v: Vec<Edge> = find_edges(zones).into_iter().filter(|x| x.orientation == o).collect();
    assert_eq!(1, v.len());
    v.remove(0)
}

#[test]
fn move_edge_resizes_all_touching_zones() {
    let w = wide_left();
    let e = single_edge(&w, Orientation::Vertical);
    let r = move_edge(&w, e, 0.5);
    assert_rects(&[RectD::new(0.0, 0.0, 0.5, 1.0), RectD::new(0.5, 0.0, 0.5, 0.5), RectD::new(0.5, 0.5, 0.5, 0.5)], &r);
}

#[test]
fn move_edge_partial_edge_leaves_unrelated_zone() {
    let w = wide_left();
    let e = single_edge(&w, Orientation::Horizontal);
    let r = move_edge(&w, e, 0.3);
    assert_rects(&[RectD::new(0.0, 0.0, 0.6, 1.0), RectD::new(0.6, 0.0, 0.4, 0.3), RectD::new(0.6, 0.3, 0.4, 0.7)], &r);
}

#[test]
fn move_edge_clamps_to_min_size() {
    let w = wide_left();
    let e = single_edge(&w, Orientation::Vertical);
    assert_close(0.95, move_edge(&w, e, 0.999)[0].w, 1e-6);
    assert_close(0.05, move_edge(&w, e, -3.0)[0].w, 1e-6);
}

#[test]
fn merge_at_2x2_top_half() {
    let r = merge_at(&grid_2x2(), Orientation::Vertical, 0.5, 0.25).unwrap();
    assert_eq!(3, r.len());
    assert!(r.iter().any(|z| near(z.w, 1.0) && near(z.h, 0.5) && near(z.y, 0.0)));
    assert_close(1.0, sum_area(&r), 1e-9);
}

#[test]
fn merge_at_non_rectangular_returns_null() {
    assert!(merge_at(&wide_left(), Orientation::Vertical, 0.6, 0.25).is_none());
}
#[test]
fn merge_at_no_edge_there_returns_null() {
    assert!(merge_at(&wide_left(), Orientation::Vertical, 0.3, 0.25).is_none());
}
#[test]
fn merge_at_horizontal() {
    let r = merge_at(&wide_left(), Orientation::Horizontal, 0.5, 0.8).unwrap();
    assert_rects(&[RectD::new(0.0, 0.0, 0.6, 1.0), RectD::new(0.6, 0.0, 0.4, 1.0)], &r);
}
#[test]
fn merge_at_last_edge_leaves_single_zone() {
    let s = split(&one(), 0, Orientation::Vertical, 0.5);
    assert_eq!(1, merge_at(&s, Orientation::Vertical, 0.5, 0.5).unwrap().len());
}

#[test]
fn snap_value_snaps_within_tol_only() {
    assert_eq!(0.5, snap_value(0.507, [0.5, 0.25], 0.01));
    assert_eq!(0.52, snap_value(0.52, [0.5], 0.01));
}
