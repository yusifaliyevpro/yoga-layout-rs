// Records the steps that build and lay out Yoga trees, together with the layouts that came out.
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { join } from "node:path";
import Yoga, { ExperimentalFeature } from "yoga-layout";

export { Yoga };

// Yoga measures text with this function in its tests. Its file imports the unbuilt package, so only the body is used.
const utils = readFileSync(join(import.meta.dirname, ".upstream/yoga/javascript/tests/tools/utils.ts"), "utf8");
const body = stripTypeScriptTypes(utils.replace(/^import.*$/m, "").replace("export ", ""));
const measureWords = new Function("MeasureMode", body + "; return instrinsicSizeMeasureFunc;")({
  Undefined: Yoga.MEASURE_MODE_UNDEFINED,
  Exactly: Yoga.MEASURE_MODE_EXACTLY,
  AtMost: Yoga.MEASURE_MODE_AT_MOST,
});

const setters = Object.getOwnPropertyNames(Object.getPrototypeOf(Yoga.Node.create())).filter((n) => /^set/.test(n) && !/Func|Context/.test(n));
const plain = (value) => (value === undefined || Number.isNaN(value) ? null : value);

// The measure functions in Yoga's C++ tests. `tests/compare.rs` has them, too.
export const measures = {
  _measure: () => [10, 10],
  _measure1: () => [42, 50],
  _measure2: () => [279, 126],
  _measure_90_10: () => [90, 10],
  _measure_100_100: () => [100, 100],
  _measure_84_49: () => [84, 49],
  _measure_assert_negative: () => [0, 0],
  _measure_half_width_height: (width, _, height) => [width / 2, height / 2],
  _measureMax: (width, isWidthFree, height, isHeightFree) => [isWidthFree ? 10 : width, isHeightFree ? 10 : height],
  _measureMin: (width, isWidthFree, height, isHeightFree) => [
    isWidthFree || width > 10 ? 10 : width,
    isHeightFree || height > 10 ? 10 : height,
  ],
  _simulate_wrapping_text: (width, isWidthFree) => (isWidthFree || width >= 68 ? [68, 16] : [50, 32]),
  _measureFloor: () => [10.2, 10.2],
  _measureCeil: () => [10.5, 10.5],
  _measureFractial: () => [0.5, 0.5],
};

/** A recording is a list of nodes and `[node, method, ...arguments]` steps. */
export class Recording {
  nodes = [];
  measureCount = 0;
  steps = [];
  config = Yoga.Config.create();

  /** Applies to all nodes. Web defaults only count for nodes that are created later. */
  setConfig({ scale = 1, web = false, errata = 0, webFlexBasis = false }) {
    this.steps.push([0, "setConfig", scale, web, errata, webFlexBasis]);
    this.config.setPointScaleFactor(scale);
    this.config.setUseWebDefaults(web);
    this.config.setErrata(errata);
    this.config.setExperimentalFeatureEnabled(ExperimentalFeature.WebFlexBasis, webFlexBasis);
  }

  createNode() {
    const recording = this;
    const real = Yoga.Node.create(this.config);
    const id = this.nodes.push(real) - 1;
    const node = { id, real, children: [] };
    for (const name of setters) {
      node[name] = (...args) => {
        recording.steps.push([id, name, ...args.map(plain)]);
        real[name](...args);
      };
    }
    node.setText = (text) => {
      recording.steps.push([id, "setText", text]);
      real.setMeasureFunc(measureWords.bind(text));
    };
    node.setMeasure = (name) => {
      recording.steps.push([id, "setMeasure", name]);
      real.setMeasureFunc((width, widthMode, height, heightMode) => {
        recording.measureCount++;
        const isFree = (mode) => mode === Yoga.MEASURE_MODE_UNDEFINED;
        const [w, h] = measures[name](width, isFree(widthMode), height, isFree(heightMode));
        return { width: w, height: h };
      });
    };
    node.setMeasureFunc = (measure) => node.setText(measure.text);
    node.insertChild = (child, index) => {
      recording.steps.push([id, "insertChild", child.id, index]);
      node.children.splice(index, 0, child);
      child.parent = node;
      real.insertChild(child.real, index);
    };
    node.removeChild = (child) => {
      recording.steps.push([id, "removeChild", child.id]);
      node.children.splice(node.children.indexOf(child), 1);
      child.parent = undefined;
      real.removeChild(child.real);
    };
    node.calculateLayout = (width, height, direction) => {
      recording.steps.push([id, "calculateLayout", plain(width), plain(height), direction]);
      real.calculateLayout(width, height, direction);
      recording.steps.push([id, "expectLayout", ...node.layouts()]);
    };
    node.layouts = () => {
      const { left, top, width, height } = real.getComputedLayout();
      const isNew = real.hasNewLayout();
      real.markLayoutSeen();
      return [[id, left, top, width, height, isNew], ...node.children.flatMap((child) => child.layouts())];
    };
    for (const name of ["Left", "Top", "Right", "Bottom", "Width", "Height"]) node[`getComputed${name}`] = () => ({ id, name, value: real[`getComputed${name}`]() });
    node.freeRecursive = () => {};
    return node;
  }

  free() {
    for (const node of this.nodes) node.free();
    this.config.free();
  }

  toJSON() {
    return { nodes: this.nodes.length, steps: this.steps };
  }
}
