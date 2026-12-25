//! Rounds positions and sizes to whole cells without gaps or overlaps between neighbours.

use crate::style::{Dimension, PhysicalEdge};
use crate::tree::{NodeId, Tree};

fn inexact_eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.0001
}

/// The same as `value % 1.0`, which takes a while to compute.
fn fraction(value: f64) -> f64 {
    const ALL_WHOLE_FROM: f64 = (1_u64 << 52) as f64;
    if value.abs() < ALL_WHOLE_FROM { value - (value as i64) as f64 } else { value % 1.0 }
}

fn is_whole(value: f64) -> bool {
    // There are no digits left for a fraction once this is added.
    const LARGE: f64 = (3_u64 << 51) as f64;
    value.is_finite() && (value + LARGE) - LARGE == value
}

/// Round to the closest multiple of `1 / scale`.
pub fn round_to_grid(value: f64, scale: f64, force_ceil: bool, force_floor: bool) -> f32 {
    let value = value * scale;
    // Most values are whole already.
    if is_whole(value) {
        // Without the zero, this could be a negative one.
        return (value / scale) as f32 + 0.0;
    }
    let mut fraction = fraction(value);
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

/// Coordinates up to here, in pixels, are exact in every step of the calculation.
const LIMIT: f64 = (1 << 23) as f64;

/// Round a node and everything below it.
pub fn round_layout(tree: &mut Tree, root: NodeId, scale: f64) {
    // Other scales have whole pixels that aren't exact in points, such as a third.
    let is_exact = scale > 0.0 && scale.to_bits().trailing_zeros() >= f64::MANTISSA_DIGITS - 1;
    round_node(tree, root, scale, is_exact, 0.0, 0.0);
}

/// Whether moving whole pixels away from here is exact, so that everything there is rounded the same way.
fn is_exact_start(pixels: f64) -> bool {
    is_whole(pixels * (1 << 28) as f64)
}

/// Returns how far the node and everything below it reach from its parent, in pixels.
fn round_node(tree: &mut Tree, id: NodeId, scale: f64, is_exact: bool, left: f64, top: f64) -> f64 {
    let node = &mut tree[id];
    let layout = &mut node.layout;
    let position = [PhysicalEdge::Left, PhysicalEdge::Top].map(|edge| f64::from(layout.position(edge)));
    let [width, height] = layout.dimensions.map(f64::from);
    let (absolute_left, absolute_top) = (left + position[0], top + position[1]);

    let is_rounded = |value: f64| is_whole(value * scale) && (value * scale).abs() < LIMIT;
    let values = [position[0], position[1], absolute_left, absolute_top, width, height];
    if is_exact && values.into_iter().all(is_rounded) {
        // Only negative zeros change.
        layout.position = layout.position.map(|value| value + 0.0);
        layout.dimensions = layout.dimensions.map(|value| value + 0.0);
    } else {
        // Measured text is never rounded down, so that it isn't truncated.
        let is_text = node.is_measured;
        let round_size = |start: f64, size: f64| {
            let fraction = fraction(size * scale);
            let fractional = !inexact_eq(fraction, 0.0) && !inexact_eq(fraction, 1.0);
            round_to_grid(start + size, scale, is_text && fractional, is_text && !fractional)
                - round_to_grid(start, scale, false, is_text)
        };
        layout.set_position(PhysicalEdge::Left, round_to_grid(position[0], scale, false, is_text));
        layout.set_position(PhysicalEdge::Top, round_to_grid(position[1], scale, false, is_text));
        layout.dimensions[Dimension::Width as usize] = round_size(absolute_left, width);
        layout.dimensions[Dimension::Height as usize] = round_size(absolute_top, height);
    }

    let (offset, size) = (layout.position, layout.dimensions);
    let mut reach = f64::from(layout.reach);
    let stays_rounded = [absolute_left, absolute_top].into_iter().all(|start| {
        let start = start * scale;
        is_exact_start(start) && start.abs() + reach < LIMIT
    });
    if !stays_rounded {
        reach = 0.0;
        for index in 0..tree[id].children.len() {
            let child = tree[id].children[index];
            reach = reach.max(round_node(tree, child, scale, is_exact, absolute_left, absolute_top));
        }
        tree[id].layout.reach = if is_exact { reach as f32 } else { f32::INFINITY };
    }
    // Undefined values are never within the limit.
    let reach = |axis: usize| {
        let pixels = |value: f32| (f64::from(value) * scale).abs();
        let reach = pixels(offset[axis]) + pixels(size[axis]).max(reach);
        if reach < LIMIT { reach } else { f64::INFINITY }
    };
    reach(0).max(reach(1))
}
