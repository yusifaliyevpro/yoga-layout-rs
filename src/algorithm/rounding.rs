//! Rounds positions and sizes to whole cells without gaps or overlaps between neighbours.

use crate::style::{Dimension, PhysicalEdge};
use crate::tree::{NodeId, Tree};

fn inexact_eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.0001
}

/// Round to the closest multiple of `1 / scale`.
pub fn round_to_grid(value: f64, scale: f64, force_ceil: bool, force_floor: bool) -> f32 {
    let value = value * scale;
    // Most values are whole already, and the remainder takes a while to compute.
    let whole = value as i32;
    if f64::from(whole) == value {
        return (f64::from(whole) / scale) as f32;
    }
    let mut fraction = value % 1.0;
    if fraction < 0.0 {
        fraction += 1.0;
    }
    let floor = value - fraction;
    let rounds_up = if inexact_eq(fraction, 0.0) {
        false
    } else if inexact_eq(fraction, 1.0) || force_ceil {
        true
    } else if force_floor {
        false
    } else {
        fraction > 0.5 || inexact_eq(fraction, 0.5)
    };
    ((floor + if rounds_up { 1.0 } else { 0.0 }) / scale) as f32
}

pub fn round_layout(tree: &mut Tree, id: NodeId, scale: f64, parent_left: f64, parent_top: f64) {
    let node = &mut tree[id];
    let layout = &mut node.layout;
    let [left, top] = [PhysicalEdge::Left, PhysicalEdge::Top].map(|edge| f64::from(layout.position(edge)));
    let [width, height] = layout.dimensions.map(f64::from);
    let (absolute_left, absolute_top) = (parent_left + left, parent_top + top);

    // Measured text is never rounded down, so that it isn't truncated.
    let is_text = node.is_measured;
    let has_fraction = |size: f64| {
        let size = size * scale;
        f64::from(size as i32) != size && !inexact_eq(size % 1.0, 0.0) && !inexact_eq(size % 1.0, 1.0)
    };
    let round_size = |start: f64, size: f64| {
        let fractional = has_fraction(size);
        round_to_grid(start + size, scale, is_text && fractional, is_text && !fractional)
            - round_to_grid(start, scale, false, is_text)
    };
    layout.set_position(PhysicalEdge::Left, round_to_grid(left, scale, false, is_text));
    layout.set_position(PhysicalEdge::Top, round_to_grid(top, scale, false, is_text));
    layout.dimensions[Dimension::Width as usize] = round_size(absolute_left, width);
    layout.dimensions[Dimension::Height as usize] = round_size(absolute_top, height);

    for index in 0..tree[id].children.len() {
        let child = tree[id].children[index];
        round_layout(tree, child, scale, absolute_left, absolute_top);
    }
}
