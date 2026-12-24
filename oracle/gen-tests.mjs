// Converts Yoga's own generated tests into recorded cases by running them against the recorder.
import { readdirSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { recordNativeTests } from "./native-tests.mjs";
import { Recording, Yoga } from "./recorder.mjs";

const dir = join(import.meta.dirname, ".upstream/yoga/javascript/tests/generated");

globalThis.__yoga = { recording: null, Yoga };
const enums = Object.entries(Yoga).filter(([, value]) => typeof value === "number");
const groups = {};
for (const [name, value] of enums) {
  const [prefix] = name.match(/^(FLEX_DIRECTION|POSITION_TYPE|BOX_SIZING|MEASURE_MODE|ALIGN|DIRECTION|DISPLAY|EDGE|GUTTER|JUSTIFY|OVERFLOW|WRAP|UNIT)/) ?? [];
  if (!prefix) continue;
  const pascal = (s) => s.split("_").map((w) => w[0] + w.slice(1).toLowerCase()).join("");
  const member = name.slice(prefix.length + 1);
  (groups[pascal(prefix)] ??= {})[prefix === "DIRECTION" && member !== "INHERIT" ? member : pascal(member)] = value;
}
const stub = `
const { recording } = globalThis.__yoga;
export default { Config: { create: () => ({ free() {} }) }, Node: { create: () => globalThis.__yoga.recording.createNode() } };
${Object.entries(groups).map(([name, members]) => `export const ${name} = ${JSON.stringify(members)};`).join("\n")}
export const Errata = {}, ExperimentalFeature = {};`;
const utils = `export const instrinsicSizeMeasureFunc = { bind: (text) => ({ text }) };`;
const asUrl = (code) => `data:text/javascript,${encodeURIComponent(code)}`;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "yoga-layout" && context.parentURL?.includes("/generated/")) return { url: asUrl(stub), shortCircuit: true };
    if (specifier.endsWith("tools/utils.ts") && context.parentURL?.includes("/generated/")) return { url: asUrl(utils), shortCircuit: true };
    return next(specifier, context);
  },
});

const cases = [];
let skipped = 0;
let mismatches = 0;
globalThis.expect = ({ value, id, name }) => ({
  toBe(expected) {
    // The recorded layout comes from the real engine, so this only confirms that it passes its own tests.
    if (value !== expected) {
      mismatches++;
      console.log("unexpected", cases.length, id, name, value, expected);
    }
  },
});
globalThis.test = (name, run) => {
  const recording = new Recording();
  globalThis.__yoga.recording = recording;
  run();
  cases.push({ name, ...recording.toJSON() });
  recording.free();
};
globalThis.test.skip = () => skipped++;

for (const file of readdirSync(dir)) {
  await import(pathToFileURL(join(dir, file)));
}
console.log(`${cases.length} generated tests recorded, ${skipped} skipped by Yoga itself, ${mismatches} unexpected values`);

const { recorded, unsupported } = recordNativeTests(join(import.meta.dirname, ".upstream/yoga/tests"));
const output = join(import.meta.dirname, "../tests/data/yoga-tests.jsonl");
writeFileSync(output, [...cases, ...recorded].map((c) => JSON.stringify(c)).join("\n") + "\n");
console.log(`${recorded.length} handwritten C++ tests recorded, ${unsupported.length} need more than layouts`);
if (process.argv.includes("--list")) console.log(unsupported.map(({ name, reason }) => `  ${name}: ${reason}`).join("\n"));
