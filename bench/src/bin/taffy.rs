use taffy::compute_leaf_layout;
use taffy::prelude::*;
use yoga_layout_bench::measure;

type Tree = TaffyTree<()>;

/// Yoga's defaults, so that both have the same work to do.
fn style() -> Style {
    Style {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        align_content: AlignContent::FLEX_START,
        min_size: Size { width: length(0.0), height: length(0.0) },
        ..Style::default()
    }
}

fn flex(style: Style) -> Style {
    Style { flex_grow: 1.0, flex_basis: length(0.0), ..style }
}

fn sized(width: f32, height: f32) -> Size<Dimension> {
    Size { width: length(width), height: length(height) }
}

fn layout(tree: &mut Tree, root: NodeId) {
    tree.compute_layout_with_measure(root, Size::MAX_CONTENT, |input, _, measured, style| {
        let is_measured = measured.is_some();
        compute_leaf_layout(input, style, |_, _| 0.0, |known, available| {
            if !is_measured {
                return Size::ZERO;
            }
            let fill = |known: Option<f32>, available: AvailableSpace| {
                known.or(available.into_option()).unwrap_or(10.0)
            };
            Size { width: fill(known.width, available.width), height: fill(known.height, available.height) }
        })
    })
    .unwrap();
}

fn huge(tree: &mut Tree, depth: u32) -> Vec<NodeId> {
    let nodes = (0..10).map(|_| {
        let flex_direction = if depth % 2 == 1 { FlexDirection::Row } else { FlexDirection::Column };
        let style = Style { flex_direction, flex_grow: 1.0, size: sized(10.0, 10.0), ..style() };
        let children = if depth < 3 { huge(tree, depth + 1) } else { Vec::new() };
        tree.new_with_children(style, &children).unwrap()
    });
    nodes.collect()
}

fn main() {
    measure("Stack with flex", || {
        let mut tree = Tree::new();
        let children: Vec<_> =
            (0..10).map(|_| tree.new_leaf_with_context(flex(style()), ()).unwrap()).collect();
        let root = Style { size: sized(100.0, 100.0), ..style() };
        let root = tree.new_with_children(root, &children).unwrap();
        layout(&mut tree, root);
        tree
    });
    measure("Align stretch in undefined axis", || {
        let mut tree = Tree::new();
        let child = Style { size: Size { width: auto(), height: length(20.0) }, ..style() };
        let children: Vec<_> =
            (0..10).map(|_| tree.new_leaf_with_context(child.clone(), ()).unwrap()).collect();
        let root = tree.new_with_children(style(), &children).unwrap();
        layout(&mut tree, root);
        tree
    });
    measure("Nested flex", || {
        let mut tree = Tree::new();
        let children: Vec<_> = (0..10)
            .map(|_| {
                let grandchildren: Vec<_> =
                    (0..10).map(|_| tree.new_leaf_with_context(flex(style()), ()).unwrap()).collect();
                tree.new_with_children(flex(style()), &grandchildren).unwrap()
            })
            .collect();
        let root = tree.new_with_children(style(), &children).unwrap();
        layout(&mut tree, root);
        tree
    });
    measure("Huge nested layout", || {
        let mut tree = Tree::new();
        let children = huge(&mut tree, 0);
        let root = tree.new_with_children(style(), &children).unwrap();
        layout(&mut tree, root);
        tree
    });

    let mut tree = Tree::new();
    let children = huge(&mut tree, 0);
    let root = tree.new_with_children(style(), &children).unwrap();
    layout(&mut tree, root);
    let mut leaf = root;
    while let Some(child) = tree.children(leaf).unwrap().get(5) {
        leaf = *child;
    }
    let mut width = 10.0;
    measure("Change one node of the huge layout", || {
        width = 21.0 - width;
        let style = Style { size: sized(width, 10.0), ..tree.style(leaf).unwrap().clone() };
        tree.set_style(leaf, style).unwrap();
        layout(&mut tree, root);
        tree.layout(root).unwrap().size.width
    });
}
