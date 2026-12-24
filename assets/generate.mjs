// Draws the logo and the charts again. Run it after `node bench/run.mjs`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { barChart, pixels, save, saveThemes, social, svg } from "./draw.mjs";

const dir = import.meta.dirname;

// Rust's crab, doing yoga. `W` are its closed eyes.
const crab = [
  "........X........",
  ".......XXX.......",
  "......X...X......",
  ".....X.....X.....",
  "....X.......X....",
  "...X..XXXXX..X...",
  "...X.XXXXXXX.X...",
  "...XXXWWXWWXXX...",
  ".....XXXXXXX.....",
  "......XXXXX......",
  "..XXXXX.X.XXXXX..",
  ".XX...XXXXX...XX.",
];
const colors = ["#7c5cff", "#6b6bff", "#5a7bff", "#4a8bff", "#399bff", "#28abff", "#18bbf5", "#10c5dd", "#0ccfc5", "#0ad6b0", "#0adf9c", "#12e588"];
const color = (character, _, y) => (character === "W" ? "#0d1117" : colors[y]);
save(join(dir, "icon.svg"), svg(512, 512, "yoga-layout-rs", `<rect width="512" height="512" rx="104" fill="#0d1117"/>\n${pixels(crab, 25, 43.5, 106, color)}`));

const { cases } = JSON.parse(readFileSync(join(dir, "../bench/results.json"), "utf8"));
const label = (time) => (time < 1000 ? `${Number(time.toPrecision(3))} µs` : `${Number((time / 1000).toPrecision(3))} ms`);
const group = (name, title) => {
  const { microseconds } = cases.find((one) => one.name === name);
  const bars = Object.entries(microseconds)
    .sort(([, a], [, b]) => b - a)
    .map(([engine, value]) => ({ name: engine, value, label: label(value), isOurs: engine === "yoga-layout-rs" }));
  return { title, note: `${(microseconds["Yoga (C++)"] / microseconds["yoga-layout-rs"]).toFixed(1)}× as fast as Yoga in C++`, bars };
};
saveThemes(dir, "speed", (theme) =>
  barChart(theme, {
    title: "Calculating a layout",
    subtitle: "Cases from Yoga's own benchmark, including creating the nodes",
    groups: [
      group("Nested flex", "110 nodes that share the space"),
      group("Huge nested layout", "11,110 nodes, five levels deep"),
      group("Change one node of the huge layout", "Changing one of them, and calculating again"),
    ],
    caption: "Yoga 3.2.1 with link-time optimization, taffy 0.17. Windows 11, i7-12700H. Shorter is better.",
  }),
);
const lines = ["Yoga in pure Rust. The layout", "engine of React Native and Ink,", "with exactly the same results."];
save(join(dir, "social.svg"), social({ rows: crab, color, name: "yoga-layout-rs", lines, facts: "2–6× as fast as the C++ version" }));
