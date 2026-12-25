//! The flexbox algorithm: a port of Yoga's `CalculateLayout`.
//!
//! Sizes flow down as [`Constraints`] and come back as measured dimensions. NaN stands for an
//! undefined size everywhere, as it does in Yoga.

mod absolute;
mod cache;
mod flex;
pub(crate) use flex::Item;
mod rounding;

use crate::config::Config;
use crate::layout::{CachedMeasurement, EdgeWidths};
use crate::style::{
    Align, Dimension, Direction, Display, FlexDirection, Length, PhysicalEdge, PositionType, inexact_eq,
};
use crate::tree::{Node, NodeId, Tree};

/// How the available size passed to a measure function limits the content.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MeasureMode {
    /// Any size is fine; the available size is NaN.
    Undefined,
    /// The content has to have this size.
    Exactly,
    /// The content can be smaller, but not larger.
    AtMost,
}

/// The size of a node's content, in points.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Size {
    /// Horizontal size.
    pub width: f32,
    /// Vertical size.
    pub height: f32,
}

/// Measures a node's content for the available width and height.
pub type MeasureFn<'a> = dyn FnMut(NodeId, f32, MeasureMode, f32, MeasureMode) -> Size + 'a;

/// Finds the baseline of a node with the given width and height, as a distance from its top.
pub type BaselineFn<'a> = dyn FnMut(NodeId, f32, f32) -> f32 + 'a;

/// How a box is sized within the available space.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SizingMode {
    /// Fill the available space.
    StretchFit,
    /// As large as the content wants.
    MaxContent,
    /// As large as the content wants, up to the available space.
    FitContent,
}

impl SizingMode {
    fn measure_mode(self) -> MeasureMode {
        match self {
            Self::StretchFit => MeasureMode::Exactly,
            Self::MaxContent => MeasureMode::Undefined,
            Self::FitContent => MeasureMode::AtMost,
        }
    }
}

/// Space offered to a node. Arrays hold the width first, then the height.
#[derive(Clone, Copy)]
pub(crate) struct Constraints {
    pub available: [f32; 2],
    pub modes: [SizingMode; 2],
    /// Size of the owner's content box, which percentages refer to.
    pub owner: [f32; 2],
}

/// One layout pass over a tree.
pub(crate) struct Engine<'t, 'm> {
    tree: &'t mut Tree,
    measure: &'t mut MeasureFn<'m>,
    baseline: &'t mut BaselineFn<'m>,
    config: Config,
    config_version: u32,
    generation: u32,
    /// The items of all containers that are being laid out, with the innermost last.
    items: Vec<Item>,
}

impl<'t, 'm> Engine<'t, 'm> {
    pub fn new(
        tree: &'t mut Tree,
        measure: &'t mut MeasureFn<'m>,
        baseline: &'t mut BaselineFn<'m>,
        generation: u32,
    ) -> Self {
        let (config, config_version) = (tree.config(), tree.config_version);
        let items = std::mem::take(&mut tree.items);
        Self { tree, measure, baseline, config, config_version, generation, items }
    }

    pub fn run(&mut self, root: NodeId, owner_width: f32, owner_height: f32, owner_direction: Direction) {
        self.tree[root].process_dimensions();
        let direction = self.resolve_direction(root, owner_direction);
        let size = |axis: FlexDirection, owner_size: f32| {
            let dimension = axis.dimension();
            let style = &self.tree[root].style;
            if self.has_definite_length(root, dimension, owner_size) {
                let size = self.resolved_dimension(root, direction, dimension, owner_size, owner_width);
                return (size + style.margin_along(axis, owner_width), SizingMode::StretchFit);
            }
            let max = style.max_size(dimension, direction, owner_size, owner_width);
            if !max.is_nan() {
                return (max, SizingMode::FitContent);
            }
            let mode = if owner_size.is_nan() { SizingMode::MaxContent } else { SizingMode::StretchFit };
            (owner_size, mode)
        };
        let (width, width_mode) = size(FlexDirection::Row, owner_width);
        let (height, height_mode) = size(FlexDirection::Column, owner_height);
        let constraints = Constraints {
            available: [width, height],
            modes: [width_mode, height_mode],
            owner: [owner_width, owner_height],
        };
        if self.layout_node(root, constraints, owner_direction, true, 0) {
            let direction = self.tree.layout(root).direction;
            self.tree[root].set_initial_position(direction, owner_width, owner_height);
            let scale = self.config.point_scale_factor;
            if scale != 0.0 {
                rounding::round_layout(self.tree, root, f64::from(scale));
            }
        }
        self.tree.items = std::mem::take(&mut self.items);
    }

    #[inline]
    fn child(&self, parent: NodeId, index: usize) -> NodeId {
        self.tree[parent].layout_children()[index]
    }

    #[inline]
    fn child_count(&self, parent: NodeId) -> usize {
        self.tree[parent].layout_children().len()
    }

    fn resolve_direction(&self, id: NodeId, owner_direction: Direction) -> Direction {
        self.tree[id].style.resolve_direction(owner_direction)
    }

    fn has_definite_length(&self, id: NodeId, dimension: Dimension, owner_size: f32) -> bool {
        self.tree[id].size(dimension).resolve(owner_size) >= 0.0
    }

    fn resolved_dimension(
        &self,
        id: NodeId,
        direction: Direction,
        dimension: Dimension,
        reference: f32,
        owner_width: f32,
    ) -> f32 {
        let node = &self.tree[id];
        node.style.resolve_size(node.size(dimension), dimension, direction, reference, owner_width)
    }

    fn resolve_flex_basis(
        &self,
        id: NodeId,
        direction: Direction,
        axis: FlexDirection,
        reference: f32,
        owner_width: f32,
    ) -> f32 {
        let style = &self.tree[id].style;
        let basis = match style.flex_basis {
            Length::Auto | Length::Undefined
                if style.flex.is_some_and(|flex| flex > 0.0) && !self.config.use_web_defaults =>
            {
                Length::Points(0.0)
            }
            basis => basis,
        };
        style.resolve_size(basis, axis.dimension(), direction, reference, owner_width)
    }

    /// The root never flexes.
    fn flex_grow(&self, id: NodeId) -> f32 {
        let node = &self.tree[id];
        if node.parent.is_none() { 0.0 } else { node.style.grow_factor() }
    }

    fn child_alignment(&self, parent: NodeId, child: NodeId) -> Align {
        let parent = &self.tree[parent].style;
        self.tree[child].style.alignment_in(parent.align_items, parent.flex_direction.is_row())
    }

    fn padding_and_border(&self, id: NodeId, axis: FlexDirection, direction: Direction, width: f32) -> f32 {
        self.tree[id].style.padding_and_border_along(axis, direction, width)
    }

    /// Clamp to the minimum and maximum size.
    fn bound_to_limits(
        &self,
        id: NodeId,
        axis: FlexDirection,
        direction: Direction,
        value: f32,
        axis_size: f32,
        width: f32,
    ) -> f32 {
        let style = &self.tree[id].style;
        if !style.has_limits(axis.dimension()) {
            return value;
        }
        let max = style.max_size(axis.dimension(), direction, axis_size, width);
        if max >= 0.0 && value > max {
            return max;
        }
        let min = style.min_size(axis.dimension(), direction, axis_size, width);
        if min >= 0.0 && value < min {
            return min;
        }
        value
    }

    /// Like [`Self::bound_to_limits`], but never smaller than the padding and border.
    fn bound_axis(
        &self,
        id: NodeId,
        axis: FlexDirection,
        direction: Direction,
        value: f32,
        axis_size: f32,
        width: f32,
    ) -> f32 {
        self.bound_to_limits(id, axis, direction, value, axis_size, width)
            .max(self.padding_and_border(id, axis, direction, width))
    }

    /// Turn an offset from one edge into the offset from the opposite edge.
    fn opposite_position(&self, position: f32, axis: FlexDirection, container: NodeId, id: NodeId) -> f32 {
        let dimension = axis.dimension();
        self.tree.layout(container).measured(dimension) - self.tree.layout(id).measured(dimension) - position
    }

    fn set_trailing_position(&mut self, container: NodeId, child: NodeId, axis: FlexDirection) {
        let start = self.tree.layout(child).position(axis.flex_start());
        let position = self.opposite_position(start, axis, container, child);
        self.tree[child].layout.set_position(axis.flex_end(), position);
    }

    /// Size a node, and with `performs_layout` also position everything inside it. Returns whether
    /// that took any work.
    fn layout_node(
        &mut self,
        id: NodeId,
        constraints: Constraints,
        owner_direction: Direction,
        performs_layout: bool,
        depth: u32,
    ) -> bool {
        let depth = depth + 1;
        let Constraints { available, modes, owner } = constraints;
        let (generation, scale) = (self.generation, self.config.point_scale_factor);
        let node = &mut self.tree[id];
        let needs_visit = (node.is_dirty && node.layout.generation != generation)
            || node.layout.last_owner_direction != owner_direction
            || node.layout.config_version != self.config_version;
        if needs_visit {
            node.layout.cached_measurements.clear();
            node.layout.cached_layout = CachedMeasurement::EMPTY;
        }

        let layout = &node.layout;
        let cached = if node.is_measured {
            let margins = [
                node.style.margin_along(FlexDirection::Row, owner[0]),
                node.style.margin_along(FlexDirection::Column, owner[0]),
            ];
            let question = cache::Question::new(available, modes, margins, scale);
            let answers = |cached: &CachedMeasurement| question.is_answered_by(cached);
            Some(layout.cached_layout).filter(answers).or_else(|| layout.cached_measurements.find(answers))
        } else {
            let matches = |cached: &CachedMeasurement| cached.matches(available, modes);
            if performs_layout {
                Some(layout.cached_layout).filter(matches)
            } else {
                layout.cached_measurements.find(matches)
            }
        };
        let cached = cached.map(|cached| cached.computed);

        if let Some(computed) = cached
            && !needs_visit
        {
            node.layout.measured = computed;
            node.finish_layout(performs_layout, generation);
            return false;
        }

        self.compute(id, constraints, owner_direction, performs_layout, depth);
        let node = &mut self.tree[id];
        let layout = &mut node.layout;
        layout.last_owner_direction = owner_direction;
        layout.config_version = self.config_version;
        if cached.is_none() {
            let entry = CachedMeasurement { available, modes, computed: layout.measured };
            layout.cached_measurements.make_space();
            if performs_layout {
                layout.cached_layout = entry;
            } else {
                layout.cached_measurements.push(entry);
            }
        }
        node.finish_layout(performs_layout, generation);
        true
    }

    fn compute(
        &mut self,
        id: NodeId,
        constraints: Constraints,
        owner_direction: Direction,
        performs_layout: bool,
        depth: u32,
    ) {
        let owner_width = constraints.owner[0];
        let direction = self.resolve_direction(id, owner_direction);
        let Node { layout, style, .. } = &mut self.tree[id];
        layout.direction = direction;
        let mut margins = [0.0; 2];
        if style.has_edges() {
            let edges = layout.edges.get_or_insert_default();
            **edges = EdgeWidths {
                margin: style.margin.on_every_side(|edge| style.margin_at(edge, direction, owner_width)),
                border: style.border.on_every_side(|edge| style.border_at(edge, direction)),
                padding: style.padding.on_every_side(|edge| style.padding_at(edge, direction, owner_width)),
            };
            margins = [edges.margin[0] + edges.margin[2], edges.margin[1] + edges.margin[3]];
        } else {
            layout.edges = None;
        }
        if performs_layout {
            layout.reach = f32::INFINITY;
        }
        let [width, height] = constraints.available;
        let content = Constraints { available: [width - margins[0], height - margins[1]], ..constraints };

        if self.tree[id].is_measured {
            self.measure_content(id, direction, content);
        } else if self.child_count(id) == 0 {
            self.measure_empty(id, direction, content);
            self.clean_up_contents(id);
        } else if !performs_layout && self.measure_fixed(id, direction, content) {
            self.clean_up_contents(id);
        } else {
            self.clean_up_contents(id);
            self.layout_flex(id, content, direction, owner_direction, performs_layout, depth);
        }
    }

    fn set_measured(&mut self, id: NodeId, direction: Direction, size: [f32; 2], owner: [f32; 2]) {
        let width = self.bound_axis(id, FlexDirection::Row, direction, size[0], owner[0], owner[0]);
        let height = self.bound_axis(id, FlexDirection::Column, direction, size[1], owner[1], owner[0]);
        self.tree[id].layout.measured = [width, height];
    }

    /// Padding and border on both sides, along each axis.
    fn insets(&self, id: NodeId) -> [f32; 2] {
        let layout = self.tree.layout(id);
        [(PhysicalEdge::Left, PhysicalEdge::Right), (PhysicalEdge::Top, PhysicalEdge::Bottom)].map(
            |(start, end)| {
                layout.padding(start) + layout.padding(end) + layout.border(start) + layout.border(end)
            },
        )
    }

    fn measure_content(&mut self, id: NodeId, direction: Direction, constraints: Constraints) {
        let Constraints { mut available, modes, owner } = constraints;
        if modes == [SizingMode::StretchFit; 2] {
            self.set_measured(id, direction, available, owner);
            return;
        }

        let insets = self.insets(id);
        let mut inner = [f32::NAN; 2];
        for axis in 0..2 {
            if modes[axis] == SizingMode::MaxContent {
                available[axis] = f32::NAN;
            } else if !available[axis].is_nan() {
                inner[axis] = (available[axis] - insets[axis]).max(0.0);
            }
        }
        let size = (self.measure)(id, inner[0], modes[0].measure_mode(), inner[1], modes[1].measure_mode());
        let content = [size.width.max(0.0), size.height.max(0.0)];
        for axis in 0..2 {
            if modes[axis] != SizingMode::StretchFit {
                available[axis] = content[axis] + insets[axis];
            }
        }
        self.set_measured(id, direction, available, owner);
    }

    fn measure_empty(&mut self, id: NodeId, direction: Direction, constraints: Constraints) {
        let insets = self.insets(id);
        let mut size = constraints.available;
        for axis in 0..2 {
            if constraints.modes[axis] != SizingMode::StretchFit {
                size[axis] = insets[axis];
            }
        }
        self.set_measured(id, direction, size, constraints.owner);
    }

    /// Skip the algorithm when only the size is needed and it is already certain.
    fn measure_fixed(&mut self, id: NodeId, direction: Direction, constraints: Constraints) -> bool {
        let Constraints { available, modes, owner } = constraints;
        let has_no_room = |axis: usize| modes[axis] == SizingMode::FitContent && available[axis] <= 0.0;
        if !has_no_room(0) && !has_no_room(1) && modes != [SizingMode::StretchFit; 2] {
            return false;
        }
        let size = [0, 1].map(|axis| {
            let is_negative = modes[axis] == SizingMode::FitContent && available[axis] < 0.0;
            if available[axis].is_nan() || is_negative { 0.0 } else { available[axis] }
        });
        self.set_measured(id, direction, size, owner);
        true
    }

    /// Height from the top of a node to its text baseline.
    fn baseline(&mut self, id: NodeId) -> f32 {
        let node = &self.tree[id];
        if node.has_baseline {
            let [width, height] = node.layout.measured;
            return (self.baseline)(id, width, height);
        }
        let mut baseline_child = None;
        for &child in node.layout_children() {
            if self.tree[child].line_index > 0 {
                break;
            }
            if self.tree[child].style.is_absolute() {
                continue;
            }
            if self.child_alignment(id, child) == Align::Baseline || self.tree[child].is_reference_baseline {
                baseline_child = Some(child);
                break;
            }
            baseline_child = baseline_child.or(Some(child));
        }
        match baseline_child {
            Some(child) => self.baseline(child) + self.tree.layout(child).top(),
            None => self.tree.layout(id).measured(Dimension::Height),
        }
    }

    fn zero_out(&mut self, id: NodeId) {
        self.tree[id].layout.zero();
        self.tree[id].has_new_layout = true;
        for index in 0..self.tree[id].children.len() {
            let child = self.tree[id].children[index];
            self.zero_out(child);
        }
    }

    /// Nodes with `display: contents` have no layout of their own, and nothing else visits them.
    fn clean_up_contents(&mut self, id: NodeId) {
        if self.tree[id].flattened.is_none() {
            return;
        }
        for index in 0..self.tree[id].children.len() {
            let child = self.tree[id].children[index];
            let node = &mut self.tree[child];
            if node.style.display == Display::Contents {
                node.layout.zero();
                node.has_new_layout = true;
                node.is_dirty = false;
                self.clean_up_contents(child);
            }
        }
    }
}

impl Node {
    fn finish_layout(&mut self, performs_layout: bool, generation: u32) {
        if performs_layout {
            self.layout.dimensions = self.layout.measured;
            self.is_dirty = false;
            self.has_new_layout = true;
        }
        self.layout.generation = generation;
    }

    /// Equal minimum and maximum sizes act as a fixed size.
    fn process_dimensions(&mut self) {
        for axis in 0..2 {
            let (min, max) = (self.style.min_dimensions[axis], self.style.max_dimensions[axis]);
            let is_fixed = match (max, min) {
                (Length::Points(max), Length::Points(min)) | (Length::Percent(max), Length::Percent(min)) => {
                    inexact_eq(max, min)
                }
                (Length::Auto, Length::Auto) => true,
                _ => false,
            };
            self.is_fixed[axis] = is_fixed;
        }
    }

    /// Start from margins and relative insets; the flex algorithm adds to this later.
    fn set_initial_position(&mut self, direction: Direction, owner_width: f32, owner_height: f32) {
        if self.style.has_no_offsets() {
            self.layout.position = [0.0; 4];
            return;
        }
        let resolved = if self.parent.is_some() { direction } else { Direction::Ltr };
        let main_axis = self.style.flex_direction.resolve(resolved);
        for axis in [main_axis, main_axis.cross(resolved)] {
            let size = if axis.is_row() { owner_width } else { owner_height };
            let style = &self.style;
            let offset = if style.position_type == PositionType::Static {
                0.0
            } else if style.has_inset(axis.inline_start(resolved), resolved) {
                style.inset_at(axis.inline_start(resolved), resolved, size)
            } else {
                -style.inset_at(axis.inline_end(resolved), resolved, size)
            };
            for edge in [axis.inline_start(direction), axis.inline_end(direction)] {
                self.layout.set_position(edge, self.style.margin_at(edge, direction, owner_width) + offset);
            }
        }
    }
}
