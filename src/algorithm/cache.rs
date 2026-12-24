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

    /// The answer to an earlier question also answers this one.
    pub fn answers(
        &self,
        available: [f32; 2],
        modes: [SizingMode; 2],
        margins: [f32; 2],
        scale: f32,
    ) -> bool {
        if self.computed.iter().any(|size| *size < 0.0) {
            return false;
        }
        (0..2).all(|axis| self.answers_axis(axis, available[axis], modes[axis], margins[axis], scale))
    }

    fn answers_axis(&self, axis: usize, available: f32, mode: SizingMode, margin: f32, scale: f32) -> bool {
        let (last_available, last_mode, computed) =
            (self.available[axis], self.modes[axis], self.computed[axis]);
        let round = |value: f32| {
            if scale == 0.0 { value } else { round_to_grid(f64::from(value), f64::from(scale), false, false) }
        };
        if last_mode == mode && inexact_eq(round(last_available), round(available)) {
            return true;
        }

        let size = available - margin;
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
