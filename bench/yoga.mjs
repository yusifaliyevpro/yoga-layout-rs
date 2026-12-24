// The same cases as in the Rust programs, with Yoga's npm package (WebAssembly).
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const require = createRequire(join(import.meta.dirname, "../oracle/package.json"));
const { default: Yoga } = await import(pathToFileURL(require.resolve("yoga-layout")));

const measure = (name, run) => {
  const during = (duration) => {
    const times = [];
    for (const begin = performance.now(); performance.now() - begin < duration; ) {
      const start = performance.now();
      run();
      times.push(performance.now() - start);
    }
    return times.sort((a, b) => a - b);
  };
  during(300);
  const times = during(400);
  console.log(`${name}\t${times[times.length >> 1] * 1000}`);
};
const node = (parent, set) => {
  const created = Yoga.Node.create();
  set(created);
  parent?.insertChild(created, 0);
  return created;
};
const fill = (width, widthMode, height, heightMode) => ({
  width: widthMode === Yoga.MEASURE_MODE_UNDEFINED ? 10 : width,
  height: heightMode === Yoga.MEASURE_MODE_UNDEFINED ? 10 : height,
});
const layout = (root) => root.calculateLayout(undefined, undefined, Yoga.DIRECTION_LTR);
const ten = (run) => {
  for (let i = 0; i < 10; i++) run();
};
const huge = (parent, depth) =>
  ten(() => {
    const child = node(parent, (n) => {
      if (depth % 2 === 1) n.setFlexDirection(Yoga.FLEX_DIRECTION_ROW);
      n.setFlexGrow(1);
      n.setWidth(10);
      n.setHeight(10);
    });
    if (depth < 3) huge(child, depth + 1);
  });

measure("Stack with flex", () => {
  const root = node(null, (n) => {
    n.setWidth(100);
    n.setHeight(100);
  });
  ten(() =>
    node(root, (n) => {
      n.setMeasureFunc(fill);
      n.setFlex(1);
    }),
  );
  layout(root);
  root.freeRecursive();
});
measure("Align stretch in undefined axis", () => {
  const root = node(null, () => {});
  ten(() =>
    node(root, (n) => {
      n.setHeight(20);
      n.setMeasureFunc(fill);
    }),
  );
  layout(root);
  root.freeRecursive();
});
measure("Nested flex", () => {
  const root = node(null, () => {});
  ten(() => {
    const child = node(root, (n) => n.setFlex(1));
    ten(() =>
      node(child, (n) => {
        n.setMeasureFunc(fill);
        n.setFlex(1);
      }),
    );
  });
  layout(root);
  root.freeRecursive();
});
measure("Huge nested layout", () => {
  const root = node(null, () => {});
  huge(root, 0);
  layout(root);
  root.freeRecursive();
});

const root = node(null, () => {});
huge(root, 0);
layout(root);
let leaf = root;
while (leaf.getChildCount() > 0) leaf = leaf.getChild(5);
let width = 10;
measure("Change one node of the huge layout", () => {
  width = 21 - width;
  leaf.setWidth(width);
  layout(root);
});
