//! Lays out the children of a flex container.

use std::ops::Range;

use super::absolute::ContainingBlock;
use super::{Constraints, Engine, SizingMode};
use crate::config::Errata;
use crate::style::{
    Align, Dimension, Direction, FlexDirection, Justify, Overflow, PositionType, Wrap, inexact_eq,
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
    depth: u32,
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
    /// Children on this line, including hidden and absolute ones that don't take part.
    children: Range<usize>,
    count: usize,
    last: Option<NodeId>,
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
            depth,
        };
        let mut inner_main = inner[main_axis];
        let inner_cross = inner[cross_axis];

        // 3. Flex basis of each child.
        let child_count = self.child_count(id);
        let mut total_basis = self.compute_flex_bases(&flex, modes);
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
        let mut line_count = 0;
        let mut total_cross: f32 = 0.0;
        let mut max_main: f32 = 0.0;
        let mut start = 0;
        while start < child_count {
            let mut line = self.collect_line(&flex, owner_direction, inner_main, start, line_count);
            start = line.children.end;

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
                for index in line.children.clone() {
                    let child = self.child(id, index);
                    if self.is_in_flow(child) {
                        let offset = self.align_child(&flex, &line, child, inner_main, container_cross)
                            + leading_cross;
                        let layout = &mut self.tree[child].layout;
                        let position = layout.position(cross.flex_start()) + total_cross + offset;
                        layout.set_position(cross.flex_start(), position);
                    }
                }
            }

            total_cross += line.cross_size + if line_count > 0 { cross_gap } else { 0.0 };
            max_main = max_main.max(line.main_size);
            line_count += 1;
        }

        // 8. Alignment of the lines.
        if performs_layout && (flex.wraps || self.uses_baseline(id)) {
            let unclamped = if flex.cross_mode == SizingMode::StretchFit {
                inner_cross + insets_cross
            } else if self.has_definite_length(id, cross.dimension(), owner[cross_axis]) {
                self.resolved_dimension(id, direction, cross.dimension(), owner[cross_axis], owner_width)
            } else {
                total_cross + insets_cross
            };
            let content_cross =
                self.bound_axis(id, cross, direction, unclamped, owner[1], owner_width) - insets_cross;
            self.align_lines(&flex, line_count, leading_cross, content_cross - total_cross, cross_gap);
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
            self.finish_positions(&flex);
        }
    }

    /// Takes part in the flex layout: neither hidden nor absolute.
    fn is_in_flow(&self, id: NodeId) -> bool {
        let style = &self.tree[id].style;
        !style.is_hidden() && !style.is_absolute()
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

    /// Returns the sum of all flex bases and margins.
    fn compute_flex_bases(&mut self, flex: &Flex, modes: [SizingMode; 2]) -> f32 {
        let (child_count, generation) = (self.child_count(flex.id), self.generation);
        // A single child that can both grow and shrink fills the space, so it needn't be measured.
        let mut single = None;
        if flex.main_mode == SizingMode::StretchFit {
            for index in 0..child_count {
                let child = self.child(flex.id, index);
                if self.is_flexible(child) {
                    if single.is_some()
                        || inexact_eq(self.flex_grow(child), 0.0)
                        || inexact_eq(self.flex_shrink(child), 0.0)
                    {
                        single = None;
                        break;
                    }
                    single = Some(child);
                }
            }
        }

        let mut total = 0.0;
        for index in 0..child_count {
            let child = self.child(flex.id, index);
            self.process_dimensions(child);
            if self.tree[child].style.is_hidden() {
                self.zero_out(child);
                self.tree[child].is_dirty = false;
                continue;
            }
            if flex.performs_layout {
                let direction = self.resolve_direction(child, flex.direction);
                self.set_initial_position(child, direction, flex.inner[0], flex.inner[1]);
            }
            if self.tree[child].style.is_absolute() {
                continue;
            }
            if single == Some(child) {
                let layout = &mut self.tree[child].layout;
                layout.computed_flex_basis = 0.0;
                layout.flex_basis_generation = generation;
            } else {
                self.compute_flex_basis(flex, child, modes);
            }
            let node = &self.tree[child];
            total += node.layout.computed_flex_basis + node.style.margin_along(flex.main, flex.inner[0]);
        }
        total
    }

    fn compute_flex_basis(&mut self, flex: &Flex, child: NodeId, modes: [SizingMode; 2]) {
        let direction = flex.direction;
        // The container's content box is what the child's percentages refer to.
        let owner = flex.inner;
        let is_row = flex.main.is_row();
        let main_size = owner[flex.main.dimension() as usize];
        let insets = self.padding_and_border(child, flex.main, direction, owner[0]);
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
        let style = &self.tree[child].style;
        let margins = [
            style.margin_along(FlexDirection::Row, owner[0]),
            style.margin_along(FlexDirection::Column, owner[0]),
        ];
        let aspect_ratio = style.aspect_ratio;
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
        let stretches = self.child_alignment(flex.id, child) == Align::Stretch;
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
                child,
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
        id: NodeId,
        direction: Direction,
        axis: FlexDirection,
        [owner_size, owner_width]: [f32; 2],
        mode: SizingMode,
        size: f32,
    ) -> (SizingMode, f32) {
        let style = &self.tree[id].style;
        if !style.has_limits(axis.dimension()) {
            return (mode, size);
        }
        let max = style.max_size(axis.dimension(), direction, owner_size, owner_width)
            + style.margin_along(axis, owner_width);
        match mode {
            _ if max.is_nan() => (mode, size),
            SizingMode::MaxContent => (SizingMode::FitContent, max),
            _ => (mode, if size < max { size } else { max }),
        }
    }

    /// Take children until the line is full.
    fn collect_line(
        &mut self,
        flex: &Flex,
        owner_direction: Direction,
        inner_main: f32,
        start: usize,
        line_index: usize,
    ) -> Line {
        let gap = self.tree[flex.id].style.gap_along(flex.main, inner_main);
        let mut line = Line {
            children: start..start,
            count: 0,
            last: None,
            consumed: 0.0,
            auto_margins: 0,
            grow_factors: 0.0,
            shrink_factors: 0.0,
            free_space: 0.0,
            main_size: 0.0,
            cross_size: 0.0,
        };
        for index in start..self.child_count(flex.id) {
            let child = self.child(flex.id, index);
            if !self.is_in_flow(child) {
                line.children.end = index + 1;
                continue;
            }

            let basis = self.tree.layout(child).computed_flex_basis;
            let bounded = self.bound_to_limits(
                child,
                flex.main,
                flex.direction,
                basis,
                flex.owner_main(),
                flex.owner[0],
            );
            let node = &mut self.tree[child];
            let auto_margins = [flex.main.flex_start(), flex.main.flex_end()]
                .iter()
                .filter(|&&edge| node.style.has_auto_margin(edge, owner_direction))
                .count();
            // Like Yoga, this counts the margins of the child that starts the next line too.
            line.auto_margins += auto_margins;
            node.line_index = line_index;

            let leading_gap = if line.count == 0 { 0.0 } else { gap };
            let margin = node.style.margin_along(flex.main, flex.inner[0]);
            let end = line.consumed + bounded + margin + leading_gap;
            if flex.wraps && line.count > 0 && end > inner_main {
                break;
            }
            line.consumed += bounded + margin + leading_gap;
            if self.is_flexible(child) {
                line.grow_factors += self.flex_grow(child);
                // Unlike growing, shrinking is relative to the child's size.
                line.shrink_factors += -self.flex_shrink(child) * basis;
            }
            line.count += 1;
            line.last = Some(child);
            line.children.end = index + 1;
        }

        for factors in [&mut line.grow_factors, &mut line.shrink_factors] {
            if *factors > 0.0 && *factors < 1.0 {
                *factors = 1.0;
            }
        }
        line
    }

    /// Distribute the free space in two passes. The first one finds children that hit their minimum
    /// or maximum size and takes them out of the calculation, the second one sizes all children.
    fn resolve_flexible_lengths(&mut self, flex: &Flex, line: &mut Line, inner_main: f32) {
        let free_space = line.free_space;
        self.freeze_limited_children(flex, line, inner_main);
        let distributed = self.size_children(flex, line, inner_main);
        line.free_space = free_space - distributed;
    }

    fn bounded_basis(&self, flex: &Flex, child: NodeId) -> f32 {
        let basis = self.tree.layout(child).computed_flex_basis;
        self.bound_to_limits(child, flex.main, flex.direction, basis, flex.owner_main(), flex.owner[0])
    }

    fn freeze_limited_children(&mut self, flex: &Flex, line: &mut Line, inner_main: f32) {
        let mut frozen_space = 0.0;
        for index in line.children.clone() {
            let child = self.child(flex.id, index);
            if !self.is_in_flow(child) {
                continue;
            }
            let basis = self.bounded_basis(flex, child);
            let bound = |size: f32| {
                self.bound_axis(child, flex.main, flex.direction, size, inner_main, flex.inner[0])
            };
            let is_limited = |size: f32, bounded: f32| !size.is_nan() && !bounded.is_nan() && size != bounded;
            if line.free_space < 0.0 {
                let factor = -self.flex_shrink(child) * basis;
                if !factor.is_nan() && factor != 0.0 {
                    let size = basis + line.free_space / line.shrink_factors * factor;
                    let bounded = bound(size);
                    if is_limited(size, bounded) {
                        frozen_space += bounded - basis;
                        line.shrink_factors -=
                            -self.flex_shrink(child) * self.tree.layout(child).computed_flex_basis;
                    }
                }
            } else if line.free_space > 0.0 {
                let factor = self.flex_grow(child);
                if !factor.is_nan() && factor != 0.0 {
                    let size = basis + line.free_space / line.grow_factors * factor;
                    let bounded = bound(size);
                    if is_limited(size, bounded) {
                        frozen_space += bounded - basis;
                        line.grow_factors -= factor;
                    }
                }
            }
        }
        line.free_space -= frozen_space;
    }

    /// Returns how much free space the children took up.
    fn size_children(&mut self, flex: &Flex, line: &Line, inner_main: f32) -> f32 {
        let mut distributed = 0.0;
        for index in line.children.clone() {
            let child = self.child(flex.id, index);
            if !self.is_in_flow(child) {
                continue;
            }
            let basis = self.bounded_basis(flex, child);
            let mut main_size = basis;
            let bound = |size: f32| {
                self.bound_axis(child, flex.main, flex.direction, size, inner_main, flex.inner[0])
            };
            if line.free_space < 0.0 {
                let factor = -self.flex_shrink(child) * basis;
                if factor != 0.0 {
                    main_size = bound(if line.shrink_factors == 0.0 {
                        basis + factor
                    } else {
                        basis + (line.free_space / line.shrink_factors) * factor
                    });
                }
            } else if line.free_space > 0.0 {
                let factor = self.flex_grow(child);
                if !factor.is_nan() && factor != 0.0 {
                    main_size = bound(basis + line.free_space / line.grow_factors * factor);
                }
            }
            distributed += main_size - basis;
            self.size_child(flex, child, main_size, inner_main);
        }
        distributed
    }

    /// Stretches across the line, because neither its size nor its margins say otherwise.
    fn can_stretch(&self, flex: &Flex, child: NodeId) -> bool {
        let style = &self.tree[child].style;
        self.child_alignment(flex.id, child) == Align::Stretch
            && !style.has_auto_margin(flex.cross.flex_start(), flex.direction)
            && !style.has_auto_margin(flex.cross.flex_end(), flex.direction)
    }

    fn size_child(&mut self, flex: &Flex, child: NodeId, main_size: f32, inner_main: f32) {
        let direction = flex.direction;
        let inner_width = flex.inner[0];
        let inner_cross = flex.inner_cross();
        let node = &self.tree[child];
        let margin_main = node.style.margin_along(flex.main, inner_width);
        let margin_cross = node.style.margin_along(flex.cross, inner_width);
        let cross_dimension = flex.cross.dimension();
        let has_cross_size = self.has_definite_length(child, cross_dimension, inner_cross);
        let can_stretch = self.can_stretch(flex, child);

        let main_size = main_size + margin_main;
        let (cross_size, cross_mode) = if let Some(ratio) = node.style.aspect_ratio {
            let content = main_size - margin_main;
            let cross = if flex.main.is_row() { content / ratio } else { content * ratio };
            (cross + margin_cross, SizingMode::StretchFit)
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
                + margin_cross;
            let is_loose_percentage =
                matches!(node.processed[cross_dimension as usize], crate::style::Length::Percent(_))
                    && flex.cross_mode != SizingMode::StretchFit;
            let is_exact = !size.is_nan() && !is_loose_percentage;
            (size, if is_exact { SizingMode::StretchFit } else { SizingMode::MaxContent })
        };

        let (main_mode, main_size) = self.limit_to_max(
            child,
            direction,
            flex.main,
            [inner_main, inner_width],
            SizingMode::StretchFit,
            main_size,
        );
        let (cross_mode, cross_size) = self.limit_to_max(
            child,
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

        let count = line.count as f32;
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
                    if line.count > 1 {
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
        let is_baseline = self.uses_baseline(id);
        let (mut max_ascent, mut max_descent) = (0.0_f32, 0.0_f32);
        for index in line.children.clone() {
            let child = self.child(id, index);
            if !self.is_in_flow(child) {
                continue;
            }
            let node = &mut self.tree[child];
            if node.style.has_auto_margin(main.flex_start(), direction) {
                line.main_size += auto_margin;
            }
            if flex.performs_layout {
                let position = node.layout.position(main.flex_start()) + line.main_size;
                node.layout.set_position(main.flex_start(), position);
            }
            if line.last != Some(child) {
                line.main_size += between;
            }
            if node.style.has_auto_margin(main.flex_end(), direction) {
                line.main_size += auto_margin;
            }

            if flex.can_skip_flexing() {
                // The children weren't measured, but the flex basis is known.
                line.main_size +=
                    node.style.margin_along(main, inner_width) + node.layout.computed_flex_basis;
                line.cross_size = flex.inner_cross();
                continue;
            }
            line.main_size += self.outer_size(child, main, inner_width);
            if is_baseline {
                let (ascent, descent) = self.ascent_and_descent(child, direction, inner_width);
                max_ascent = max_ascent.max(ascent);
                max_descent = max_descent.max(descent);
            } else {
                line.cross_size = line.cross_size.max(self.outer_size(child, cross, inner_width));
            }
        }
        line.main_size += trailing;
        if is_baseline {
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
        child: NodeId,
        inner_main: f32,
        container_cross: f32,
    ) -> f32 {
        let Flex { direction, cross, .. } = *flex;
        let inner_width = flex.inner[0];
        if self.can_stretch(flex, child) {
            if !self.has_definite_length(child, cross.dimension(), flex.inner_cross()) {
                self.stretch_child(flex, line, child, inner_main);
            }
            return 0.0;
        }

        let remaining = container_cross - self.outer_size(child, cross, inner_width);
        let style = &self.tree[child].style;
        let is_auto = |edge| style.has_auto_margin(edge, direction);
        match (is_auto(cross.flex_start()), is_auto(cross.flex_end())) {
            (true, true) => (remaining / 2.0).max(0.0),
            (false, true) => 0.0,
            (true, false) => remaining.max(0.0),
            (false, false) => match self.child_alignment(flex.id, child) {
                Align::FlexStart => 0.0,
                Align::Center => remaining / 2.0,
                // Baseline alignment positions its children when aligning the lines.
                _ => remaining,
            },
        }
    }

    fn stretch_child(&mut self, flex: &Flex, line: &Line, child: NodeId, inner_main: f32) {
        let Flex { direction, main, cross, .. } = *flex;
        let inner_width = flex.inner[0];
        let node = &self.tree[child];
        let main_size = node.layout.measured(main.dimension());
        let cross_size = match node.style.aspect_ratio {
            Some(ratio) => {
                node.style.margin_along(cross, inner_width)
                    + if main.is_row() { main_size / ratio } else { main_size * ratio }
            }
            None => line.cross_size,
        };
        let main_size = main_size + node.style.margin_along(main, inner_width);

        let exact = SizingMode::StretchFit;
        let (_, main_size) =
            self.limit_to_max(child, direction, main, [inner_main, inner_width], exact, main_size);
        let (_, cross_size) =
            self.limit_to_max(child, direction, cross, [flex.inner_cross(), inner_width], exact, cross_size);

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

    /// Distribute the space around lines and align children within the final line sizes.
    fn align_lines(&mut self, flex: &Flex, line_count: usize, leading: f32, free_space: f32, cross_gap: f32) {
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
        let child_count = self.child_count(id);
        let mut start = 0;
        for line_index in 0..line_count {
            let mut end = start;
            let (mut height, mut max_ascent, mut max_descent) = (0.0_f32, 0.0_f32, 0.0_f32);
            while end < child_count {
                let child = self.child(id, end);
                if self.is_in_flow(child) {
                    if self.tree[child].line_index != line_index {
                        break;
                    }
                    if self.tree.layout(child).measured(cross.dimension()) >= 0.0 {
                        height = height.max(self.outer_size(child, cross, inner_width));
                    }
                    if self.child_alignment(id, child) == Align::Baseline {
                        let (ascent, descent) = self.ascent_and_descent(child, flex.direction, inner_width);
                        max_ascent = max_ascent.max(ascent);
                        max_descent = max_descent.max(descent);
                        height = height.max(max_ascent + max_descent);
                    }
                }
                end += 1;
            }
            position += if line_index > 0 { cross_gap } else { 0.0 };
            height += extra;

            for index in start..end {
                let child = self.child(id, index);
                if self.is_in_flow(child) {
                    self.align_in_line(flex, child, position, height, between, max_ascent);
                }
            }
            position = position + between + height;
            start = end;
        }
    }

    fn align_in_line(
        &mut self,
        flex: &Flex,
        child: NodeId,
        line_position: f32,
        line_height: f32,
        between: f32,
        max_ascent: f32,
    ) {
        let Flex { id, direction, main, cross, .. } = *flex;
        let inner_width = flex.inner[0];
        let (start, end) = (cross.flex_start(), cross.flex_end());
        let align = self.child_alignment(id, child);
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
        if align == Align::Stretch && !self.has_definite_length(child, cross.dimension(), flex.inner_cross())
        {
            let node = &self.tree[child];
            let measured = node.layout.measured;
            let line_size = between + line_height;
            let available = if main.is_row() {
                [measured[0] + node.style.margin_along(main, inner_width), line_size]
            } else {
                [line_size, measured[1] + node.style.margin_along(cross, inner_width)]
            };
            if !(inexact_eq(available[0], measured[0]) && inexact_eq(available[1], measured[1])) {
                let constraints =
                    Constraints { available, modes: [SizingMode::StretchFit; 2], owner: flex.inner };
                self.layout_node(child, constraints, direction, true, flex.depth);
            }
        }
    }

    /// Reverse wrapped lines, set trailing positions and lay out absolute children.
    fn finish_positions(&mut self, flex: &Flex) {
        let Flex { id, main, cross, .. } = *flex;
        let child_count = self.child_count(id);
        if self.tree[id].style.flex_wrap == Wrap::WrapReverse {
            for index in 0..child_count {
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
                for index in 0..child_count {
                    let child = self.child(id, index);
                    if self.is_in_flow(child) {
                        self.set_trailing_position(id, child, axis);
                    }
                }
            }
        }

        // Static nodes leave their absolute descendants to a containing block further up.
        let node = &self.tree[id];
        let forms_block =
            node.style.position_type != PositionType::Static || node.always_forms_containing_block;
        if forms_block || flex.depth == 1 {
            let width_mode = if main.is_row() { flex.main_mode } else { flex.cross_mode };
            let block = ContainingBlock { node: id, width_mode, inner: flex.inner };
            self.layout_absolute_descendants(block, id, flex.direction, flex.depth, 0.0, 0.0);
        }
    }
}
