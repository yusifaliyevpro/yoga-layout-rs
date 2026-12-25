//! Decides when an earlier measurement of a measured node can be reused.

use super::SizingMode;
use super::rounding::round_to_grid;
use crate::layout::CachedMeasurement;
use crate::style::inexact_eq;

impl CachedMeasurement {
    /// The exact same question was asked before.
    pub fn matches(&self, available: [f32; 2], modes: [SizingMode; 2]) -> bool {
        self.modes == modes
            && inexact_eq(self.available[0], available[0])
            && inexact_eq(self.available[1], available[1])
    }
}

/// What a measured node is asked for.
pub struct Question {
    available: [f32; 2],
    rounded: [f32; 2],
    modes: [SizingMode; 2],
    /// The available size without the margins.
    size: [f32; 2],
    scale: f32,
}

impl Question {
    pub fn new(available: [f32; 2], modes: [SizingMode; 2], margins: [f32; 2], scale: f32) -> Self {
        let size = [available[0] - margins[0], available[1] - margins[1]];
        Self { available, rounded: available.map(|value| round(value, scale)), modes, size, scale }
    }

    /// The answer to an earlier question also answers this one.
    pub fn is_answered_by(&self, cached: &CachedMeasurement) -> bool {
        !cached.computed.iter().any(|size| *size < 0.0)
            && (0..2).all(|axis| self.is_axis_answered_by(axis, cached))
    }

    fn is_axis_answered_by(&self, axis: usize, cached: &CachedMeasurement) -> bool {
        let (last_available, last_mode, computed) =
            (cached.available[axis], cached.modes[axis], cached.computed[axis]);
        let (mode, size) = (self.modes[axis], self.size[axis]);
        if last_mode == mode
            && (last_available == self.available[axis]
                || inexact_eq(round(last_available, self.scale), self.rounded[axis]))
        {
            return true;
        }
        match (mode, last_mode) {
            (SizingMode::StretchFit, _) => inexact_eq(size, computed),
            // The unconstrained size still fits.
            (SizingMode::FitContent, SizingMode::MaxContent) => {
                size >= computed || inexact_eq(size, computed)
            }
            // The limit got stricter, but the content was already smaller.
            (SizingMode::FitContent, SizingMode::FitContent) => {
                last_available > size && (computed <= size || inexact_eq(size, computed))
            }
            _ => false,
        }
    }
}

fn round(value: f32, scale: f32) -> f32 {
    if scale == 0.0 { value } else { round_to_grid(f64::from(value), f64::from(scale), false, false) }
}
