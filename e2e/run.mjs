import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { withChrome } from "./browser.mjs";
import { proof } from "./capture.mjs";
import { labDay } from "./day-lab.mjs";
import { developerDay } from "./day.mjs";
import { demo, persistence } from "./flows.mjs";
import { hostile } from "./hostile.mjs";
import { withLoad } from "./load.mjs";
import { measureNext } from "./next.mjs";
import { lookups, measure } from "./performance.mjs";
import { daily, learning } from "./practice-3.mjs";
import { score, scoreOffset, scoreSet } from "./score.mjs";
import { withService } from "./service.mjs";

function practice(cases, includeMisses) {
  return async ({ utcOffsetMin }) => {
    const result = await scoreSet(cases, { utcOffsetMin, includeMisses });
    return { ...result, pass: result.passed === result.total };
  };
}

const [command, binary] = process.argv.slice(2);
const day = command === "day" || command === "day-lab";
const flows = { demo, persistence };
const apiFlows = { score, learn: practice(learning, true), daily: practice(daily, false), lookup: lookups };
if (command !== "proof" && (!binary || (!day && ![...Object.keys(flows), ...Object.keys(apiFlows), "hostile", "measure", "measure-next"].includes(command)))) {
  throw new Error("Usage: node e2e\\run.mjs proof | day-lab <copy-commit> | <day|score|learn|daily|lookup|hostile|persistence|measure|measure-next|demo> <path-to-akashd.exe>");
}

const root = String.raw`D:\akash-build\quality`;
await mkdir(root, { recursive: true });
const dir = await mkdtemp(join(root, `${command}-`));
process.env.TMP = process.env.TEMP = dir;
console.log(`Run directory: ${dir}`);
async function run() {
  if (command === "proof") return withChrome(browser => proof(browser, dir));
  if (command === "day-lab") return labDay(binary, dir);
  const executable = resolve(binary);
  if (command === "day") return developerDay(executable, dir);
  if (command === "measure-next") return measureNext(executable, dir);
  if (command === "hostile") return hostile(executable, dir);
  if (Object.hasOwn(apiFlows, command)) {
    return withService(executable, dir, apiFlows[command], {
      apiOnly: true, utcOffsetMin: command === "lookup" ? undefined : scoreOffset(),
    });
  }
  return withService(executable, dir, state => withLoad(dir, () =>
    command === "measure" ? measure(state, dir) : withChrome(browser => flows[command](browser, state, dir))));
}
const result = await run();
await writeFile(join(dir, "report.json"), JSON.stringify(result, null, 2));
if (day) {
  console.table(Object.fromEntries(result.steps.map(({ step, task, status, ms, seen }) =>
    [step, { task, status, ms: ms ?? "-", seen }])));
  console.log(join(dir, "day.html"));
  if (!result.pass) process.exitCode = result.steps.some(step => step.status === "fails") ? 1 : 2;
} else {
  console.log(JSON.stringify(result, (key, value) => key === "trials" ? undefined : value, 2));
  if (command !== "lookup" && !result.pass) process.exitCode = 1;
}
