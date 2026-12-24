//! What all benchmark programs share. The cases are those of Yoga's own benchmark, in
//! `benchmark/YGBenchmark.c`, and one that changes a single node of a large tree.

use std::hint::black_box;
use std::time::{Duration, Instant};

/// Run something for a while, and print its median time in microseconds.
pub fn measure<T>(name: &str, mut run: impl FnMut() -> T) {
    let warm_up = Instant::now();
    while warm_up.elapsed() < Duration::from_millis(100) {
        black_box(run());
    }
    let start = Instant::now();
    let mut times = Vec::new();
    while start.elapsed() < Duration::from_millis(400) {
        let start = Instant::now();
        black_box(run());
        times.push(start.elapsed());
    }
    times.sort();
    println!("{name}\t{}", times[times.len() / 2].as_nanos() as f64 / 1000.0);
}
