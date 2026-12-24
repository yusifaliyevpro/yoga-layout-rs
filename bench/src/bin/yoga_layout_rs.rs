use yoga_layout::{Dimension, Direction, FlexDirection, Length, MeasureMode, NodeId, Size, Tree};
use yoga_layout_bench::measure;

fn layout(tree: &mut Tree, root: NodeId) {
    tree.calculate_layout(root, f32::NAN, f32::NAN, Direction::Ltr, &mut |_, width, width_mode, height, height_mode| {
        let fill = |size, mode| if mode == MeasureMode::Undefined { 10.0 } else { size };
        Size { width: fill(width, width_mode), height: fill(height, height_mode) }
    });
}

fn size(tree: &mut Tree, id: NodeId, width: f32, height: f32) {
    tree.set_dimension(id, Dimension::Width, Length::Points(width));
    tree.set_dimension(id, Dimension::Height, Length::Points(height));
}

fn huge(tree: &mut Tree, parent: NodeId, depth: u32) {
    for _ in 0..10 {
        let child = tree.new_node();
        if depth % 2 == 1 {
            tree.set_flex_direction(child, FlexDirection::Row);
        }
        tree.set_flex_grow(child, Some(1.0));
        size(tree, child, 10.0, 10.0);
        tree.insert_child(parent, child, 0);
        if depth < 3 {
            huge(tree, child, depth + 1);
        }
    }
}

fn main() {
    measure("Stack with flex", || {
        let mut tree = Tree::new();
        let root = tree.new_node();
        size(&mut tree, root, 100.0, 100.0);
        for _ in 0..10 {
            let child = tree.new_node();
            tree.set_measured(child, true);
            tree.set_flex(child, Some(1.0));
            tree.insert_child(root, child, 0);
        }
        layout(&mut tree, root);
        tree
    });
    measure("Align stretch in undefined axis", || {
        let mut tree = Tree::new();
        let root = tree.new_node();
        for _ in 0..10 {
            let child = tree.new_node();
            tree.set_dimension(child, Dimension::Height, Length::Points(20.0));
            tree.set_measured(child, true);
            tree.insert_child(root, child, 0);
        }
        layout(&mut tree, root);
        tree
    });
    measure("Nested flex", || {
        let mut tree = Tree::new();
        let root = tree.new_node();
        for _ in 0..10 {
            let child = tree.new_node();
            tree.set_flex(child, Some(1.0));
            tree.insert_child(root, child, 0);
            for _ in 0..10 {
                let grandchild = tree.new_node();
                tree.set_measured(grandchild, true);
                tree.set_flex(grandchild, Some(1.0));
                tree.insert_child(child, grandchild, 0);
            }
        }
        layout(&mut tree, root);
        tree
    });
    measure("Huge nested layout", || {
        let mut tree = Tree::new();
        let root = tree.new_node();
        huge(&mut tree, root, 0);
        layout(&mut tree, root);
        tree
    });

    let mut tree = Tree::new();
    let root = tree.new_node();
    huge(&mut tree, root, 0);
    layout(&mut tree, root);
    let mut leaf = root;
    while let Some(child) = tree.children(leaf).get(5) {
        leaf = *child;
    }
    let mut width = 10.0;
    measure("Change one node of the huge layout", || {
        width = 21.0 - width;
        tree.set_dimension(leaf, Dimension::Width, Length::Points(width));
        layout(&mut tree, root);
        tree.layout(root).width()
    });
}
