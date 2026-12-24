//! Settings that apply to a whole tree.

use std::ops::{BitOr, BitOrAssign};

/// Settings of a [`Tree`](crate::Tree). The defaults are those of Yoga.
///
/// Yoga has a config for each node. Here, all nodes of a tree share one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Config {
    /// Physical pixels per point. Positions and sizes are rounded to whole pixels, so with `2.0` they are
    /// multiples of a half. Zero turns rounding off.
    pub point_scale_factor: f32,
    /// Start with the defaults of browsers instead of Yoga's: rows instead of columns, lines that stretch,
    /// and children that shrink.
    ///
    /// Set it before creating nodes, since it changes the style they start with.
    pub use_web_defaults: bool,
    /// Behavior of older versions of Yoga to keep.
    pub errata: Errata,
    /// Calculate the flex basis again in every pass, like browsers do. An experimental feature of Yoga.
    pub web_flex_basis: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { point_scale_factor: 1.0, use_web_defaults: false, errata: Errata::NONE, web_flex_basis: false }
    }
}

/// Mistakes of older versions of Yoga that layouts may depend on. Combine them with `|`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Errata(u32);

impl Errata {
    /// Follow the standard as far as Yoga does.
    pub const NONE: Self = Self(0);
    /// Containers without a size along the main axis take all of the available space when their children
    /// grow.
    pub const STRETCH_FLEX_BASIS: Self = Self(1);
    /// Absolute children without insets ignore the padding of their container.
    pub const ABSOLUTE_POSITION_WITHOUT_INSETS_EXCLUDES_PADDING: Self = Self(2);
    /// Percentages of absolute children refer to the size inside of the container's padding.
    pub const ABSOLUTE_PERCENT_AGAINST_INNER_SIZE: Self = Self(4);
    /// Everything that was ever wrong.
    pub const ALL: Self = Self(0x7fff_ffff);
    /// Everything but [`Errata::STRETCH_FLEX_BASIS`], which is how Yoga 2 behaved.
    pub const CLASSIC: Self = Self(0x7fff_fffe);

    /// Whether any of these are included.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for Errata {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Errata {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}
