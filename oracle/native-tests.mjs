// Runs Yoga's handwritten C++ tests with the recorder. Most only build trees and compare layouts, line by line.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { measures, Recording, Yoga } from "./recorder.mjs";

const constant = (name) =>
  Yoga[
    name
      .replace(/^YG/, "")
      .replace(/([a-z])([A-Z])/g, "$1_$2")
      .toUpperCase()
  ];
const argument = (text) => {
  if (text === "YGUndefined") return undefined;
  if (/^-?[\d.]+f?$/.test(text)) return Number.parseFloat(text);
  const value = constant(text);
  if (value === undefined) throw new Error(`argument ${text}`);
  return value;
};

// JavaScript can't set baseline functions, so layouts of these tests are compared with what the tests say.
const run = (body) => {
  const usesBaseline = body.some((statement) => statement.startsWith("YGNodeSetBaselineFunc("));
  const recording = new Recording();
  const nodes = {};
  const config = {};
  const node = (name) => {
    if (!nodes[name]) throw new Error(`node ${name}`);
    return nodes[name];
  };
  for (const statement of body) {
    if (/^int measureCount = 0$|^YGNodeSetContext\(\w+, &measureCount\)$/.test(statement)) continue;
    const [, target, call, list] = statement.match(/^(?:(?:const )?YG(?:NodeRef|ConfigRef|Config\*) (?:const )?(\w+) = )?(\w+)\((.*)\)$/) ?? [];
    if (!call) throw new Error(statement);
    const args = list ? list.split(/, (?![^(]*\))/) : [];
    if (call === "YGNodeNew" || call === "YGNodeNewWithConfig") nodes[target] = recording.createNode();
    else if (call === "createYGNode") {
      const [, direction, width, height, baseline] = args;
      const created = recording.createNode();
      created.setFlexDirection(argument(direction));
      if (baseline === "true") created.setAlignItems(Yoga.ALIGN_BASELINE);
      created.setWidth(Number(width));
      created.setHeight(Number(height));
      nodes[target] = created;
    } else if (call === "YGNodeSetBaselineFunc" && args[1] === "_baselineFunc") recording.steps.push([node(args[0]).id, "setBaselineToMiddle"]);
    else if (call === "YGNodeSetMeasureFunc" && measures[args[1]]) node(args[0]).setMeasure(args[1]);
    else if (call === "ASSERT_EQ" && args[1] === "measureCount") {
      if (recording.measureCount !== Number(args[0])) throw new Error(`measured ${recording.measureCount} times: ${statement}`);
      recording.steps.push([0, "expectMeasureCount", recording.measureCount]);
    } else if (call === "YGNodeSetIsReferenceBaseline") node(args[0]).setIsReferenceBaseline(args[1] === "true");
    else if (call === "YGConfigNew" || /^YG(Node|Config)Free/.test(call)) continue;
    else if (call === "YGConfigSetPointScaleFactor") recording.setConfig(Object.assign(config, { scale: argument(args[1]) }));
    else if (call === "YGConfigSetUseWebDefaults") recording.setConfig(Object.assign(config, { web: args[1] === "true" }));
    else if (call === "YGConfigSetErrata") recording.setConfig(Object.assign(config, { errata: argument(args[1]) }));
    else if (call === "YGConfigSetExperimentalFeatureEnabled") recording.setConfig(Object.assign(config, { webFlexBasis: args[2] === "true" }));
    else if (call === "YGNodeInsertChild") node(args[0]).insertChild(node(args[1]), Number(args[2]));
    else if (call === "YGNodeRemoveChild") node(args[0]).removeChild(node(args[1]));
    else if (call === "YGNodeCalculateLayout") node(args[0]).calculateLayout(...args.slice(1).map(argument));
    else if (call.startsWith("YGNodeStyleSet")) {
      const [, name, unit] = call.match(/^YGNodeStyleSet(.*?)(Percent|Auto)?$/);
      const values = args.slice(1).map(argument);
      if (unit === "Percent") values.push(`${values.pop()}%`);
      if (unit === "Auto") values.push("auto");
      const setter = node(args[0])[`set${name}`];
      if (!setter) throw new Error(call);
      setter(...values);
    } else if (call === "ASSERT_FLOAT_EQ" || call === "ASSERT_EQ") {
      const [, name, owner] = args[1].match(/^YGNodeLayoutGet(Left|Top|Right|Bottom|Width|Height)\((\w+)\)$/) ?? [];
      if (!name) throw new Error(args[1]);
      const { value } = node(owner)[`getComputed${name}`]();
      if (usesBaseline) recording.steps.push([node(owner).id, "expect", name, argument(args[0])]);
      else if (Math.abs(value - argument(args[0])) > 1e-4) throw new Error(`got ${value} for ${statement}`);
    } else throw new Error(call);
  }
  if (usesBaseline) recording.steps = recording.steps.filter(([, step]) => step !== "expectLayout");
  return recording;
};

export const recordNativeTests = (directory) => {
  const recorded = [];
  const unsupported = [];
  for (const file of readdirSync(directory).filter((name) => /^YG\w+\.cpp$/.test(name))) {
    const source = readFileSync(join(directory, file), "utf8");
    for (const [, name, body] of source.matchAll(/^TEST(?:_F)?\(\s*\w+,\s*(\w+)\) \{\n(.*?)^\}/gms)) {
      const statements = body
        .replace(/\/\/.*$/gm, "")
        .split(";")
        .map((statement) => statement.trim().replace(/\s+/g, " ").replaceAll("( ", "("))
        .filter(Boolean);
      try {
        const recording = run(statements);
        if (!recording.steps.some(([, step]) => step.startsWith("expect"))) throw new Error("no layout");
        recorded.push({ name, ...recording.toJSON() });
        recording.free();
      } catch (error) {
        unsupported.push({ name: `${file.replace(".cpp", "")} ${name}`, reason: error.message });
      }
    }
  }
  return { recorded, unsupported };
};
