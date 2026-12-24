<p align="center">
  <img src="https://raw.githubusercontent.com/yusifaliyevpro/yoga-layout-rs/main/assets/icon.svg" alt="A crab doing yoga" width="140">
</p>
<h1 align="center">yoga-layout-rs</h1>
<p align="center">
  <strong>Yoga in pure Rust. Exactly the same layouts, without C++.</strong>
</p>
<p align="center">
  <a href="https://crates.io/crates/yoga-layout-rs"><img src="https://img.shields.io/crates/v/yoga-layout-rs?color=0adf9c" alt="crates.io"></a>
  <a href="https://docs.rs/yoga-layout-rs"><img src="https://img.shields.io/docsrs/yoga-layout-rs" alt="docs.rs"></a>
  <a href="https://github.com/yusifaliyevpro/yoga-layout-rs/actions/workflows/ci.yml"><img src="https://github.com/yusifaliyevpro/yoga-layout-rs/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

[Yoga](https://yogalayout.dev) is the flexbox engine of React Native and [Ink](https://github.com/vadimdemedes/ink). This is
a complete port of version 3.2.1, with no `unsafe` code and no dependencies.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/yusifaliyevpro/yoga-layout-rs/main/assets/speed-dark.svg">
  <img src="https://raw.githubusercontent.com/yusifaliyevpro/yoga-layout-rs/main/assets/speed-light.svg" alt="Layouts take between a half and a sixth of the time of Yoga in C++, and less than with taffy">
</picture>
</p>

```rust
use yoga_layout::{Dimension, Direction, Edge, FlexDirection, Length, Size, Tree};

let mut tree = Tree::new();
let root = tree.new_node();
tree.set_flex_direction(root, FlexDirection::Row);
tree.set_dimension(root, Dimension::Width, Length::Points(100.0));
tree.set_padding(root, Edge::All, Length::Points(10.0));

let sidebar = tree.new_node();
tree.set_dimension(sidebar, Dimension::Width, Length::Percent(25.0));
tree.insert_child(root, sidebar, 0);

let content = tree.new_node();
tree.set_flex_grow(content, Some(1.0));
tree.set_dimension(content, Dimension::Height, Length::Points(40.0));
tree.insert_child(root, content, 1);

// NaN means that there is no limit. The closure measures text; there is none here.
tree.calculate_layout(root, f32::NAN, f32::NAN, Direction::Ltr, &mut |_, _, _, _, _| Size::default());

let layout = tree.layout(content);
assert_eq!([layout.left(), layout.top()], [30.0, 10.0]);
assert_eq!([layout.width(), layout.height()], [60.0, 40.0]);
```

```sh
cargo add yoga-layout-rs
```

## Why another layout engine?

Use it when layouts have to be **the same as Yoga's**: to port something from React Native or Ink, or to
calculate on a server what a phone will show.

- [`taffy`](https://crates.io/crates/taffy) is the better choice for a new project that wants CSS as browsers do
  it, with grid and block layout. It gives other results than Yoga in many cases.
- [`yoga`](https://crates.io/crates/yoga) are bindings for the C++ code. They need a C++ compiler, and a C++
  toolchain for each target.

## Speed

| Case from [Yoga's benchmark](https://github.com/facebook/yoga/blob/v3.2.1/benchmark/YGBenchmark.c) | yoga-layout-rs | Yoga (C++) | taffy   | yoga-layout (npm) |
| -------------------------------------------------------------------------------------------------- | -------------- | ---------- | ------- | ----------------- |
| Stack with flex                                                                                    | 2.9 µs         | 11.9 µs    | 3.8 µs  | 43.6 µs           |
| Align stretch in undefined axis                                                                    | 3.4 µs         | 9.6 µs     | 4.9 µs  | 44.3 µs           |
| Nested flex                                                                                        | 44.5 µs        | 254 µs     | 94 µs   | 732 µs            |
| Huge nested layout                                                                                 | 6.98 ms        | 12.7 ms    | 14.5 ms | 47.7 ms           |
| Change one node of the huge layout                                                                 | 282 µs         | 895 µs     | 606 µs  | 1.31 ms           |

Medians on Windows 11 with an i7-12700H. Yoga is built with MSVC and link-time optimization, and every program creates,
calculates and frees the nodes. The last case only changes a width and calculates again. Run `node bench/run.mjs` in the
repository to measure it on your computer.

## How do you know that it's the same?

The tests compare it with the real Yoga 3.2.1:

- **Yoga's own tests.** All 531 generated ones that Yoga runs, and 116 of the 180 handwritten ones. The rest is
  about cloning trees and other parts of the C++ API that don't exist here.
- **Random trees.** 500 of them are in the repository, edited and laid out several times to exercise the
  caches. CI records 20,000 new ones from the real Yoga every time, with every style property and setting.

Positions and sizes have to be equal, not just close.

## What it can do

Everything that Yoga 3.2.1 can: all style properties, right-to-left text, `display: contents`, percentages,
aspect ratios, `box-sizing`, gaps, absolute and static positions, measure and baseline functions, rounding to
physical pixels, web defaults, errata, and caches that only calculate what changed.

A few things look different:

| Yoga                                    | Here                                                                                                        |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Nodes are pointers                      | A `Tree` owns the nodes, and `NodeId`s refer to them                                                        |
| A config for each node                  | A `Config` for the whole tree                                                                               |
| Measure function on the node            | `set_measured` on the node, and one closure for the tree that borrows whatever it needs                     |
| `YGNodeStyleSetWidthPercent(node, 50)`  | `set_dimension(node, Dimension::Width, Length::Percent(50.0))`                                              |
| Cloning trees, context, logger, events  | Left out. `NodeId::index` helps to keep your own data for each node                                         |
| `display` changes to `contents` later   | Works. Yoga only looks at it when a child is inserted, and calculates a wrong layout until then             |

## Rewritten by AI

Most of this was rewritten from C++ by Claude Opus 5.6, in its High and Extra High modes, and directed by me.
That is why it relies on comparisons with the real Yoga instead of on careful reading alone: they check the code
regardless of who wrote it.

## License

[MIT](https://github.com/yusifaliyevpro/yoga-layout-rs/blob/main/LICENSE), like Yoga itself.
