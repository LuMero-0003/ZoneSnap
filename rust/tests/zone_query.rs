mod common;
use common::*;
use zonesnap::model::layout::builtin_layouts;
use zonesnap::model::zone_query::*;
use zonesnap::model::{Direction, RectD};

#[test]
fn hit_test_center_returns_single() {
    assert_eq!(vec![0], hit_test(&wide_left(), 0.3, 0.5, 0.02, 0.02));
}
#[test]
fn hit_test_near_vertical_border_returns_both() {
    assert_eq!(vec![0, 1], hit_test(&wide_left(), 0.59, 0.2, 0.02, 0.02));
}
#[test]
fn hit_test_near_triple_point_returns_three() {
    assert_eq!(vec![0, 1, 2], hit_test(&wide_left(), 0.6, 0.5, 0.02, 0.02));
}
#[test]
fn hit_test_outside_returns_empty() {
    assert!(hit_test(&wide_left(), 1.5, 0.5, 0.02, 0.02).is_empty());
}
#[test]
fn union_of_right_column() {
    assert_rect(RectD::new(0.6, 0.0, 0.4, 1.0), union(&wide_left(), &[1, 2]));
}
#[test]
fn neighbor_right_of_left_ties_go_to_lower_index() {
    assert_eq!(Some(1), neighbor(&wide_left(), 0, Direction::Right));
}
#[test]
fn neighbor_down_from_top_right() {
    assert_eq!(Some(2), neighbor(&wide_left(), 1, Direction::Down));
}
#[test]
fn neighbor_left_from_bottom_right() {
    assert_eq!(Some(0), neighbor(&wide_left(), 2, Direction::Left));
}
#[test]
fn neighbor_none_at_edge() {
    assert_eq!(None, neighbor(&wide_left(), 0, Direction::Left));
}
#[test]
fn neighbor_requires_perpendicular_overlap() {
    assert_eq!(Some(2), neighbor(&grid_2x2(), 0, Direction::Down));
}
#[test]
fn neighbor_prefers_closest() {
    let three = builtin_layouts()[1].zones.clone();
    assert_eq!(Some(1), neighbor(&three, 0, Direction::Right));
    assert_eq!(Some(1), neighbor(&three, 2, Direction::Left));
}
#[test]
fn nearest_picks_max_overlap() {
    assert_eq!(Some(2), nearest(&wide_left(), RectD::new(0.55, 0.6, 0.4, 0.3)));
}
#[test]
fn nearest_without_overlap_picks_closest_center() {
    assert_eq!(Some(1), nearest(&wide_left(), RectD::new(1.2, 0.1, 0.2, 0.2)));
}
#[test]
fn nearest_empty_is_minus_one() {
    assert_eq!(None, nearest(&[], RectD::new(0.0, 0.0, 1.0, 1.0)));
}
#[test]
fn entry_zone_moving_right_enters_leftmost() {
    assert_eq!(Some(0), entry_zone(&wide_left(), Direction::Right, 0.9));
}
#[test]
fn entry_zone_moving_left_enters_right_column_by_along() {
    assert_eq!(Some(2), entry_zone(&wide_left(), Direction::Left, 0.9));
}
#[test]
fn entry_zone_moving_down_enters_top_row_by_along() {
    assert_eq!(Some(1), entry_zone(&grid_2x2(), Direction::Down, 0.8));
}
