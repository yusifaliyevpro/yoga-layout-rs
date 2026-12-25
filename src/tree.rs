//! The node tree: structure, styles and dirty tracking.

use std::num::NonZeroU32;

use crate::algorithm::{BaselineFn, Engine, Item, MeasureFn};
use crate::config::Config;
use crate::layout::Layout;
use crate::style::{
    Align, BoxSizing, Dimension, Direction, Display, Edge, FlexDirection, Gutter, Justify, Length, Overflow,
    PositionType, Style, Wrap,
};

/// A node of a [`Tree`]. Ids of released nodes may be used again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(NonZeroU32);

impl NodeId {
    /// Small and unique among the nodes of a tree, for keeping other data in a list.
    #[inline]
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct Node {
    pub(crate) style: Style,
    pub(crate) layout: Layout,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    /// Equal minimum and maximum sizes override the width or height.
    pub(crate) is_fixed: [bool; 2],
    pub(crate) line_index: u32,
    pub(crate) is_dirty: bool,
    /// Sized by the measure function, and rounded so that text is never cut off.
    pub(crate) is_measured: bool,
    /// The baseline function knows the baseline.
    pub(crate) has_baseline: bool,
    pub(crate) is_reference_baseline: bool,
    pub(crate) always_forms_containing_block: bool,
    pub(crate) has_new_layout: bool,
    /// The children with those of `display: contents` nodes in their place, if there are any.
    #[expect(clippy::box_collection, reason = "hardly any node has them, and this is smaller")]
    pub(crate) flattened: Option<Box<Vec<NodeId>>>,
}

impl Node {
    /// The children that take part in the layout.
    #[inline]
    pub(crate) fn layout_children(&self) -> &[NodeId] {
        self.flattened.as_deref().unwrap_or(&self.children)
    }

    /// The width or height that applies.
    #[inline]
    pub(crate) fn size(&self, dimension: Dimension) -> Length {
        let axis = dimension as usize;
        if self.is_fixed[axis] { self.style.max_dimensions[axis] } else { self.style.dimensions[axis] }
    }
}

/// Owns nodes with styles, and calculates where they go.
///
/// Create nodes with [`Tree::new_node`], style them with the setters, connect them with
/// [`Tree::insert_child`], and calculate everything with [`Tree::calculate_layout`]. After that,
/// [`Tree::layout`] tells where each node is. Methods panic for ids of another tree.
#[derive(Default)]
pub struct Tree {
    nodes: Vec<Node>,
    free: Vec<NodeId>,
    generation: u32,
    config: Config,
    pub(crate) config_version: u32,
    /// Whether any node ever had `display: contents`, which takes some extra work.
    uses_contents: bool,
    /// Kept between passes for its memory.
    pub(crate) items: Vec<Item>,
}

#[doc(hidden)]
impl std::ops::Index<NodeId> for Tree {
    type Output = Node;

    #[inline]
    fn index(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }
}

#[doc(hidden)]
impl std::ops::IndexMut<NodeId> for Tree {
    #[inline]
    fn index_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.index()]
    }
}

impl Tree {
    /// An empty tree with the default [`Config`].
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty tree with other settings.
    pub fn with_config(config: Config) -> Self {
        Self { config, ..Self::default() }
    }

    /// The settings of the tree.
    pub fn config(&self) -> Config {
        self.config
    }

    /// Change the settings. Everything is calculated again after that.
    pub fn set_config(&mut self, config: Config) {
        if self.config != config {
            self.config = config;
            self.config_version = self.config_version.wrapping_add(1);
        }
    }

    /// Add a node without a parent.
    pub fn new_node(&mut self) -> NodeId {
        let mut node = Node { is_dirty: true, has_new_layout: true, ..Node::default() };
        if self.config.use_web_defaults {
            node.style.flex_direction = FlexDirection::Row;
            node.style.align_content = Align::Stretch;
        }
        if let Some(id) = self.free.pop() {
            self[id] = node;
            return id;
        }
        self.nodes.push(node);
        NodeId(u32::try_from(self.nodes.len()).ok().and_then(NonZeroU32::new).expect("too many nodes"))
    }

    /// Release a node and everything below it. Their ids may be reused.
    pub fn free_recursive(&mut self, id: NodeId) {
        if let Some(parent) = self[id].parent {
            self.remove_child(parent, id);
        }
        self.free_subtree(id);
    }

    fn free_subtree(&mut self, id: NodeId) {
        for child in std::mem::take(&mut self[id].children) {
            self.free_subtree(child);
        }
        // Everything else is overwritten when the slot is used again.
        self[id].parent = None;
        self.free.push(id);
    }

    /// Put a node, together with everything below it, at a position among the children of another node.
    pub fn insert_child(&mut self, parent: NodeId, child: NodeId, index: usize) {
        debug_assert!(self[child].parent.is_none(), "the child already has a parent");
        debug_assert!(!self[parent].is_measured, "measured nodes can't have children");
        self[parent].children.insert(index, child);
        self[child].parent = Some(parent);
        self.mark_dirty(parent);
    }

    /// Give a node that has none yet all of its children at once.
    pub fn set_children(&mut self, parent: NodeId, children: Vec<NodeId>) {
        debug_assert!(self[parent].children.is_empty(), "the node has no children yet");
        for &child in &children {
            debug_assert!(self[child].parent.is_none(), "the child already has a parent");
            self[child].parent = Some(parent);
        }
        self[parent].children = children;
        self.mark_dirty(parent);
    }

    /// Take a child out of its parent. It still exists and can be inserted somewhere else.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) {
        let Some(index) = self[parent].children.iter().position(|&c| c == child) else { return };
        self[parent].children.remove(index);
        self[child].parent = None;
        self[child].layout = Layout::default();
        self.mark_dirty(parent);
    }

    /// How many nodes are directly below this one.
    pub fn child_count(&self, id: NodeId) -> usize {
        self[id].children.len()
    }

    /// Where the node is, after [`Tree::calculate_layout`].
    pub fn layout(&self, id: NodeId) -> &Layout {
        &self[id].layout
    }

    /// Whether the node was laid out since [`Tree::mark_layout_seen`]. Other nodes don't have to be drawn
    /// again.
    pub fn has_new_layout(&self, id: NodeId) -> bool {
        self[id].has_new_layout
    }

    /// Take note that a new layout was used.
    pub fn mark_layout_seen(&mut self, id: NodeId) {
        self[id].has_new_layout = false;
    }

    /// The node that this one is a child of.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self[id].parent
    }

    /// The nodes directly below this one.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self[id].children
    }

    /// Give a node the same style as another one.
    pub fn copy_style(&mut self, from: NodeId, to: NodeId) {
        if self[from].style != self[to].style {
            self[to].style = self[from].style.clone();
            self.uses_contents |= self[to].style.display == Display::Contents;
            self.mark_dirty(to);
        }
    }

    /// The style of a node.
    pub fn style(&self, id: NodeId) -> &Style {
        &self[id].style
    }

    /// Whether something changed in or below this node since the last layout.
    pub fn is_dirty(&self, id: NodeId) -> bool {
        self[id].is_dirty
    }

    /// Mark a node whose content changed, so that it is measured again.
    pub fn mark_dirty(&mut self, id: NodeId) {
        let mut next = Some(id);
        while let Some(id) = next {
            let node = &mut self[id];
            if node.is_dirty {
                break;
            }
            node.is_dirty = true;
            node.layout.computed_flex_basis = f32::NAN;
            next = node.parent;
        }
    }

    /// Let the measure function passed to [`Tree::calculate_layout`] size this node.
    ///
    /// Such a node can't have children. Call [`Tree::mark_dirty`] when its content changes.
    pub fn set_measured(&mut self, id: NodeId, is_measured: bool) {
        debug_assert!(!is_measured || self[id].children.is_empty(), "measured nodes can't have children");
        self[id].is_measured = is_measured;
    }

    /// Let the baseline function passed to [`Tree::calculate_layout_with_baseline`] find the baseline of
    /// this node. Otherwise it is the one of its first child, or its bottom edge.
    pub fn set_has_baseline(&mut self, id: NodeId, has_baseline: bool) {
        self[id].has_baseline = has_baseline;
    }

    /// Use the baseline of this node as that of its parent.
    pub fn set_reference_baseline(&mut self, id: NodeId, is_reference_baseline: bool) {
        if self[id].is_reference_baseline != is_reference_baseline {
            self[id].is_reference_baseline = is_reference_baseline;
            self.mark_dirty(id);
        }
    }

    /// Position absolute descendants against this node even if it is `static`, as browsers do for nodes
    /// with a transform.
    pub fn set_always_forms_containing_block(&mut self, id: NodeId, always_forms_containing_block: bool) {
        self[id].always_forms_containing_block = always_forms_containing_block;
    }

    /// Calculate the layout of everything under `root`. NaN stands for a width or height without a limit.
    ///
    /// `measure` is called for nodes with [`Tree::set_measured`]. It gets the available size, and how that
    /// limits the content. Nothing is calculated again for parts that didn't change since the last time.
    pub fn calculate_layout(
        &mut self,
        root: NodeId,
        width: f32,
        height: f32,
        direction: Direction,
        measure: &mut MeasureFn<'_>,
    ) {
        self.calculate_layout_with_baseline(root, width, height, direction, measure, &mut |_, _, height| {
            height
        });
    }

    /// Like [`Tree::calculate_layout`], with a function for the baselines of nodes with
    /// [`Tree::set_has_baseline`].
    pub fn calculate_layout_with_baseline(
        &mut self,
        root: NodeId,
        width: f32,
        height: f32,
        direction: Direction,
        measure: &mut MeasureFn<'_>,
        baseline: &mut BaselineFn<'_>,
    ) {
        if self.uses_contents {
            self.flatten(root);
        }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        Engine::new(self, measure, baseline, generation).run(root, width, height, direction);
    }

    /// Find the children that nodes with `display: contents` pass on to their parent.
    fn flatten(&mut self, id: NodeId) {
        fn collect(tree: &Tree, id: NodeId, children: &mut Vec<NodeId>) {
            for &child in &tree[id].children {
                if tree[child].style.display == Display::Contents {
                    collect(tree, child, children);
                } else {
                    children.push(child);
                }
            }
        }
        for index in 0..self[id].children.len() {
            self.flatten(self[id].children[index]);
        }
        let has_contents =
            self[id].children.iter().any(|child| self[*child].style.display == Display::Contents);
        self[id].flattened = has_contents.then(|| {
            let mut children = Vec::new();
            collect(self, id, &mut children);
            Box::new(children)
        });
    }

    fn update<T: PartialEq>(&mut self, id: NodeId, field: impl FnOnce(&mut Style) -> &mut T, value: T) {
        let field = field(&mut self[id].style);
        if *field != value {
            *field = value;
            self.mark_dirty(id);
        }
    }

    fn update_edge(
        &mut self,
        id: NodeId,
        field: impl Fn(&mut Style) -> &mut crate::style::Edges,
        edge: Edge,
        value: Length,
    ) {
        let edges = field(&mut self[id].style);
        if edges.get(edge) != value {
            edges.set(edge, value);
            self.mark_dirty(id);
        }
    }

    /// Set the direction of text.
    pub fn set_direction(&mut self, id: NodeId, value: Direction) {
        self.update(id, |s| &mut s.direction, value);
    }

    /// Set the main axis.
    pub fn set_flex_direction(&mut self, id: NodeId, value: FlexDirection) {
        self.update(id, |s| &mut s.flex_direction, value);
    }

    /// Set where children go along the main axis.
    pub fn set_justify_content(&mut self, id: NodeId, value: Justify) {
        self.update(id, |s| &mut s.justify_content, value);
    }

    /// Set where lines of children go along the cross axis.
    pub fn set_align_content(&mut self, id: NodeId, value: Align) {
        self.update(id, |s| &mut s.align_content, value);
    }

    /// Set where children go along the cross axis.
    pub fn set_align_items(&mut self, id: NodeId, value: Align) {
        self.update(id, |s| &mut s.align_items, value);
    }

    /// Override `align_items` of the parent for this node.
    pub fn set_align_self(&mut self, id: NodeId, value: Align) {
        self.update(id, |s| &mut s.align_self, value);
    }

    /// Set what the node is positioned against.
    pub fn set_position_type(&mut self, id: NodeId, value: PositionType) {
        self.update(id, |s| &mut s.position_type, value);
    }

    /// Set whether children wrap to more lines.
    pub fn set_flex_wrap(&mut self, id: NodeId, value: Wrap) {
        self.update(id, |s| &mut s.flex_wrap, value);
    }

    /// Set what happens to content that is too large.
    pub fn set_overflow(&mut self, id: NodeId, value: Overflow) {
        self.update(id, |s| &mut s.overflow, value);
    }

    /// Set how the node takes part in the layout.
    pub fn set_display(&mut self, id: NodeId, value: Display) {
        self.uses_contents |= value == Display::Contents;
        self.update(id, |s| &mut s.display, value);
    }

    /// Set what the width and height include.
    pub fn set_box_sizing(&mut self, id: NodeId, value: BoxSizing) {
        self.update(id, |s| &mut s.box_sizing, value);
    }

    /// Set the shorthand for growing (positive) or shrinking (negative).
    pub fn set_flex(&mut self, id: NodeId, value: Option<f32>) {
        self.update(id, |s| &mut s.flex, defined(value));
    }

    /// Set the share of the space left along the main axis.
    pub fn set_flex_grow(&mut self, id: NodeId, value: Option<f32>) {
        self.update(id, |s| &mut s.flex_grow, defined(value));
    }

    /// Set the share of what is missing along the main axis.
    pub fn set_flex_shrink(&mut self, id: NodeId, value: Option<f32>) {
        self.update(id, |s| &mut s.flex_shrink, defined(value));
    }

    /// Set the size along the main axis before growing or shrinking.
    pub fn set_flex_basis(&mut self, id: NodeId, value: Length) {
        self.update(id, |s| &mut s.flex_basis, value);
    }

    /// Set the space around the node.
    pub fn set_margin(&mut self, id: NodeId, edge: Edge, value: Length) {
        self.update_edge(id, |s| &mut s.margin, edge, value);
    }

    /// Set how far the node is from an edge of what it is positioned against.
    pub fn set_position(&mut self, id: NodeId, edge: Edge, value: Length) {
        self.update_edge(id, |s| &mut s.position, edge, value);
    }

    /// Set the space between the border and the content.
    pub fn set_padding(&mut self, id: NodeId, edge: Edge, value: Length) {
        self.update_edge(id, |s| &mut s.padding, edge, value);
    }

    /// Set the width of the border.
    pub fn set_border(&mut self, id: NodeId, edge: Edge, value: f32) {
        self.update_edge(id, |s| &mut s.border, edge, Length::points(value));
    }

    /// Set the space between children.
    pub fn set_gap(&mut self, id: NodeId, gutter: Gutter, value: Length) {
        self.update(id, |s| &mut s.gap[gutter as usize], value);
    }

    /// Set the width or height.
    pub fn set_dimension(&mut self, id: NodeId, dimension: Dimension, value: Length) {
        self.update(id, |s| &mut s.dimensions[dimension as usize], value);
    }

    /// Set the smallest width or height.
    pub fn set_min_dimension(&mut self, id: NodeId, dimension: Dimension, value: Length) {
        self.update(id, |s| &mut s.min_dimensions[dimension as usize], value);
    }

    /// Set the largest width or height.
    pub fn set_max_dimension(&mut self, id: NodeId, dimension: Dimension, value: Length) {
        self.update(id, |s| &mut s.max_dimensions[dimension as usize], value);
    }

    /// Set the width divided by the height. Zero and infinite ratios count as not set.
    pub fn set_aspect_ratio(&mut self, id: NodeId, value: Option<f32>) {
        self.update(id, |s| &mut s.aspect_ratio, value.filter(|ratio| *ratio != 0.0 && ratio.is_finite()));
    }
}

fn defined(value: Option<f32>) -> Option<f32> {
    value.filter(|value| !value.is_nan())
}
