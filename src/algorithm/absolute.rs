//! Sizes and positions absolutely positioned nodes inside their containing block.

use super::{Constraints, Engine, SizingMode};
use crate::config::Errata;
use crate::style::{Align, Direction, FlexDirection, Justify, PhysicalEdge, PositionType, Wrap};
use crate::tree::NodeId;

/// The node that absolute descendants are positioned against.
#[derive(Clone, Copy)]
pub(super) struct ContainingBlock {
    pub node: NodeId,
    pub width_mode: SizingMode,
    /// Size of its content box, NaN where that is unknown.
    pub inner: [f32; 2],
}

#[derive(Clone, Copy)]
enum Placement {
    Start,
    Center,
    End,
}

impl Engine<'_, '_> {
    /// Lay out the absolute descendants of `parent`, which sits at `left`/`top` in the block. Returns
    /// whether any of them has a new layout.
    pub(super) fn layout_absolute_descendants(
        &mut self,
        block: ContainingBlock,
        parent: NodeId,
        direction: Direction,
        depth: u32,
        left: f32,
        top: f32,
    ) -> bool {
        let mut has_new_layout = false;
        for index in 0..self.child_count(parent) {
            let child = self.child(parent, index);
            let style = &self.tree[child].style;
            if style.is_hidden() {
                continue;
            }
            match style.position_type {
                PositionType::Relative => {}
                PositionType::Static if self.tree[child].always_forms_containing_block => {}
                PositionType::Static => {
                    let direction = self.resolve_direction(child, direction);
                    let layout = self.tree.layout(child);
                    let (left, top) = (left + layout.left(), top + layout.top());
                    has_new_layout |=
                        self.layout_absolute_descendants(block, child, direction, depth + 1, left, top);
                    // Yoga marks all static siblings after a new layout as well.
                    let node = &mut self.tree[child];
                    node.has_new_layout |= has_new_layout;
                    node.layout.reach = f32::INFINITY;
                }
                PositionType::Absolute => {
                    self.layout_absolute_child(block, parent, child, direction, depth);
                    self.finish_position(block, parent, child, direction, left, top);
                    has_new_layout |= self.tree[child].has_new_layout;
                }
            }
        }
        has_new_layout
    }

    /// Fill in trailing edges, then make insets relative to the parent instead of the block.
    fn finish_position(
        &mut self,
        block: ContainingBlock,
        parent: NodeId,
        child: NodeId,
        direction: Direction,
        left: f32,
        top: f32,
    ) {
        let main_axis = self.tree[parent].style.flex_direction.resolve(direction);
        for axis in [main_axis, main_axis.cross(direction)] {
            if axis.is_reverse() {
                let has_insets = self.tree[child].style.has_insets_along(axis.is_row());
                self.set_trailing_position(if has_insets { block.node } else { parent }, child, axis);
            }
        }

        let node = &mut self.tree[child];
        for (edge, offset, is_row) in [(PhysicalEdge::Left, left, true), (PhysicalEdge::Top, top, false)] {
            if node.style.has_insets_along(is_row) {
                node.layout.set_position(edge, node.layout.position(edge) - offset);
            }
        }
    }

    fn layout_absolute_child(
        &mut self,
        block: ContainingBlock,
        parent: NodeId,
        child: NodeId,
        direction: Direction,
        depth: u32,
    ) {
        let container = &self.tree[block.node];
        let [block_width, block_height] =
            if self.config.errata.contains(Errata::ABSOLUTE_PERCENT_AGAINST_INNER_SIZE) {
                block.inner
            } else {
                let [width, height] = container.layout.measured;
                [
                    width - container.style.border_along(FlexDirection::Row),
                    height - container.style.border_along(FlexDirection::Column),
                ]
            };

        let main_axis = self.tree[parent].style.flex_direction.resolve(direction);
        let style = &self.tree[child].style;
        let margin_row = style.margin_along(FlexDirection::Row, block_width);
        let margin_column = style.margin_along(FlexDirection::Column, block_width);
        let aspect_ratio = style.aspect_ratio;

        let size = |axis: FlexDirection, block_size: f32, margin: f32| {
            let dimension = axis.dimension();
            if self.has_definite_length(child, dimension, block_size) {
                return self.resolved_dimension(child, direction, dimension, block_size, block_width)
                    + margin;
            }
            // Without a size, opposite insets determine it.
            let (start, end) = (axis.flex_start(), axis.flex_end());
            if !style.has_inset(start, direction) || !style.has_inset(end, direction) {
                return f32::NAN;
            }
            let borders =
                container.style.border_at(start, direction) + container.style.border_at(end, direction);
            let insets =
                style.inset_at(start, direction, block_size) + style.inset_at(end, direction, block_size);
            let size = container.layout.measured(dimension) - borders - insets;
            self.bound_axis(child, axis, direction, size, block_size, block_width)
        };
        let mut width = size(FlexDirection::Row, block_width, margin_row);
        let mut height = size(FlexDirection::Column, block_height, margin_column);

        if let Some(ratio) = aspect_ratio {
            if width.is_nan() && !height.is_nan() {
                width = margin_row + (height - margin_column) * ratio;
            } else if height.is_nan() && !width.is_nan() {
                height = margin_column + (width - margin_row) / ratio;
            }
        }

        if width.is_nan() || height.is_nan() {
            let mode =
                |size: f32| if size.is_nan() { SizingMode::MaxContent } else { SizingMode::StretchFit };
            let (mut width_mode, height_mode) = (mode(width), mode(height));
            // Let text wrap to the block's width, as browsers do.
            if !main_axis.is_row()
                && width.is_nan()
                && block.width_mode != SizingMode::MaxContent
                && block_width > 0.0
            {
                width = block_width;
                width_mode = SizingMode::FitContent;
            }
            let constraints = Constraints {
                available: [width, height],
                modes: [width_mode, height_mode],
                owner: [block_width, block_height],
            };
            self.layout_node(child, constraints, direction, false, depth);
            let measured = self.tree.layout(child).measured;
            width = measured[0] + margin_row;
            height = measured[1] + margin_column;
        }

        let constraints = Constraints {
            available: [width, height],
            modes: [SizingMode::StretchFit; 2],
            owner: [block_width, block_height],
        };
        self.layout_node(child, constraints, direction, true, depth);

        let justify = match self.tree[parent].style.justify_content {
            Justify::FlexStart | Justify::SpaceBetween => Placement::Start,
            Justify::FlexEnd => Placement::End,
            Justify::Center | Justify::SpaceAround | Justify::SpaceEvenly => Placement::Center,
        };
        let align = self.absolute_alignment(parent, child);
        let size_along = |axis: FlexDirection| if axis.is_row() { block_width } else { block_height };
        let cross_axis = main_axis.cross(direction);
        for (axis, placement) in [(main_axis, justify), (cross_axis, align)] {
            let position =
                self.inset_position(block.node, child, direction, axis, size_along(axis)).unwrap_or_else(
                    || self.placed_position(parent, child, direction, axis, block_width, placement),
                );
            self.tree[child].layout.set_position(axis.flex_start(), position);
        }
    }

    fn absolute_alignment(&self, parent: NodeId, child: NodeId) -> Placement {
        let placement = match self.child_alignment(parent, child) {
            Align::Center => return Placement::Center,
            Align::FlexEnd => Placement::End,
            _ => Placement::Start,
        };
        match (self.tree[parent].style.flex_wrap, placement) {
            (Wrap::WrapReverse, Placement::End) => Placement::Start,
            (Wrap::WrapReverse, _) => Placement::End,
            _ => placement,
        }
    }

    /// Position from the insets, if any. The inline start inset wins over the end one.
    fn inset_position(
        &self,
        block: NodeId,
        child: NodeId,
        direction: Direction,
        axis: FlexDirection,
        block_size: f32,
    ) -> Option<f32> {
        let (container, node) = (&self.tree[block], &self.tree[child]);
        let (start, end) = (axis.inline_start(direction), axis.inline_end(direction));
        let from_edge = |edge: PhysicalEdge| {
            node.style.inset_at(edge, direction, block_size)
                + container.style.border_at(edge, direction)
                + node.style.margin_at(edge, direction, block_size)
        };
        let position = if node.style.has_inset(start, direction) {
            from_edge(start)
        } else if node.style.has_inset(end, direction) {
            let dimension = axis.dimension();
            container.layout.measured(dimension)
                - node.layout.measured(dimension)
                - container.style.border_at(end, direction)
                - node.style.margin_at(end, direction, block_size)
                - node.style.inset_at(end, direction, block_size)
        } else {
            return None;
        };
        Some(if start == axis.flex_start() {
            position
        } else {
            self.opposite_position(position, axis, block, child)
        })
    }

    /// Position from the parent's alignment when there are no insets.
    fn placed_position(
        &self,
        parent: NodeId,
        child: NodeId,
        direction: Direction,
        axis: FlexDirection,
        block_width: f32,
        placement: Placement,
    ) -> f32 {
        let (container, node) = (&self.tree[parent].layout, &self.tree[child]);
        let margin = |edge: PhysicalEdge| node.style.margin_at(edge, direction, block_width);
        let ignores_padding =
            self.config.errata.contains(Errata::ABSOLUTE_POSITION_WITHOUT_INSETS_EXCLUDES_PADDING);
        let padding = |edge: PhysicalEdge| if ignores_padding { 0.0 } else { container.padding(edge) };
        let (start, end) = (axis.flex_start(), axis.flex_end());
        match placement {
            Placement::Start => margin(start) + container.border(start) + padding(start),
            Placement::End => {
                let position = container.border(end) + margin(end) + padding(end);
                self.opposite_position(position, axis, parent, child)
            }
            Placement::Center => {
                let dimension = axis.dimension();
                let content = container.measured(dimension)
                    - container.border(start)
                    - container.border(end)
                    - padding(start)
                    - padding(end);
                let outer = node.layout.measured(dimension) + node.style.margin_along(axis, block_width);
                (content - outer) / 2.0 + container.border(start) + margin(start) + padding(start)
            }
        }
    }
}
