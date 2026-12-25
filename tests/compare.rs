//! Compares layouts with the ones Yoga 3.2.1 computed for the same trees.
//!
//! `yoga-tests.jsonl` holds Yoga's own generated tests and `random.jsonl` random trees that are
//! edited and laid out several times. `special.jsonl` holds trees that found mistakes before. Set
//! `YOGA_LAYOUT_CASES` to check another file.

use std::collections::HashMap;

use serde_json::Value;
use yoga_layout::{
    Align, BoxSizing, Config, Dimension, Direction, Display, Edge, Errata, FlexDirection, Gutter, Justify,
    Length, MeasureMode, NodeId, Overflow, PositionType, Size, Tree, Wrap,
};

fn pick<T: Copy>(values: &[T], index: &Value) -> T {
    values[index.as_u64().unwrap() as usize]
}

const ALIGNS: [Align; 9] = [
    Align::Auto,
    Align::FlexStart,
    Align::Center,
    Align::FlexEnd,
    Align::Stretch,
    Align::Baseline,
    Align::SpaceBetween,
    Align::SpaceAround,
    Align::SpaceEvenly,
];
const EDGES: [Edge; 9] = [
    Edge::Left,
    Edge::Top,
    Edge::Right,
    Edge::Bottom,
    Edge::Start,
    Edge::End,
    Edge::Horizontal,
    Edge::Vertical,
    Edge::All,
];

fn length(value: &Value) -> Length {
    match value {
        Value::Null => Length::Undefined,
        Value::String(s) if s == "auto" => Length::Auto,
        Value::String(s) => Length::percent(s.trim_end_matches('%').parse().unwrap()),
        value => Length::points(value.as_f64().unwrap() as f32),
    }
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(|value| value as f32)
}

/// The measure functions of Yoga's C++ tests, by name.
fn measure_like_yoga(
    name: &str,
    width: f32,
    width_mode: MeasureMode,
    height: f32,
    height_mode: MeasureMode,
) -> Option<Size> {
    let is_free = |mode| mode == MeasureMode::Undefined;
    let max = |size, mode| if is_free(mode) { 10.0 } else { size };
    let min = |size, mode| if is_free(mode) || size > 10.0 { 10.0 } else { size };
    let (width, height) = match name {
        "_measure" => (10.0, 10.0),
        "_measure1" => (42.0, 50.0),
        "_measure2" => (279.0, 126.0),
        "_measure_90_10" => (90.0, 10.0),
        "_measure_100_100" => (100.0, 100.0),
        "_measure_84_49" => (84.0, 49.0),
        "_measure_assert_negative" => {
            assert!(!(width < 0.0 || height < 0.0));
            (0.0, 0.0)
        }
        "_measure_half_width_height" => (width / 2.0, height / 2.0),
        "_measureMax" => (max(width, width_mode), max(height, height_mode)),
        "_measureMin" => (min(width, width_mode), min(height, height_mode)),
        "_simulate_wrapping_text" if is_free(width_mode) || width >= 68.0 => (68.0, 16.0),
        "_simulate_wrapping_text" => (50.0, 32.0),
        "_measureFloor" => (10.2, 10.2),
        "_measureCeil" => (10.5, 10.5),
        "_measureFractial" => (0.5, 0.5),
        _ => return None,
    };
    Some(Size { width, height })
}

/// Yoga's test measure function: ten points per character, wrapping at spaces.
fn measure_words(
    text: &str,
    width: f32,
    width_mode: MeasureMode,
    height: f32,
    height_mode: MeasureMode,
) -> Size {
    const CHAR: f32 = 10.0;
    let text_width = text.len() as f32 * CHAR;
    let words = || text.split(' ').map(|word| word.len() as f32 * CHAR);
    let measured_width = match width_mode {
        MeasureMode::Exactly => width,
        MeasureMode::AtMost => width.min(text_width),
        MeasureMode::Undefined => text_width,
    };
    let content_height = || {
        if text_width <= measured_width {
            return CHAR;
        }
        let max_line = words().fold(measured_width, f32::max);
        let (mut lines, mut current) = (1.0, 0.0);
        for word in words() {
            if word > max_line {
                lines += if current > 0.0 { 2.0 } else { 1.0 };
                current = 0.0;
            } else if current + word <= max_line {
                current += CHAR + word;
            } else {
                lines += 1.0;
                current = CHAR + word;
            }
        }
        (if current == 0.0 { lines - 1.0 } else { lines }) * CHAR
    };
    let measured_height = match height_mode {
        MeasureMode::Exactly => height,
        MeasureMode::AtMost => height.min(content_height()),
        MeasureMode::Undefined => content_height(),
    };
    Size { width: measured_width, height: measured_height }
}

fn run(case: &Value) -> Result<(), String> {
    let mut tree = Tree::new();
    let mut ids: Vec<NodeId> = (0..case["nodes"].as_u64().unwrap()).map(|_| tree.new_node()).collect();
    let mut texts: HashMap<NodeId, String> = HashMap::new();
    let mut layouts = 0;
    let mut measure_count = 0;

    for step in case["steps"].as_array().unwrap() {
        let step = step.as_array().unwrap();
        let id = ids[step[0].as_u64().unwrap() as usize];
        let args = &step[2..];
        match step[1].as_str().unwrap() {
            "setConfig" => {
                let scale = number(&args[0]).unwrap();
                let errata = [
                    Errata::STRETCH_FLEX_BASIS,
                    Errata::ABSOLUTE_POSITION_WITHOUT_INSETS_EXCLUDES_PADDING,
                    Errata::ABSOLUTE_PERCENT_AGAINST_INNER_SIZE,
                ];
                let bits = args[2].as_u64().unwrap();
                let errata = errata.into_iter().enumerate().filter(|(bit, _)| bits >> bit & 1 == 1);
                tree.set_config(Config {
                    point_scale_factor: scale,
                    use_web_defaults: args[1].as_bool().unwrap(),
                    errata: errata.fold(Errata::NONE, |all, (_, one)| all | one),
                    web_flex_basis: args[3].as_bool().unwrap(),
                });
                // Nodes start with other defaults then.
                if layouts == 0 && args[1] == true {
                    ids = ids.iter().map(|_| tree.new_node()).collect();
                }
            }
            "setAlwaysFormsContainingBlock" => {
                tree.set_always_forms_containing_block(id, args[0].as_bool().unwrap());
            }
            "setIsReferenceBaseline" => tree.set_reference_baseline(id, args[0].as_bool().unwrap()),
            "setMeasure" => {
                tree.set_measured(id, true);
                texts.insert(id, args[0].as_str().unwrap().to_owned());
            }
            "expectMeasureCount" => {
                if args[0] != measure_count {
                    return Err(format!("measured {measure_count} times instead of {}", args[0]));
                }
            }
            "setBaselineToMiddle" => tree.set_has_baseline(id, true),
            "expect" => {
                let layout = tree.layout(id);
                let actual = match args[0].as_str().unwrap() {
                    "Left" => layout.left(),
                    "Top" => layout.top(),
                    "Width" => layout.width(),
                    "Height" => layout.height(),
                    other => panic!("unknown value {other}"),
                };
                if (actual - number(&args[1]).unwrap()).abs() > 1e-4 {
                    return Err(format!("node {}: expected {} {}, got {actual}", step[0], args[0], args[1]));
                }
            }
            "setText" => {
                texts.insert(id, args[0].as_str().unwrap().to_owned());
                tree.set_measured(id, true);
            }
            "insertChild" => {
                tree.insert_child(
                    id,
                    ids[args[0].as_u64().unwrap() as usize],
                    args[1].as_u64().unwrap() as usize,
                );
            }
            "removeChild" => tree.remove_child(id, ids[args[0].as_u64().unwrap() as usize]),
            "setWidth" => tree.set_dimension(id, Dimension::Width, length(&args[0])),
            "setHeight" => tree.set_dimension(id, Dimension::Height, length(&args[0])),
            "setMinWidth" => tree.set_min_dimension(id, Dimension::Width, length(&args[0])),
            "setMinHeight" => tree.set_min_dimension(id, Dimension::Height, length(&args[0])),
            "setMaxWidth" => tree.set_max_dimension(id, Dimension::Width, length(&args[0])),
            "setMaxHeight" => tree.set_max_dimension(id, Dimension::Height, length(&args[0])),
            "setFlexDirection" => tree.set_flex_direction(
                id,
                pick(
                    &[
                        FlexDirection::Column,
                        FlexDirection::ColumnReverse,
                        FlexDirection::Row,
                        FlexDirection::RowReverse,
                    ],
                    &args[0],
                ),
            ),
            "setFlexWrap" => {
                tree.set_flex_wrap(id, pick(&[Wrap::NoWrap, Wrap::Wrap, Wrap::WrapReverse], &args[0]))
            }
            "setFlex" => tree.set_flex(id, number(&args[0])),
            "setFlexGrow" => tree.set_flex_grow(id, number(&args[0])),
            "setFlexShrink" => tree.set_flex_shrink(id, number(&args[0])),
            "setFlexBasis" => tree.set_flex_basis(id, length(&args[0])),
            "setJustifyContent" => tree.set_justify_content(
                id,
                pick(
                    &[
                        Justify::FlexStart,
                        Justify::Center,
                        Justify::FlexEnd,
                        Justify::SpaceBetween,
                        Justify::SpaceAround,
                        Justify::SpaceEvenly,
                    ],
                    &args[0],
                ),
            ),
            "setAlignItems" => tree.set_align_items(id, pick(&ALIGNS, &args[0])),
            "setAlignSelf" => tree.set_align_self(id, pick(&ALIGNS, &args[0])),
            "setAlignContent" => tree.set_align_content(id, pick(&ALIGNS, &args[0])),
            "setMargin" => tree.set_margin(id, pick(&EDGES, &args[0]), length(&args[1])),
            "setPadding" => tree.set_padding(id, pick(&EDGES, &args[0]), length(&args[1])),
            "setBorder" => tree.set_border(id, pick(&EDGES, &args[0]), number(&args[1]).unwrap()),
            "setPosition" => tree.set_position(id, pick(&EDGES, &args[0]), length(&args[1])),
            "setPositionAuto" => tree.set_position(id, pick(&EDGES, &args[0]), Length::Auto),
            "setGap" => tree.set_gap(
                id,
                pick(&[Gutter::Column, Gutter::Row, Gutter::All], &args[0]),
                length(&args[1]),
            ),
            "setPositionType" => tree.set_position_type(
                id,
                pick(&[PositionType::Static, PositionType::Relative, PositionType::Absolute], &args[0]),
            ),
            "setDisplay" => {
                tree.set_display(id, pick(&[Display::Flex, Display::None, Display::Contents], &args[0]))
            }
            "setBoxSizing" => {
                tree.set_box_sizing(id, pick(&[BoxSizing::BorderBox, BoxSizing::ContentBox], &args[0]))
            }
            "setOverflow" => {
                tree.set_overflow(
                    id,
                    pick(&[Overflow::Visible, Overflow::Hidden, Overflow::Scroll], &args[0]),
                );
            }
            "setAspectRatio" => tree.set_aspect_ratio(id, number(&args[0])),
            "calculateLayout" => {
                layouts += 1;
                let direction = pick(&[Direction::Inherit, Direction::Ltr, Direction::Rtl], &args[2]);
                let [width, height] = [&args[0], &args[1]].map(|size| number(size).unwrap_or(f32::NAN));
                tree.calculate_layout_with_baseline(
                    id,
                    width,
                    height,
                    direction,
                    &mut |id, w, wm, h, hm| {
                        measure_count += 1;
                        measure_like_yoga(&texts[&id], w, wm, h, hm)
                            .unwrap_or_else(|| measure_words(&texts[&id], w, wm, h, hm))
                    },
                    &mut |_, _, height| height / 2.0,
                );
            }
            "expectLayout" => {
                for expected in args {
                    let is_new = expected[5].as_bool().unwrap();
                    let expected: Vec<f32> = expected.as_array().unwrap()[..5]
                        .iter()
                        .map(|n| number(n).unwrap_or(f32::NAN))
                        .collect();
                    let id = ids[expected[0] as usize];
                    if tree.has_new_layout(id) != is_new {
                        return Err(format!("layout {layouts}, node {}: new layout? {is_new}", expected[0]));
                    }
                    tree.mark_layout_seen(id);
                    let layout = tree.layout(id);
                    let actual = [layout.left(), layout.top(), layout.width(), layout.height()];
                    if actual.iter().zip(&expected[1..]).any(|(a, e)| a != e && !(a.is_nan() && e.is_nan())) {
                        return Err(format!(
                            "layout {layouts}, node {}: expected {:?}, got {actual:?}",
                            expected[0],
                            &expected[1..]
                        ));
                    }
                }
            }
            other => panic!("unknown step {other}"),
        }
    }
    Ok(())
}

fn check(path: &str) {
    let cases = std::fs::read_to_string(path).unwrap();
    let mut failures = Vec::new();
    let mut total = 0;
    for line in cases.lines() {
        total += 1;
        let case: Value = serde_json::from_str(line).unwrap();
        let result = std::panic::catch_unwind(|| run(&case)).unwrap_or_else(|_| Err("panicked".to_owned()));
        if let Err(error) = result {
            failures.push((
                case["steps"].as_array().unwrap().len(),
                format!("{}: {error}\n  {}", case["name"], case["steps"]),
            ));
        }
    }
    failures.sort();
    let shortest: Vec<&str> = failures.iter().take(5).map(|(_, failure)| failure.as_str()).collect();
    assert!(failures.is_empty(), "{} of {total} trees differ:\n{}", failures.len(), shortest.join("\n"));
    assert!(total > 0);
}

#[test]
fn passes_yogas_own_tests() {
    check(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/yoga-tests.jsonl"));
}

#[test]
fn matches_yoga_on_special_trees() {
    check(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/special.jsonl"));
}

#[test]
fn matches_yoga_on_random_trees() {
    let path = std::env::var("YOGA_LAYOUT_CASES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/random.jsonl").to_owned());
    check(&path);
}
