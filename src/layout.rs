//! Results of a layout pass, with the measurements cached between passes.

use crate::algorithm::SizingMode;
use crate::style::{Dimension, Direction, PhysicalEdge};

/// Yoga found that nearly all layouts need fewer entries than this.
pub(crate) const MAX_CACHED_MEASUREMENTS: usize = 8;

/// How many of them are kept without another allocation, which is all that most nodes need.
const INLINE_MEASUREMENTS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub(crate) struct CachedMeasurement {
    pub available: [f32; 2],
    pub modes: [SizingMode; 2],
    pub computed: [f32; 2],
}

impl CachedMeasurement {
    pub const EMPTY: Self =
        Self { available: [-1.0; 2], modes: [SizingMode::MaxContent; 2], computed: [-1.0; 2] };
}

/// The last measurements of a node.
#[derive(Clone, Debug)]
pub(crate) struct Measurements {
    count: u8,
    inline: [CachedMeasurement; INLINE_MEASUREMENTS],
    more: Option<Box<[CachedMeasurement; MAX_CACHED_MEASUREMENTS - INLINE_MEASUREMENTS]>>,
}

impl Measurements {
    const EMPTY: Self =
        Self { count: 0, inline: [CachedMeasurement::EMPTY; INLINE_MEASUREMENTS], more: None };

    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Clear the measurements if there is no space for another one, as Yoga does.
    pub fn make_space(&mut self) {
        if self.count as usize == MAX_CACHED_MEASUREMENTS {
            self.count = 0;
        }
    }

    pub fn push(&mut self, measurement: CachedMeasurement) {
        let index = self.count as usize;
        match index.checked_sub(INLINE_MEASUREMENTS) {
            None => self.inline[index] = measurement,
            Some(index) => {
                let more = self.more.get_or_insert_with(|| {
                    Box::new([CachedMeasurement::EMPTY; MAX_CACHED_MEASUREMENTS - INLINE_MEASUREMENTS])
                });
                more[index] = measurement;
            }
        }
        self.count += 1;
    }

    pub fn find(&self, is_match: impl Fn(&CachedMeasurement) -> bool) -> Option<CachedMeasurement> {
        let count = self.count as usize;
        let inline = &self.inline[..count.min(INLINE_MEASUREMENTS)];
        let more = self.more.as_deref().map_or(&[][..], |more| &more[..count - inline.len()]);
        inline.iter().chain(more).find(|cached| is_match(cached)).copied()
    }
}

/// Resolved widths for each physical edge.
#[derive(Clone, Debug, Default)]
pub(crate) struct EdgeWidths {
    pub margin: [f32; 4],
    pub border: [f32; 4],
    pub padding: [f32; 4],
}

/// Position and size of a node, relative to its parent.
#[derive(Clone, Debug)]
pub struct Layout {
    pub(crate) computed_flex_basis: f32,
    pub(crate) flex_basis_generation: u32,
    pub(crate) had_overflow: bool,
    pub(crate) generation: u32,
    pub(crate) config_version: u32,
    pub(crate) last_owner_direction: Direction,
    pub(crate) cached_measurements: Measurements,
    pub(crate) cached_layout: CachedMeasurement,

    pub(crate) direction: Direction,
    pub(crate) dimensions: [f32; 2],
    pub(crate) measured: [f32; 2],
    pub(crate) position: [f32; 4],
    /// Most nodes have none of these.
    pub(crate) edges: Option<Box<EdgeWidths>>,
    /// How far the rounded nodes below this one reach from its position, in pixels. Infinite when some of
    /// them have to be rounded.
    pub(crate) reach: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            computed_flex_basis: f32::NAN,
            flex_basis_generation: 0,
            had_overflow: false,
            generation: 0,
            config_version: 0,
            last_owner_direction: Direction::Inherit,
            cached_measurements: Measurements::EMPTY,
            cached_layout: CachedMeasurement::EMPTY,
            direction: Direction::Inherit,
            dimensions: [f32::NAN; 2],
            measured: [f32::NAN; 2],
            position: [0.0; 4],
            edges: None,
            reach: f32::INFINITY,
        }
    }
}

impl Layout {
    /// Distance from the left edge of the parent.
    pub fn left(&self) -> f32 {
        self.position(PhysicalEdge::Left)
    }

    /// Distance from the top edge of the parent.
    pub fn top(&self) -> f32 {
        self.position(PhysicalEdge::Top)
    }

    /// Width, including padding and border.
    pub fn width(&self) -> f32 {
        self.dimensions[Dimension::Width as usize]
    }

    /// Height, including padding and border.
    pub fn height(&self) -> f32 {
        self.dimensions[Dimension::Height as usize]
    }

    /// Distance from an edge of the parent. `Right` and `Bottom` are only known in reversed directions.
    pub fn position(&self, edge: PhysicalEdge) -> f32 {
        self.position[edge as usize]
    }

    /// Width of the margin, with percentages resolved.
    pub fn margin(&self, edge: PhysicalEdge) -> f32 {
        self.edges.as_ref().map_or(0.0, |edges| edges.margin[edge as usize])
    }

    /// Width of the border.
    pub fn border(&self, edge: PhysicalEdge) -> f32 {
        self.edges.as_ref().map_or(0.0, |edges| edges.border[edge as usize])
    }

    /// Width of the padding, with percentages resolved.
    pub fn padding(&self, edge: PhysicalEdge) -> f32 {
        self.edges.as_ref().map_or(0.0, |edges| edges.padding[edge as usize])
    }

    /// The direction of text that applied to the node.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Whether anything inside was too large to fit.
    pub fn had_overflow(&self) -> bool {
        self.had_overflow
    }

    pub(crate) fn measured(&self, dimension: Dimension) -> f32 {
        self.measured[dimension as usize]
    }

    pub(crate) fn set_position(&mut self, edge: PhysicalEdge, value: f32) {
        self.position[edge as usize] = value;
    }

    pub(crate) fn zero(&mut self) {
        *self = Self { dimensions: [0.0; 2], ..Self::default() };
    }
}
