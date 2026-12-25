//! Lays out the children of a flex container.

use std::ops::Range;

use super::absolute::ContainingBlock;
use super::{Constraints, Engine, SizingMode};
use crate::config::Errata;
use crate::style::{
    Align, Dimension, Direction, FlexDirection, Justify, Length, Overflow, PositionType, Wrap, inexact_eq,
};
use crate::tree::NodeId;

/// Everything about a container that stays the same while its children are laid out.
#[derive(Clone, Copy)]
struct Flex {
    id: NodeId,
    direction: Direction,
    main: FlexDirection,
    cross: FlexDirection,
    wraps: bool,
    /// Size of the container's owner.
    owner: [f32; 2],
    /// Content box of the container, NaN where it is unknown.
    inner: [f32; 2],
    main_mode: SizingMode,
    cross_mode: SizingMode,
    /// The children don't fit on one line.
    overflows: bool,
    performs_layout: bool,
    /// Children are aligned with the baselines of their text.
    uses_baseline: bool,
    /// Some children don't have the usual [`PositionType::Relative`].
    has_other_positions: bool,
    depth: u32,
}

/// A child that takes part in the flex layout, which hidden and absolute ones don't. What stays the same is
/// looked up only once.
#[derive(Clone, Copy)]
pub(crate) struct Item {
    id: NodeId,
    line: u32,
    align: Align,
    /// Stretches across the line, because neither its size nor its margins say otherwise.
    can_stretch: bool,
    has_cross_size: bool,
    /// Has a minimum or maximum size.
    has_limits: bool,
    grow: f32,
    shrink: f32,
    basis: f32,
    /// The flex basis within the minimum and maximum size.
    bounded_basis: f32,
    main_margin: f32,
    cross_margin: f32,
    main_insets: f32,
}

impl Flex {
    fn inner_cross(&self) -> f32 {
        self.inner[self.cross.dimension() as usize]
    }

    fn owner_main(&self) -> f32 {
        self.owner[self.main.dimension() as usize]
    }

    /// Put main and cross values into width and height order.
    fn physical<T>(&self, main: T, cross: T) -> [T; 2] {
        if self.main.is_row() { [main, cross] } else { [cross, main] }
    }

    /// The cross size is already known, so measuring can skip flexing the children.
    fn can_skip_flexing(&self) -> bool {
        !self.performs_layout && self.cross_mode == SizingMode::StretchFit
    }
}

struct Line {
    items: Range<usize>,
    /// Flex bases, margins and gaps.
    consumed: f32,
    auto_margins: usize,
    grow_factors: f32,
    shrink_factors: f32,
    free_space: f32,
    main_size: f32,
    cross_size: f32,
}

impl Engine<'_, '_> {
    pub(super) fn layout_flex(
        &mut self,
        id: NodeId,
        constraints: Constraints,
        direction: Direction,
        owner_direction: Direction,
        performs_layout: bool,
        depth: u32,
    ) {
        let Constraints { available, modes, owner } = constraints;
        let owner_width = owner[0];

        self.tree[id].layout.had_overflow = false;

        // 1. Values for the rest of the algorithm.
        let style = &self.tree[id].style;
        let main = style.flex_direction.resolve(direction);
        let cross = main.cross(direction);
        let overflow = style.overflow;
        let insets_main = style.padding_and_border_along(main, direction, owner_width);
        let insets_cross = style.padding_and_border_along(cross, direction, owner_width);
        let leading_cross = style.padding_and_border_at(cross.flex_start(), direction, owner_width);
        let insets = if main.is_row() { [insets_main, insets_cross] } else { [insets_cross, insets_main] };
        let (main_axis, cross_axis) = (main.dimension() as usize, cross.dimension() as usize);

        // 2. Available inner size.
        let inner = [Dimension::Width, Dimension::Height].map(|dimension| {
            let axis = dimension as usize;
            self.available_inner_size(id, direction, dimension, available[axis], insets[axis], owner)
        });
        let mut flex = Flex {
            id,
            direction,
            main,
            cross,
            wraps: style.flex_wrap != Wrap::NoWrap,
            owner,
            inner,
            main_mode: modes[main_axis],
            cross_mode: modes[cross_axis],
            overflows: false,
            performs_layout,
            uses_baseline: main.is_row() && style.align_items == Align::Baseline,
            has_other_positions: false,
            depth,
        };
        let mut inner_main = inner[main_axis];
        let inner_cross = inner[cross_axis];

        // 3. Flex basis of each child.
        let child_count = self.child_count(id);
        let mut start = self.items.len();
        let first = start;
        let mut total_basis = self.collect_items(&mut flex, modes);
        let end = self.items.len();
        let gap_main = self.tree[id].style.gap_along(main, inner_main);
        if child_count > 1 {
            total_basis += gap_main * (child_count - 1) as f32;
        }
        flex.overflows = flex.main_mode != SizingMode::MaxContent && total_basis > inner_main;
        if flex.wraps && flex.overflows && flex.main_mode == SizingMode::FitContent {
            flex.main_mode = SizingMode::StretchFit;
        }

        // 4. Collect children into lines and lay out each one.
        let cross_gap = self.tree[id].style.gap_along(cross, inner_cross);
        let mut line_count: u32 = 0;
        let mut total_cross: f32 = 0.0;
        let mut max_main: f32 = 0.0;
        // Without any items, there is still one line.
        while start < end || line_count == 0 {
            let mut line = self.collect_line(&flex, owner_direction, inner_main, start..end, line_count);
            start = line.items.end;

            // 5. Flexible lengths along the main axis.
            let mut is_sized_by_content = false;
            if flex.main_mode != SizingMode::StretchFit {
                let style = &self.tree[id].style;
                let dimension = main.dimension();
                let limit = |size: f32| size - insets[main_axis];
                let min = limit(style.min_size(dimension, direction, owner[main_axis], owner_width));
                let max = limit(style.max_size(dimension, direction, owner[main_axis], owner_width));
                if line.consumed < min {
                    inner_main = min;
                } else if line.consumed > max {
                    inner_main = max;
                } else {
                    let stretches = self.config.errata.contains(Errata::STRETCH_FLEX_BASIS);
                    // Without anything to flex, the space used is all the space needed.
                    if !stretches && (line.grow_factors == 0.0 || self.flex_grow(id) == 0.0) {
                        inner_main = line.consumed;
                    }
                    is_sized_by_content = !stretches;
                }
            }
            if !is_sized_by_content && !inner_main.is_nan() {
                line.free_space = inner_main - line.consumed;
            } else if line.consumed < 0.0 {
                line.free_space = -line.consumed;
            }
            if !flex.can_skip_flexing() {
                self.resolve_flexible_lengths(&flex, &mut line, inner_main);
            }

            if line.free_space < 0.0 {
                self.tree[id].layout.had_overflow = true;
            }

            // 6. Main axis justification and cross size of the line.
            self.justify_main_axis(&flex, &mut line, inner_main);

            let bound_cross = |engine: &Self, size: f32| {
                engine.bound_axis(id, cross, direction, size + insets_cross, owner[cross_axis], owner_width)
                    - insets_cross
            };
            let container_cross = if flex.cross_mode == SizingMode::StretchFit {
                inner_cross
            } else {
                bound_cross(self, line.cross_size)
            };
            if !flex.wraps {
                if flex.cross_mode == SizingMode::StretchFit {
                    line.cross_size = inner_cross;
                }
                line.cross_size = bound_cross(self, line.cross_size);
            }

            // 7. Cross axis alignment.
            if performs_layout {
                for index in line.items.clone() {
                    let item = self.items[index];
                    let offset =
                        self.align_child(&flex, &line, &item, inner_main, container_cross) + leading_cross;
                    let layout = &mut self.tree[item.id].layout;
                    let position = layout.position(cross.flex_start()) + total_cross + offset;
                    layout.set_position(cross.flex_start(), position);
                }
            }

            total_cross += line.cross_size + if line_count > 0 { cross_gap } else { 0.0 };
            max_main = max_main.max(line.main_size);
            line_count += 1;
        }

        // 8. Alignment of the lines.
        if performs_layout && (flex.wraps || flex.uses_baseline) {
            let unclamped = if flex.cross_mode == SizingMode::StretchFit {
                inner_cross + insets_cross
            } else if self.has_definite_length(id, cross.dimension(), owner[cross_axis]) {
                self.resolved_dimension(id, direction, cross.dimension(), owner[cross_axis], owner_width)
            } else {
                total_cross + insets_cross
            };
            let content_cross =
                self.bound_axis(id, cross, direction, unclamped, owner[1], owner_width) - insets_cross;
            let free_space = content_cross - total_cross;
            self.align_lines(&flex, first..end, line_count, leading_cross, free_space, cross_gap);
        }

        // 9. Final size of the container.
        self.set_measured(id, direction, available, owner);
        let sizes = [
            (main, flex.main_mode, max_main, insets_main, inner_main),
            (cross, flex.cross_mode, total_cross + insets_cross, insets_cross, inner_cross),
        ];
        for (axis, mode, content, insets, inner) in sizes {
            let owner_size = owner[axis.dimension() as usize];
            let size = match mode {
                SizingMode::StretchFit => continue,
                SizingMode::FitContent if overflow == Overflow::Scroll => {
                    let bound = self.bound_to_limits(id, axis, direction, content, owner_size, owner_width);
                    (inner + insets).min(bound).max(insets)
                }
                _ => self.bound_axis(id, axis, direction, content, owner_size, owner_width),
            };
            self.tree[id].layout.measured[axis.dimension() as usize] = size;
        }

        if performs_layout {
            self.finish_positions(&flex, first..end);
        }
        self.items.truncate(first);
    }

    fn available_inner_size(
        &self,
        id: NodeId,
        direction: Direction,
        dimension: Dimension,
        available: f32,
        insets: f32,
        owner: [f32; 2],
    ) -> f32 {
        let size = available - insets;
        if size.is_nan() {
            return size;
        }
        let style = &self.tree[id].style;
        let owner_size = owner[dimension as usize];
        let min = style.min_size(dimension, direction, owner_size, owner[0]);
        let max = style.max_size(dimension, direction, owner_size, owner[0]);
        let min = if min.is_nan() { 0.0 } else { min - insets };
        let max = if max.is_nan() { f32::MAX } else { max - insets };
        size.min(max).max(min)
    }

    /// The only flexible child, if it can both grow and shrink. It fills the space, so it needn't be measured.
    fn single_flexible_child(&self, id: NodeId) -> Option<NodeId> {
        let mut single = None;
        for &child in self.tree[id].layout_children() {
            let style = &self.tree[child].style;
            if style.is_absolute() {
                continue;
            }
            let (grow, shrink) = (style.grow_factor(), style.shrink_factor(self.config.use_web_defaults));
            if grow != 0.0 || shrink != 0.0 {
                if single.is_some() || inexact_eq(grow, 0.0) || inexact_eq(shrink, 0.0) {
                    return None;
                }
                single = Some(child);
            }
        }
        single
    }

    /// Find the children that take part, with their flex bases. Returns the sum of the bases and margins.
    fn collect_items(&mut self, flex: &mut Flex, modes: [SizingMode; 2]) -> f32 {
        let single =
            if flex.main_mode == SizingMode::StretchFit { self.single_flexible_child(flex.id) } else { None };
        let container = &self.tree[flex.id].style;
        let (align_items, container_is_row) = (container.align_items, container.flex_direction.is_row());

        let mut total = 0.0;
        for index in 0..self.child_count(flex.id) {
            let child = self.child(flex.id, index);
            let node = &mut self.tree[child];
            node.process_dimensions();
            let style = &node.style;
            let (is_absolute, is_hidden) = (style.is_absolute(), style.is_hidden());
            flex.uses_baseline |= container_is_row && !is_absolute && style.align_self == Align::Baseline;
            if is_hidden {
                self.zero_out(child);
                self.tree[child].is_dirty = false;
                continue;
            }
            flex.has_other_positions |= style.position_type != PositionType::Relative;
            if flex.performs_layout {
                let direction = style.resolve_direction(flex.direction);
                node.set_initial_position(direction, flex.inner[0], flex.inner[1]);
            }
            if is_absolute {
                continue;
            }

            let style = &node.style;
            let align = style.alignment_in(align_items, container_is_row);
            let is_auto = |edge| style.has_auto_margin(edge, flex.direction);
            let (inner_width, cross_dimension) = (flex.inner[0], flex.cross.dimension());
            let mut item = Item {
                id: child,
                line: 0,
                align,
                can_stretch: align == Align::Stretch
                    && !is_auto(flex.cross.flex_start())
                    && !is_auto(flex.cross.flex_end()),
                has_cross_size: node.size(cross_dimension).resolve(flex.inner_cross()) >= 0.0,
                has_limits: style.has_limits(Dimension::Width) || style.has_limits(Dimension::Height),
                grow: style.grow_factor(),
                shrink: style.shrink_factor(self.config.use_web_defaults),
                basis: 0.0,
                bounded_basis: 0.0,
                main_margin: style.margin_along(flex.main, inner_width),
                cross_margin: style.margin_along(flex.cross, inner_width),
                main_insets: style.padding_and_border_along(flex.main, flex.direction, inner_width),
            };
            if single == Some(child) {
                node.layout.computed_flex_basis = 0.0;
                node.layout.flex_basis_generation = self.generation;
            } else {
                self.compute_flex_basis(flex, &item, modes);
                item.basis = self.tree.layout(child).computed_flex_basis;
            }
            item.bounded_basis = if item.has_limits {
                let owner = [flex.owner_main(), flex.owner[0]];
                self.bound_to_limits(child, flex.main, flex.direction, item.basis, owner[0], owner[1])
            } else {
                item.basis
            };
            total += item.basis + item.main_margin;
            self.items.push(item);
        }
        total
    }

    fn compute_flex_basis(&mut self, flex: &Flex, item: &Item, modes: [SizingMode; 2]) {
        let (child, insets, direction) = (item.id, item.main_insets, flex.direction);
        // The container's content box is what the child's percentages refer to.
        let owner = flex.inner;
        let is_row = flex.main.is_row();
        let main_size = owner[flex.main.dimension() as usize];
        let last_generation =
            std::mem::replace(&mut self.tree[child].layout.flex_basis_generation, self.generation);
        let is_outdated = self.config.web_flex_basis && last_generation != self.generation;

        let basis = self.resolve_flex_basis(child, direction, flex.main, main_size, owner[0]);
        let has_width = self.has_definite_length(child, Dimension::Width, owner[0]);
        let has_height = self.has_definite_length(child, Dimension::Height, owner[1]);
        if !basis.is_nan() && !main_size.is_nan() {
            let layout = &mut self.tree[child].layout;
            if layout.computed_flex_basis.is_nan() || is_outdated {
                layout.computed_flex_basis = basis.max(insets);
            }
            return;
        }
        if if is_row { has_width } else { has_height } {
            let size = self.resolved_dimension(child, direction, flex.main.dimension(), main_size, owner[0]);
            self.tree[child].layout.computed_flex_basis = size.max(insets);
            return;
        }

        // Measure the child to find its hypothetical main size.
        let margins = flex.physical(item.main_margin, item.cross_margin);
        let aspect_ratio = self.tree[child].style.aspect_ratio;
        let mut size = [f32::NAN; 2];
        let mut child_modes = [SizingMode::MaxContent; 2];
        for (axis, dimension, is_definite) in
            [(0, Dimension::Width, has_width), (1, Dimension::Height, has_height)]
        {
            if is_definite {
                size[axis] = self.resolved_dimension(child, direction, dimension, owner[axis], owner[0])
                    + margins[axis];
                child_modes[axis] = SizingMode::StretchFit;
            }
        }

        // Only the scrolling axis lets content be larger than the container.
        let scrolls = self.tree[flex.id].style.overflow == Overflow::Scroll;
        for (axis, limited) in [(0, !scrolls || !is_row), (1, !scrolls || is_row)] {
            if limited && size[axis].is_nan() && !owner[axis].is_nan() {
                size[axis] = owner[axis];
                child_modes[axis] = SizingMode::FitContent;
            }
        }

        if let Some(ratio) = aspect_ratio {
            if !is_row && child_modes[0] == SizingMode::StretchFit {
                size[1] = margins[1] + (size[0] - margins[0]) / ratio;
                child_modes[1] = SizingMode::StretchFit;
            } else if is_row && child_modes[1] == SizingMode::StretchFit {
                size[0] = margins[0] + (size[1] - margins[1]) * ratio;
                child_modes[0] = SizingMode::StretchFit;
            }
        }

        // Stretched children are measured with the exact cross size.
        let stretches = item.align == Align::Stretch;
        let is_exact = |axis: usize| !owner[axis].is_nan() && modes[axis] == SizingMode::StretchFit;
        if !is_row && !has_width && is_exact(0) && stretches && child_modes[0] != SizingMode::StretchFit {
            size[0] = owner[0];
            child_modes[0] = SizingMode::StretchFit;
            if let Some(ratio) = aspect_ratio {
                size[1] = (size[0] - margins[0]) / ratio;
                child_modes[1] = SizingMode::StretchFit;
            }
        }
        if is_row && !has_height && is_exact(1) && stretches && child_modes[1] != SizingMode::StretchFit {
            size[1] = owner[1];
            child_modes[1] = SizingMode::StretchFit;
            if let Some(ratio) = aspect_ratio {
                size[0] = (size[1] - margins[1]) * ratio;
                child_modes[0] = SizingMode::StretchFit;
            }
        }

        for axis in [FlexDirection::Row, FlexDirection::Column] {
            let index = axis.dimension() as usize;
            let (mode, limited) = self.limit_to_max(
                item,
                direction,
                axis,
                [owner[index], owner[0]],
                child_modes[index],
                size[index],
            );
            (child_modes[index], size[index]) = (mode, limited);
        }

        let constraints = Constraints { available: size, modes: child_modes, owner };
        self.layout_node(child, constraints, direction, false, flex.depth);
        let layout = &mut self.tree[child].layout;
        layout.computed_flex_basis = layout.measured(flex.main.dimension()).max(insets);
    }

    /// Apply a maximum size, given the owner's size along the axis and its width.
    fn limit_to_max(
        &self,
        item: &Item,
        direction: Direction,
        axis: FlexDirection,
        [owner_size, owner_width]: [f32; 2],
        mode: SizingMode,
        size: f32,
    ) -> (SizingMode, f32) {
        if !item.has_limits {
            return (mode, size);
        }
        let style = &self.tree[item.id].style;
        let max = style.max_size(axis.dimension(), direction, owner_size, owner_width)
            + style.margin_along(axis, owner_width);
        match mode {
            _ if max.is_nan() => (mode, size),
            SizingMode::MaxContent => (SizingMode::FitContent, max),
            _ => (mode, if size < max { size } else { max }),
        }
    }

    /// Take items until the line is full.
    fn collect_line(
        &mut self,
        flex: &Flex,
        owner_direction: Direction,
        inner_main: f32,
        items: Range<usize>,
        line_index: u32,
    ) -> Line {
        let gap = self.tree[flex.id].style.gap_along(flex.main, inner_main);
        let mut line = Line {
            items: items.start..items.start,
            consumed: 0.0,
            auto_margins: 0,
            grow_factors: 0.0,
            shrink_factors: 0.0,
            free_space: 0.0,
            main_size: 0.0,
            cross_size: 0.0,
        };
        for index in items {
            let item = &mut self.items[index];
            item.line = line_index;
            let node = &mut self.tree[item.id];
            node.line_index = line_index;
            // Like Yoga, this counts the margins of the item that starts the next line too.
            line.auto_margins += [flex.main.flex_start(), flex.main.flex_end()]
                .iter()
                .filter(|&&edge| node.style.has_auto_margin(edge, owner_direction))
                .count();

            let leading_gap = if line.items.is_empty() { 0.0 } else { gap };
            let end = line.consumed + item.bounded_basis + item.main_margin + leading_gap;
            if flex.wraps && !line.items.is_empty() && end > inner_main {
                break;
            }
            line.consumed += item.bounded_basis + item.main_margin + leading_gap;
            if item.grow != 0.0 || item.shrink != 0.0 {
                line.grow_factors += item.grow;
                // Unlike growing, shrinking is relative to the item's size.
                line.shrink_factors += -item.shrink * item.basis;
            }
            line.items.end = index + 1;
        }

        for factors in [&mut line.grow_factors, &mut line.shrink_factors] {
            if *factors > 0.0 && *factors < 1.0 {
                *factors = 1.0;
            }
        }
        line
    }

    /// Distribute the free space in two passes. The first one finds items that hit their minimum or maximum
    /// size and takes them out of the calculation, the second one sizes all items.
    fn resolve_flexible_lengths(&mut self, flex: &Flex, line: &mut Line, inner_main: f32) {
        let free_space = line.free_space;
        self.freeze_limited_items(flex, line, inner_main);
        let distributed = self.size_items(flex, line, inner_main);
        line.free_space = free_space - distributed;
    }

    /// Apply the minimum and maximum size to a size along the main axis.
    fn bound_main(&self, flex: &Flex, item: &Item, size: f32, inner_main: f32) -> f32 {
        let bounded = if item.has_limits {
            self.bound_to_limits(item.id, flex.main, flex.direction, size, inner_main, flex.inner[0])
        } else {
            size
        };
        bounded.max(item.main_insets)
    }

    fn freeze_limited_items(&self, flex: &Flex, line: &mut Line, inner_main: f32) {
        let mut frozen_space = 0.0;
        for item in &self.items[line.items.clone()] {
            let basis = item.bounded_basis;
            let is_limited = |size: f32, bounded: f32| !size.is_nan() && !bounded.is_nan() && size != bounded;
            if line.free_space < 0.0 {
                let factor = -item.shrink * basis;
                if !factor.is_nan() && factor != 0.0 {
                    let size = basis + line.free_space / line.shrink_factors * factor;
                    let bounded = self.bound_main(flex, item, size, inner_main);
                    if is_limited(size, bounded) {
                        frozen_space += bounded - basis;
                        line.shrink_factors -= -item.shrink * item.basis;
                    }
                }
            } else if line.free_space > 0.0 {
                let factor = item.grow;
                if !factor.is_nan() && factor != 0.0 {
                    let size = basis + line.free_space / line.grow_factors * factor;
                    let bounded = self.bound_main(flex, item, size, inner_main);
                    if is_limited(size, bounded) {
                        frozen_space += bounded - basis;
                        line.grow_factors -= factor;
                    }
                }
            }
        }
        line.free_space -= frozen_space;
    }

    /// Returns how much free space the items took up.
    fn size_items(&mut self, flex: &Flex, line: &Line, inner_main: f32) -> f32 {
        let mut distributed = 0.0;
        for index in line.items.clone() {
            let item = self.items[index];
            let basis = item.bounded_basis;
            let mut main_size = basis;
            if line.free_space < 0.0 {
                let factor = -item.shrink * basis;
                if factor != 0.0 {
                    let size = if line.shrink_factors == 0.0 {
                        basis + factor
                    } else {
                        basis + (line.free_space / line.shrink_factors) * factor
                    };
                    main_size = self.bound_main(flex, &item, size, inner_main);
                }
            } else if line.free_space > 0.0 {
                let factor = item.grow;
                if !factor.is_nan() && factor != 0.0 {
                    let size = basis + line.free_space / line.grow_factors * factor;
                    main_size = self.bound_main(flex, &item, size, inner_main);
                }
            }
            distributed += main_size - basis;
            self.size_child(flex, &item, main_size, inner_main);
        }
        distributed
    }

    fn size_child(&mut self, flex: &Flex, item: &Item, main_size: f32, inner_main: f32) {
        let &Item { id: child, main_margin, cross_margin, has_cross_size, can_stretch, .. } = item;
        let direction = flex.direction;
        let inner_width = flex.inner[0];
        let inner_cross = flex.inner_cross();
        let node = &self.tree[child];
        let cross_dimension = flex.cross.dimension();

        let main_size = main_size + main_margin;
        let (cross_size, cross_mode) = if let Some(ratio) = node.style.aspect_ratio {
            let content = main_size - main_margin;
            let cross = if flex.main.is_row() { content / ratio } else { content * ratio };
            (cross + cross_margin, SizingMode::StretchFit)
        } else if !inner_cross.is_nan()
            && !has_cross_size
            && flex.cross_mode == SizingMode::StretchFit
            && !(flex.wraps && flex.overflows)
            && can_stretch
        {
            (inner_cross, SizingMode::StretchFit)
        } else if !has_cross_size {
            let mode = if inner_cross.is_nan() { SizingMode::MaxContent } else { SizingMode::FitContent };
            (inner_cross, mode)
        } else {
            let size = self.resolved_dimension(child, direction, cross_dimension, inner_cross, inner_width)
                + cross_margin;
            let is_loose_percentage = matches!(node.size(cross_dimension), Length::Percent(_))
                && flex.cross_mode != SizingMode::StretchFit;
            let is_exact = !size.is_nan() && !is_loose_percentage;
            (size, if is_exact { SizingMode::StretchFit } else { SizingMode::MaxContent })
        };

        let (main_mode, main_size) = self.limit_to_max(
            item,
            direction,
            flex.main,
            [inner_main, inner_width],
            SizingMode::StretchFit,
            main_size,
        );
        let (cross_mode, cross_size) = self.limit_to_max(
            item,
            direction,
            flex.cross,
            [inner_cross, inner_width],
            cross_mode,
            cross_size,
        );
        let constraints = Constraints {
            available: flex.physical(main_size, cross_size),
            modes: flex.physical(main_mode, cross_mode),
            owner: flex.inner,
        };
        // Stretched children are laid out later, once the size of the line is known.
        let performs_layout = flex.performs_layout && (has_cross_size || !can_stretch);
        self.layout_node(child, constraints, direction, performs_layout, flex.depth);
        if self.tree.layout(child).had_overflow {
            self.tree[flex.id].layout.had_overflow = true;
        }
    }

    fn justify_main_axis(&mut self, flex: &Flex, line: &mut Line, inner_main: f32) {
        let Flex { id, direction, main, cross, owner, .. } = *flex;
        let inner_width = flex.inner[0];
        let style = &self.tree[id].style;
        let leading = style.padding_and_border_at(main.flex_start(), direction, owner[0]);
        let trailing = style.padding_and_border_at(main.flex_end(), direction, owner[0]);
        let gap = style.gap_along(main, inner_main);

        // Content decides the size, so there is only free space up to the minimum size.
        if flex.main_mode == SizingMode::FitContent && line.free_space > 0.0 {
            let min = style.min_size(main.dimension(), direction, flex.owner_main(), owner[0]);
            line.free_space = if min.is_nan() {
                0.0
            } else {
                let min_inner = min - leading - trailing;
                let occupied = inner_main - line.free_space;
                (min_inner - occupied).max(0.0)
            };
        }

        let count = line.items.len() as f32;
        // Overflowing content starts at the edge instead of spreading beyond it.
        let justify = match style.justify_content {
            justify if line.free_space >= 0.0 => justify,
            Justify::SpaceBetween | Justify::SpaceAround | Justify::SpaceEvenly => Justify::FlexStart,
            justify => justify,
        };
        let (mut before, mut between) = (0.0, gap);
        if line.auto_margins == 0 {
            match justify {
                Justify::FlexStart => {}
                Justify::Center => before = line.free_space / 2.0,
                Justify::FlexEnd => before = line.free_space,
                Justify::SpaceBetween => {
                    if line.items.len() > 1 {
                        between += line.free_space / (count - 1.0);
                    }
                }
                Justify::SpaceEvenly => {
                    before = line.free_space / (count + 1.0);
                    between += before;
                }
                Justify::SpaceAround => {
                    before = 0.5 * line.free_space / count;
                    between += before * 2.0;
                }
            }
        }

        line.main_size = leading + before;
        line.cross_size = 0.0;
        let auto_margin =
            if line.free_space > 0.0 { line.free_space / line.auto_margins as f32 } else { 0.0 };
        let (mut max_ascent, mut max_descent) = (0.0_f32, 0.0_f32);
        for index in line.items.clone() {
            let item = self.items[index];
            let node = &mut self.tree[item.id];
            if node.style.has_auto_margin(main.flex_start(), direction) {
                line.main_size += auto_margin;
            }
            if flex.performs_layout {
                let position = node.layout.position(main.flex_start()) + line.main_size;
                node.layout.set_position(main.flex_start(), position);
            }
            if index + 1 != line.items.end {
                line.main_size += between;
            }
            if node.style.has_auto_margin(main.flex_end(), direction) {
                line.main_size += auto_margin;
            }

            if flex.can_skip_flexing() {
                // The children weren't measured, but the flex basis is known.
                line.main_size += item.main_margin + item.basis;
                line.cross_size = flex.inner_cross();
                continue;
            }
            let measured = node.layout.measured;
            line.main_size += measured[main.dimension() as usize] + item.main_margin;
            if flex.uses_baseline {
                let (ascent, descent) = self.ascent_and_descent(item.id, direction, inner_width);
                max_ascent = max_ascent.max(ascent);
                max_descent = max_descent.max(descent);
            } else {
                let outer = measured[cross.dimension() as usize] + item.cross_margin;
                line.cross_size = line.cross_size.max(outer);
            }
        }
        line.main_size += trailing;
        if flex.uses_baseline {
            line.cross_size = max_ascent + max_descent;
        }
    }

    fn ascent_and_descent(&mut self, child: NodeId, direction: Direction, width: f32) -> (f32, f32) {
        let column = FlexDirection::Column;
        let baseline = self.baseline(child);
        let node = &self.tree[child];
        let ascent = baseline + node.style.margin_at(column.flex_start(), direction, width);
        let height = node.layout.measured(Dimension::Height) + node.style.margin_along(column, width);
        (ascent, height - ascent)
    }

    /// Stretch a child or find its offset across the line.
    fn align_child(
        &mut self,
        flex: &Flex,
        line: &Line,
        item: &Item,
        inner_main: f32,
        container_cross: f32,
    ) -> f32 {
        let Flex { direction, cross, .. } = *flex;
        if item.can_stretch {
            if !item.has_cross_size {
                self.stretch_child(flex, line, item, inner_main);
            }
            return 0.0;
        }

        let node = &self.tree[item.id];
        let remaining = container_cross - (node.layout.measured(cross.dimension()) + item.cross_margin);
        let is_auto = |edge| node.style.has_auto_margin(edge, direction);
        match (is_auto(cross.flex_start()), is_auto(cross.flex_end())) {
            (true, true) => (remaining / 2.0).max(0.0),
            (false, true) => 0.0,
            (true, false) => remaining.max(0.0),
            (false, false) => match item.align {
                Align::FlexStart => 0.0,
                Align::Center => remaining / 2.0,
                // Baseline alignment positions its children when aligning the lines.
                _ => remaining,
            },
        }
    }

    fn stretch_child(&mut self, flex: &Flex, line: &Line, item: &Item, inner_main: f32) {
        let child = item.id;
        let Flex { direction, main, cross, .. } = *flex;
        let inner_width = flex.inner[0];
        let node = &self.tree[child];
        let main_size = node.layout.measured(main.dimension());
        let cross_size = match node.style.aspect_ratio {
            Some(ratio) => {
                item.cross_margin + if main.is_row() { main_size / ratio } else { main_size * ratio }
            }
            None => line.cross_size,
        };
        let main_size = main_size + item.main_margin;

        let exact = SizingMode::StretchFit;
        let (_, main_size) =
            self.limit_to_max(item, direction, main, [inner_main, inner_width], exact, main_size);
        let (_, cross_size) =
            self.limit_to_max(item, direction, cross, [flex.inner_cross(), inner_width], exact, cross_size);

        let grows_across = !flex.wraps || self.tree[flex.id].style.align_content == Align::Stretch;
        let mode = |size: f32, is_exact: bool| {
            if size.is_nan() || !is_exact { SizingMode::MaxContent } else { SizingMode::StretchFit }
        };
        let constraints = Constraints {
            available: flex.physical(main_size, cross_size),
            modes: flex.physical(mode(main_size, true), mode(cross_size, grows_across)),
            owner: flex.inner,
        };
        self.layout_node(child, constraints, direction, true, flex.depth);
    }

    /// Distribute the space around lines and align items within the final line sizes.
    fn align_lines(
        &mut self,
        flex: &Flex,
        items: Range<usize>,
        line_count: u32,
        leading: f32,
        free_space: f32,
        cross_gap: f32,
    ) {
        let Flex { id, cross, .. } = *flex;
        let count = line_count as f32;
        let align = match self.tree[id].style.align_content {
            align if free_space >= 0.0 => align,
            Align::SpaceBetween | Align::Stretch | Align::SpaceAround | Align::SpaceEvenly => {
                Align::FlexStart
            }
            align => align,
        };
        let (mut position, mut between, mut extra) = (leading, 0.0, 0.0);
        match align {
            Align::FlexEnd => position += free_space,
            Align::Center => position += free_space / 2.0,
            Align::Stretch => extra = free_space / count,
            Align::SpaceAround => {
                position += free_space / (2.0 * count);
                between = free_space / count;
            }
            Align::SpaceEvenly => {
                position += free_space / (count + 1.0);
                between = free_space / (count + 1.0);
            }
            Align::SpaceBetween => {
                if line_count > 1 {
                    between = free_space / (count - 1.0);
                }
            }
            Align::Auto | Align::FlexStart | Align::Baseline => {}
        }

        let inner_width = flex.inner[0];
        let mut start = items.start;
        for line_index in 0..line_count {
            let mut end = start;
            let (mut height, mut max_ascent, mut max_descent) = (0.0_f32, 0.0_f32, 0.0_f32);
            while end < items.end && self.items[end].line == line_index {
                let item = self.items[end];
                let measured = self.tree.layout(item.id).measured(cross.dimension());
                if measured >= 0.0 {
                    height = height.max(measured + item.cross_margin);
                }
                if item.align == Align::Baseline {
                    let (ascent, descent) = self.ascent_and_descent(item.id, flex.direction, inner_width);
                    max_ascent = max_ascent.max(ascent);
                    max_descent = max_descent.max(descent);
                    height = height.max(max_ascent + max_descent);
                }
                end += 1;
            }
            position += if line_index > 0 { cross_gap } else { 0.0 };
            height += extra;

            for index in start..end {
                let item = self.items[index];
                self.align_in_line(flex, &item, position, height, between, max_ascent);
            }
            position = position + between + height;
            start = end;
        }
    }

    fn align_in_line(
        &mut self,
        flex: &Flex,
        item: &Item,
        line_position: f32,
        line_height: f32,
        between: f32,
        max_ascent: f32,
    ) {
        let Flex { direction, main, cross, .. } = *flex;
        let &Item { id: child, align, .. } = item;
        let inner_width = flex.inner[0];
        let (start, end) = (cross.flex_start(), cross.flex_end());
        let baseline = if align == Align::Baseline { self.baseline(child) } else { 0.0 };
        let node = &self.tree[child];
        let size = node.layout.measured(cross.dimension());
        let (edge, position) = match align {
            Align::FlexStart => (start, line_position + node.style.inset_at(start, direction, inner_width)),
            Align::FlexEnd => (
                start,
                line_position + line_height - node.style.margin_at(end, direction, inner_width) - size,
            ),
            Align::Center => (start, line_position + (line_height - size) / 2.0),
            Align::Stretch => (start, line_position + node.style.margin_at(start, direction, inner_width)),
            Align::Baseline => {
                let top = FlexDirection::Column.flex_start();
                let inset = node.style.inset_at(top, direction, flex.inner_cross());
                (top, line_position + max_ascent - baseline + inset)
            }
            Align::Auto | Align::SpaceBetween | Align::SpaceAround | Align::SpaceEvenly => return,
        };
        self.tree[child].layout.set_position(edge, position);

        // Children were only stretched to the container so far, not to their line.
        if align == Align::Stretch && !item.has_cross_size {
            let measured = self.tree.layout(child).measured;
            let line_size = between + line_height;
            let available = if main.is_row() {
                [measured[0] + item.main_margin, line_size]
            } else {
                [line_size, measured[1] + item.cross_margin]
            };
            if !(inexact_eq(available[0], measured[0]) && inexact_eq(available[1], measured[1])) {
                let constraints =
                    Constraints { available, modes: [SizingMode::StretchFit; 2], owner: flex.inner };
                self.layout_node(child, constraints, direction, true, flex.depth);
            }
        }
    }

    /// Reverse wrapped lines, set trailing positions and lay out absolute children.
    fn finish_positions(&mut self, flex: &Flex, items: Range<usize>) {
        let Flex { id, main, cross, .. } = *flex;
        if self.tree[id].style.flex_wrap == Wrap::WrapReverse {
            for index in 0..self.child_count(id) {
                let child = self.child(id, index);
                if !self.tree[child].style.is_absolute() {
                    // Yoga subtracts in another order here than elsewhere, which matters without rounding.
                    let size = self.tree.layout(id).measured(cross.dimension());
                    let layout = &mut self.tree[child].layout;
                    let start = layout.position(cross.flex_start());
                    layout
                        .set_position(cross.flex_start(), size - start - layout.measured(cross.dimension()));
                }
            }
        }

        for axis in [main, cross] {
            if axis.is_reverse() {
                for index in items.clone() {
                    self.set_trailing_position(id, self.items[index].id, axis);
                }
            }
        }

        // Static nodes leave their absolute descendants to a containing block further up.
        let node = &self.tree[id];
        let forms_block =
            node.style.position_type != PositionType::Static || node.always_forms_containing_block;
        if flex.has_other_positions && (forms_block || flex.depth == 1) {
            let width_mode = if main.is_row() { flex.main_mode } else { flex.cross_mode };
            let block = ContainingBlock { node: id, width_mode, inner: flex.inner };
            self.layout_absolute_descendants(block, id, flex.direction, flex.depth, 0.0, 0.0);
        }
    }
}
