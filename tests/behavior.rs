//! Yoga's handwritten tests that check more than layouts: what gets dirty, baseline functions and
//! overflow. They have the same names as in Yoga. `compare.rs` runs the others.

use yoga_layout::{
    Align, Config, Dimension, Direction, Display, Edge, Errata, FlexDirection, Length, MeasureMode, NodeId,
    PhysicalEdge, PositionType, Size, Tree,
};

const NAN: f32 = f32::NAN;

fn node(tree: &mut Tree, parent: Option<NodeId>, width: f32, height: f32) -> NodeId {
    let id = tree.new_node();
    for (dimension, size) in [(Dimension::Width, width), (Dimension::Height, height)] {
        if !size.is_nan() {
            tree.set_dimension(id, dimension, Length::Points(size));
        }
    }
    if let Some(parent) = parent {
        tree.insert_child(parent, id, tree.child_count(parent));
    }
    id
}

fn measured(tree: &mut Tree, parent: NodeId) -> NodeId {
    let id = node(tree, Some(parent), NAN, NAN);
    tree.set_measured(id, true);
    id
}

fn calculate(tree: &mut Tree, root: NodeId, width: f32, height: f32) {
    tree.calculate_layout(root, width, height, Direction::Ltr, &mut |_, _, _, _, _| Size::default());
}

/// Returns how often content was measured.
fn measure(tree: &mut Tree, root: NodeId, width: f32, height: f32, size: [f32; 2]) -> usize {
    let mut count = 0;
    tree.calculate_layout(root, width, height, Direction::Ltr, &mut |_, w, w_mode, h, h_mode| {
        count += 1;
        let fit = |available: f32, mode, size: f32| match mode {
            MeasureMode::Undefined => size,
            _ => available.min(size),
        };
        Size { width: fit(w, w_mode, size[0]), height: fit(h, h_mode, size[1]) }
    });
    count
}

fn position(tree: &Tree, id: NodeId) -> [f32; 4] {
    let layout = tree.layout(id);
    [layout.left(), layout.top(), layout.width(), layout.height()]
}

#[test]
fn align_baseline_customer_func() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 100.0, 100.0);
    tree.set_flex_direction(root, FlexDirection::Row);
    tree.set_align_items(root, Align::Baseline);
    let first = node(&mut tree, Some(root), 50.0, 50.0);
    let second = node(&mut tree, Some(root), 50.0, 20.0);
    let inner = node(&mut tree, Some(second), 50.0, 20.0);
    tree.set_has_baseline(inner, true);

    let mut calls = Vec::new();
    tree.calculate_layout_with_baseline(
        root,
        NAN,
        NAN,
        Direction::Ltr,
        &mut |_, _, _, _, _| Size::default(),
        &mut |id, width, height| {
            calls.push((id, width, height));
            10.0
        },
    );
    assert!(!calls.is_empty() && calls.iter().all(|call| *call == (inner, 50.0, 20.0)), "{calls:?}");
    assert_eq!(position(&tree, first), [0.0, 0.0, 50.0, 50.0]);
    assert_eq!(position(&tree, second), [50.0, 40.0, 50.0, 20.0]);
    assert_eq!(position(&tree, inner), [0.0, 0.0, 50.0, 20.0]);
}

/// A 200x100 column with children of these heights, margins above and margins below.
fn column(children: &[[f32; 3]]) -> (Tree, NodeId, Vec<NodeId>) {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 200.0, 100.0);
    let children = children.iter().map(|[height, above, below]| {
        let child = node(&mut tree, Some(root), 80.0, *height);
        tree.set_margin(child, Edge::Top, Length::points(*above));
        tree.set_margin(child, Edge::Bottom, Length::points(*below));
        child
    });
    let children = children.collect();
    (tree, root, children)
}

#[test]
fn children_overflow_no_wrap_and_no_flex_children() {
    let (mut tree, root, _) = column(&[[40.0, 10.0, 15.0], [40.0, 0.0, 5.0]]);
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(tree.layout(root).had_overflow());
}

#[test]
fn spacing_overflow_no_wrap_and_no_flex_children() {
    let (mut tree, root, _) = column(&[[40.0, 10.0, 10.0], [40.0, 0.0, 5.0]]);
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(tree.layout(root).had_overflow());
}

#[test]
fn no_overflow_no_wrap_and_flex_children() {
    let (mut tree, root, children) = column(&[[40.0, 10.0, 10.0], [40.0, 0.0, 5.0]]);
    tree.set_flex_shrink(children[1], Some(1.0));
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(!tree.layout(root).had_overflow());
}

#[test]
fn had_overflow_gets_reset() {
    let (mut tree, root, children) = column(&[[40.0, 10.0, 10.0], [40.0, 0.0, 5.0]]);
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(tree.layout(root).had_overflow());
    tree.set_flex_shrink(children[1], Some(1.0));
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(!tree.layout(root).had_overflow());
}

#[test]
fn spacing_overflow_in_nested_nodes() {
    let (mut tree, root, children) = column(&[[40.0, 10.0, 10.0], [40.0, 0.0, 0.0]]);
    let nested = node(&mut tree, Some(children[1]), 80.0, 40.0);
    tree.set_margin(nested, Edge::Bottom, Length::points(5.0));
    calculate(&mut tree, root, 200.0, 100.0);
    assert!(tree.layout(root).had_overflow());
}

#[test]
fn zero_out_layout() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 200.0, 200.0);
    let child = node(&mut tree, Some(root), 100.0, 100.0);
    tree.set_margin(child, Edge::Top, Length::points(10.0));
    tree.set_padding(child, Edge::Top, Length::points(10.0));
    calculate(&mut tree, root, 100.0, 100.0);
    let edges = |tree: &Tree| {
        let layout = tree.layout(child);
        [layout.margin(PhysicalEdge::Top), layout.padding(PhysicalEdge::Top)]
    };
    assert_eq!(edges(&tree), [10.0, 10.0]);
    tree.set_display(child, Display::None);
    calculate(&mut tree, root, 100.0, 100.0);
    assert_eq!(edges(&tree), [0.0, 0.0]);
}

#[test]
fn dirty_propagation() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 100.0, 100.0);
    let first = node(&mut tree, Some(root), 50.0, 20.0);
    let second = node(&mut tree, Some(root), 50.0, 20.0);
    let dirty = |tree: &Tree| [root, first, second].map(|id| tree.is_dirty(id));
    calculate(&mut tree, root, NAN, NAN);
    // The same value again changes nothing.
    tree.set_dimension(first, Dimension::Width, Length::Points(50.0));
    tree.set_min_dimension(first, Dimension::Width, Length::points(NAN));
    assert_eq!(dirty(&tree), [false; 3]);
    tree.set_dimension(first, Dimension::Width, Length::Points(20.0));
    assert_eq!(dirty(&tree), [true, true, false]);
    calculate(&mut tree, root, NAN, NAN);
    assert_eq!(dirty(&tree), [false; 3]);
}

#[test]
fn dirty_node_only_if_children_are_actually_removed() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 50.0, 50.0);
    let child = node(&mut tree, Some(root), 50.0, 25.0);
    let other = node(&mut tree, None, 50.0, 25.0);
    calculate(&mut tree, root, NAN, NAN);
    tree.remove_child(root, other);
    assert!(!tree.is_dirty(root));
    tree.remove_child(root, child);
    assert!(tree.is_dirty(root));
    // Its old layout is gone.
    assert_eq!([tree.layout(child).left(), tree.layout(child).top()], [0.0, 0.0]);
    assert!(tree.layout(child).width().is_nan());
}

#[test]
fn has_new_layout_flag_set_static() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 100.0, 100.0);
    let outer = node(&mut tree, Some(root), 10.0, 10.0);
    let absolute = node(&mut tree, Some(outer), 5.0, 5.0);
    let inner = node(&mut tree, Some(outer), 5.0, 5.0);
    let deepest = node(&mut tree, Some(inner), NAN, 1.0);
    tree.set_dimension(deepest, Dimension::Width, Length::Percent(1.0));
    for (id, position) in [
        (outer, PositionType::Static),
        (absolute, PositionType::Absolute),
        (inner, PositionType::Static),
        (deepest, PositionType::Absolute),
    ] {
        tree.set_position_type(id, position);
    }
    calculate(&mut tree, root, NAN, NAN);
    for id in [root, outer, inner, deepest] {
        tree.mark_layout_seen(id);
        assert!(!tree.has_new_layout(id));
    }
    tree.set_dimension(root, Dimension::Width, Length::Points(110.0));
    calculate(&mut tree, root, NAN, NAN);
    assert!([root, outer, inner, deepest].iter().all(|id| tree.has_new_layout(*id)));
}

#[test]
fn copy_style() {
    let mut tree = Tree::new();
    let first = tree.new_node();
    let second = tree.new_node();
    calculate(&mut tree, first, NAN, NAN);
    tree.copy_style(second, first);
    assert!(!tree.is_dirty(first), "the styles are the same");
    tree.set_flex_direction(second, FlexDirection::Row);
    tree.set_max_dimension(second, Dimension::Height, Length::Points(10.0));
    tree.copy_style(second, first);
    assert!(tree.is_dirty(first));
    assert_eq!(tree.style(first), tree.style(second));
}

#[test]
fn changing_the_config_lays_out_again() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 50.0, 50.0);
    tree.set_flex_direction(root, FlexDirection::Row);
    let first = measured(&mut tree, root);
    let second = node(&mut tree, Some(root), NAN, NAN);
    tree.set_flex_grow(first, Some(1.0));
    tree.set_flex_grow(second, Some(1.0));
    assert!(measure(&mut tree, root, NAN, NAN, [0.0, 0.0]) > 0);
    assert_eq!(tree.layout(second).left(), 25.0);
    tree.set_config(Config::default());
    assert_eq!(measure(&mut tree, root, NAN, NAN, [0.0, 0.0]), 0, "nothing changed");
    tree.set_config(Config { point_scale_factor: 1.5, ..Config::default() });
    assert!(measure(&mut tree, root, NAN, NAN, [0.0, 0.0]) > 0);
    assert_eq!(tree.layout(second).left(), 25.333334);
}

#[test]
fn errata_combine() {
    let some = Errata::STRETCH_FLEX_BASIS | Errata::ABSOLUTE_PERCENT_AGAINST_INNER_SIZE;
    assert!(some.contains(Errata::STRETCH_FLEX_BASIS));
    assert!(!some.contains(Errata::ABSOLUTE_POSITION_WITHOUT_INSETS_EXCLUDES_PADDING));
    assert!(!Errata::CLASSIC.contains(Errata::STRETCH_FLEX_BASIS));
    assert!(Errata::ALL.contains(some) && !Errata::NONE.contains(Errata::ALL));
}

/// Yoga lays this out as if the node still had a box, because it only looks at the display of children
/// when they are inserted.
#[test]
fn display_contents_can_change_later() {
    let build = |changes_later: bool| {
        let mut tree = Tree::new();
        let root = node(&mut tree, None, 100.0, NAN);
        tree.set_padding(root, Edge::Top, Length::points(5.0));
        let wrapper = tree.new_node();
        if !changes_later {
            tree.set_display(wrapper, Display::Contents);
        }
        tree.insert_child(root, wrapper, 0);
        let inner = node(&mut tree, Some(wrapper), 20.0, 30.0);
        calculate(&mut tree, root, NAN, NAN);
        tree.set_display(wrapper, Display::Contents);
        calculate(&mut tree, root, NAN, NAN);
        [root, wrapper, inner].map(|id| position(&tree, id))
    };
    assert_eq!(build(true), build(false));
    assert_eq!(build(true)[2], [0.0, 5.0, 20.0, 30.0]);
}

#[test]
fn freed_nodes_are_used_again() {
    let mut tree = Tree::new();
    let root = tree.new_node();
    let child = node(&mut tree, Some(root), 10.0, 10.0);
    let inner = node(&mut tree, Some(child), 10.0, 10.0);
    tree.free_recursive(child);
    assert_eq!(tree.children(root), []);
    let again = [tree.new_node(), tree.new_node()];
    assert!(again.contains(&child) && again.contains(&inner));
    assert!(
        again.iter().all(|id| tree.parent(*id).is_none() && tree.style(*id).dimensions == [Length::Auto; 2])
    );
}

#[test]
fn static_nodes_can_form_a_containing_block() {
    let mut tree = Tree::new();
    let root = node(&mut tree, None, 100.0, 100.0);
    let block = node(&mut tree, Some(root), 50.0, 50.0);
    tree.set_position_type(block, PositionType::Static);
    tree.set_margin(block, Edge::Left, Length::Points(20.0));
    let absolute = node(&mut tree, Some(block), 10.0, 10.0);
    tree.set_position_type(absolute, PositionType::Absolute);
    tree.set_position(absolute, Edge::Right, Length::Points(0.0));
    calculate(&mut tree, root, NAN, NAN);
    assert_eq!(tree.layout(absolute).left(), 70.0, "at the right edge of the root");
    tree.set_always_forms_containing_block(block, true);
    tree.mark_dirty(block);
    calculate(&mut tree, root, NAN, NAN);
    assert_eq!(tree.layout(absolute).left(), 40.0, "at the right edge of the static node");
}
