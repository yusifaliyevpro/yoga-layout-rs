// Builds and runs all benchmark programs, taking turns, and writes the medians to results.json.
// Usage: node run.mjs [rounds]
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { join } from "node:path";

const rounds = Number(process.argv[2] ?? 5);
const dir = import.meta.dirname;
const exe = process.platform === "win32" ? ".exe" : "";
const run = (command, args) => execFileSync(command, args, { cwd: dir, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });

run("cargo", ["build", "--release", "--quiet"]);
run("cmake", ["-S", "cpp", "-B", "target/cpp", "-DCMAKE_BUILD_TYPE=Release"]);
run("cmake", ["--build", "target/cpp", "--config", "Release"]);

const programs = {
  "yoga-layout-rs": [join(dir, `target/release/yoga_layout_rs${exe}`)],
  "Yoga (C++)": [join(dir, process.platform === "win32" ? "target/cpp/Release/yoga-bench.exe" : "target/cpp/yoga-bench")],
  taffy: [join(dir, `target/release/taffy${exe}`)],
  "yoga-layout (npm)": [process.execPath, join(dir, "yoga.mjs")],
};
const times = {};
for (let round = 0; round < rounds; round++) {
  for (const [program, [command, ...args]] of Object.entries(programs)) {
    for (const line of run(command, args).trim().split(/\r?\n/)) {
      const [name, time] = line.split("\t");
      ((times[name] ??= {})[program] ??= []).push(Number(time));
    }
  }
}
const median = (values) => values.sort((a, b) => a - b)[values.length >> 1];
const cases = Object.entries(times).map(([name, all]) => ({
  name,
  microseconds: Object.fromEntries(Object.entries(all).map(([program, values]) => [program, Number(median(values).toPrecision(3))])),
}));
const results = { machine: cpus()[0].model.trim(), platform: process.platform, date: new Date().toISOString().slice(0, 10), cases };
writeFileSync(join(dir, "results.json"), `${JSON.stringify(results, null, 2)}\n`);
console.table(Object.fromEntries(cases.map(({ name, microseconds }) => [name, microseconds])));
