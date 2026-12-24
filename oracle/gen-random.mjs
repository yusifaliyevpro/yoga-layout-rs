// Lays out random trees with the real Yoga, editing and laying them out again to exercise its caches.
// Usage: node gen-random.mjs [cases] [seed] [output file]
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRandom } from "./random.mjs";
import { Recording } from "./recorder.mjs";

const [count = 500, seed = 1, output = join(import.meta.dirname, "../tests/data/random.jsonl")] = process.argv.slice(2);
const { int, pick, chance, next } = createRandom(Number(seed));

const texts = ["hi", "hello world", "a longer piece of text that wraps", "supercalifragilistic word", "x", "one two three four five six"];
const size = () => pick([int(0, 12), int(0, 60), int(0, 60) + 0.5, `${int(0, 120)}%`, `${int(1, 3) * 33.3}%`, "auto"]);
const length = () => pick([int(0, 8), int(0, 8), int(0, 4), 1.5, `${int(0, 40)}%`]);
const factor = () => pick([0, 1, 1, 2, 0.5, 0.2, undefined]);

// Weighted towards what Ink sets, with everything else it could reach mixed in.
const styles = [
  (n) => n.setWidth(size()),
  (n) => n.setHeight(size()),
  (n) => n.setMinWidth(pick([int(0, 40), `${int(0, 80)}%`, undefined])),
  (n) => n.setMinHeight(pick([int(0, 40), `${int(0, 80)}%`, undefined])),
  (n) => n.setMaxWidth(pick([int(0, 60), `${int(0, 100)}%`, undefined])),
  (n) => n.setMaxHeight(pick([int(0, 60), `${int(0, 100)}%`, undefined])),
  (n) => n.setFlexDirection(int(0, 3)),
  (n) => n.setFlexDirection(int(0, 3)),
  (n) => n.setFlexWrap(int(0, 2)),
  (n) => n.setFlexGrow(factor()),
  (n) => n.setFlexShrink(factor()),
  (n) => n.setFlexBasis(size()),
  (n) => n.setJustifyContent(int(0, 5)),
  (n) => n.setAlignItems(int(1, 5)),
  (n) => n.setAlignSelf(int(0, 5)),
  (n) => n.setAlignContent(int(1, 8)),
  (n) => n.setMargin(int(0, 8), chance(0.12) ? "auto" : chance(0.15) ? -int(1, 5) : length()),
  (n) => n.setPadding(int(0, 8), length()),
  (n) => n.setBorder(int(0, 8), int(0, 2)),
  (n) => n.setGap(int(0, 2), length()),
  (n) => n.setPosition(int(0, 8), pick([int(-6, 12), `${int(0, 60)}%`])),
  (n) => n.setPositionType(pick([0, 1, 2, 2])),
  (n) => n.setDisplay(chance(0.6) ? 1 : 0),
  (n) => n.setAspectRatio(pick([1, 2, 0.5, 1.7, undefined])),
  (n) => n.setOverflow(int(0, 2)),
];
// Yoga counts these children only when they are inserted, and lays out wrongly if they change later.
const useContents = (node) => {
  const { parent } = node;
  const index = parent?.children.indexOf(node);
  parent?.removeChild(node);
  node.setDisplay(2);
  parent?.insertChild(node, index);
};
// What Ink doesn't use.
const rare = [
  useContents,
  useContents,
  (n) => n.setDisplay(0),
  (n) => n.setIsReferenceBaseline(chance(0.7)),
  (n) => {
    n.setPositionType(0);
    n.setAlwaysFormsContainingBlock(chance(0.8));
  },
  (n) => n.setBoxSizing(int(0, 1)),
  (n) => n.setFlex(pick([1, 2, -1, 0, undefined])),
  (n) => n.setAlignItems(5),
];
const config = () => ({
  scale: pick([1, 1, 2, 3, 0, 1.5]),
  errata: pick([0, 0, 1, 2, 4, 7, 2147483646]),
  webFlexBasis: chance(0.25),
});
let usesRare = false;
const style = (node, amount) => {
  for (let i = 0; i < amount; i++) pick(usesRare && chance(0.25) ? rare : styles)(node);
};

const lines = [];
for (let i = 0; i < Number(count); i++) {
  const recording = new Recording();
  const nodes = [];
  usesRare = i % 2 === 1;
  const web = usesRare && chance(0.3);
  if (usesRare) recording.setConfig({ ...config(), web });
  const add = (depth) => {
    const node = recording.createNode();
    nodes.push(node);
    style(node, int(0, 5));
    if (depth > 0 && chance(0.35)) {
      node.isText = true;
      node.setText(pick(texts));
    } else if (depth < 4) {
      for (let n = int(depth === 0 ? 1 : 0, 4); n > 0; n--) node.insertChild(add(depth + 1), node.children.length);
    }
    return node;
  };
  const root = add(0);
  const layout = () => {
    const available = () => (chance(0.4) ? undefined : int(1, 120));
    root.calculateLayout(available(), available(), chance(0.8) ? 1 : 2);
  };
  // Like Ink, most trees get a fixed width.
  if (chance(0.7)) root.setWidth(int(10, 120));
  layout();
  for (let edits = int(0, 4); edits > 0; edits--) {
    const node = pick(nodes);
    if (usesRare && chance(0.15)) recording.setConfig({ ...config(), web });
    if (node !== root && chance(0.15)) {
      const parent = nodes.find((n) => n.children.includes(node));
      parent?.removeChild(node);
      const target = parent && chance(0.6) ? parent : null;
      if (target) target.insertChild(node, int(0, target.children.length));
    } else {
      style(node, int(1, 2));
    }
    layout();
  }
  lines.push(JSON.stringify({ name: `random ${i}`, ...recording.toJSON() }));
  recording.free();
}
writeFileSync(output, `${lines.join("\n")}\n`);
console.log(`${lines.length} trees written to ${output}`);
void next;
