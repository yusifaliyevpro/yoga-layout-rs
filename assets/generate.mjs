// Draws the logo and the charts again. Run it after `node bench/run.mjs`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { list, panels, pixels, save, saveThemes, social, svg } from "./draw.mjs";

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
const label = (time) => (time < 1000 ? `${time < 10 ? time.toFixed(1) : Math.round(time)} µs` : `${(time / 1000).toFixed(1)} ms`);
const panel = (name, title) => {
  const { microseconds } = cases.find((one) => one.name === name);
  const bars = [
    ["yoga-layout-rs", "yoga-layout-rs"],
    ["taffy", "taffy"],
    ["Yoga (C++)", "Yoga, C++"],
    ["yoga-layout (npm)", "Yoga, npm"],
  ].map(([key, shown]) => ({ name: shown, value: microseconds[key], label: label(microseconds[key]), isOurs: key === "yoga-layout-rs" }));
  const factor = microseconds["Yoga (C++)"] / microseconds["yoga-layout-rs"];
  return { title, result: `${factor < 10 ? factor.toFixed(1) : Math.round(factor)}×`, word: "vs. C++", bars };
};
const speed = [
  panel("Nested flex", "Layout of 110 nodes"),
  panel("Huge nested layout", "Layout of 11,110 nodes"),
  panel("Change one node of the huge layout", "Change one node"),
];
save(
  join(dir, "speed.svg"),
  list({
    title: "Calculating a layout",
    subtitle: "Cases from Yoga's own benchmark, including creating the nodes",
    accent: "#10c48b",
    groups: speed.map(({ title, result, bars }, index) => ({
      title: ["110 nodes that share the space", "11,110 nodes, five levels deep", "Changing one of them, and calculating again"][index],
      note: `${result} as fast as Yoga in C++`,
      bars: bars.toSorted((a, b) => b.value - a.value),
    })),
    caption: "Yoga 3.2.1 with link-time optimization, taffy 0.17. Windows 11, i7-12700H. Shorter is better.",
  }),
);
saveThemes(dir, "speed", (theme) =>
  panels(theme, { accent: "#0fbf86", glow: [colors[0], colors[11]], panels: speed, caption: "Cases from Yoga's own benchmark. Windows 11, i7-12700H." }),
);
const lines = ["Yoga in pure Rust. The layout", "engine of React Native and Ink,", "with exactly the same results."];
save(join(dir, "social.svg"), social({ rows: crab, color, name: "yoga-layout-rs", lines, facts: "3–6× as fast as the C++ version" }));
