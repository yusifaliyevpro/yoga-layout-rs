# AGENTS.md

Pure Rust port of Yoga 3.2.1, published as `yoga-layout-rs` and imported as `yoga_layout`. The rule for
everything here: **the results are the same as Yoga's**, down to the last bit of a float.

## Layout of the code

- `src/tree.rs`: `Tree`, which owns the nodes, their setters, and what is dirty.
- `src/style.rs`: style properties, and how edges and percentages resolve.
- `src/config.rs`: settings of a tree, and Yoga's errata.
- `src/layout.rs`: results, and the measurements cached between passes.
- `src/algorithm/`: `mod.rs` (entry, caching, sizes), `flex.rs` (the flexbox steps), `absolute.rs`,
  `cache.rs` and `rounding.rs`. They follow `yoga/algorithm/*.cpp`, so read those first.
- `tests/compare.rs`: replays `tests/data/*.jsonl`, which the scripts in `oracle/` record from the real Yoga.
- `tests/behavior.rs`: Yoga's handwritten tests that check more than layouts.
- `oracle/`: Node scripts around the real Yoga. `oracle/setup.sh` installs it.
- `bench/`: compares the speed with Yoga and taffy. A crate of its own, outside of the package.

## Commands

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt

oracle/setup.sh                    # once: the real Yoga, and its sources
node oracle/gen-tests.mjs          # record Yoga's own tests (--list shows those that need a Rust test)
node oracle/gen-random.mjs         # record the random trees in tests/data
node bench/run.mjs                 # compare speeds, writes bench/results.json (needs CMake and a C++ compiler)
node assets/generate.mjs           # draw the charts and the logo again
```

Compare many new random trees after every change to the algorithm:

```bash
node oracle/gen-random.mjs 20000 7 target/random.jsonl
YOGA_LAYOUT_CASES=target/random.jsonl cargo test --profile compare --test compare
```

### Test-driven development

- **Bugs:** first write a test that reproduces the bug, and see it fail for the right reason. Then fix it, and see the test
  pass.
- **Features and optimizations:** first implement them, then write tests for them in the same pull request. For an
  optimization, measure before and after, and make sure that a test fails when its shortcut is wrong.
- When a random tree finds a mistake, copy its line from `target/random.jsonl` to `tests/data/special.jsonl`.
- Run all checks at the end, so that everything else stays green.

## Rules

- No `unsafe`, no dependencies.
- Never change an expected value to make a test pass. A difference is a bug here, unless Yoga depends on the
  order of calls. Those cases are listed in the readme.
- The order of float operations matters. Keep Yoga's, also where another one looks simpler.
- Comments are short and say why, not what.
- Everything public has documentation.

## Releases

Raise `version` in `Cargo.toml` and open a pull request. When it is merged and CI passed, `publish.yml`
publishes to crates.io, and creates the tag and the GitHub release. The notes are generated from the pull requests, so
give them titles that read well there. There is no changelog file.

- CI runs once for each merge. Its last job starts `publish.yml` if the version is new, which checks that this CI run passed
  for this very commit. `workflow_run` would be simpler, but crates.io doesn't trust it.
- Nothing is published before the environment `crates-io` is approved on GitHub.
- Actions are pinned to exact commits, with the version behind them. Change both together.
