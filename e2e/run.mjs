import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { withChrome } from "./browser.mjs";
import { proof } from "./capture.mjs";
import { labDay } from "./day-lab.mjs";
import { dayScreens, developerDay } from "./day.mjs";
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

const [command, binary, option, agent, ...extra] = process.argv.slice(2);
if (command === "day" && option !== undefined && (option !== "--project-agent" || !agent || extra.length)) {
  throw new Error("Usage: node e2e\\run.mjs day <shipping.exe> [--project-agent <test-hooks.exe>]");
}
const day = command === "day" || command === "day-lab";
const flows = { demo, persistence };
const apiFlows = { score, learn: practice(learning, true), daily: practice(daily, false), lookup: lookups };
if (command !== "proof" && (!binary || (!day && ![...Object.keys(flows), ...Object.keys(apiFlows), "hostile", "measure", "measure-next"].includes(command)))) {
  throw new Error("Usage: node e2e\\run.mjs proof | day-lab <copy-commit> | <day|score|learn|daily|lookup|hostile|persistence|measure|measure-next|demo> <path-to-akashd.exe>");
}

const root = String.raw`D:\akash-build\quality`;
await mkdir(root, { recursive: true });
const folder = await mkdtemp(join(root, `${command}-`));
console.log(`Run directory: ${folder}`);
async function run(dir, screen, source) {
  if (command === "proof") return withChrome(browser => proof(browser, dir));
  if (command === "day-lab") return labDay(binary, dir);
  const executable = resolve(binary);
  if (command === "day") return developerDay(executable, dir, screen, source, agent && resolve(agent));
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

// Each size starts from a fresh store, project and browser, never a resized photograph.
let source;
for (const screen of command === "day" ? dayScreens : [null]) {
  const dir = screen ? join(folder, `${screen.width}x${screen.height}-${screen.colorScheme}`) : folder;
  if (screen) await mkdir(dir);
  process.env.TMP = process.env.TEMP = dir;
  const result = await run(dir, screen, source);
  if (screen) source ??= { revision: result.revision, binarySha256: result.binarySha256,
    projectAgentSha256: result.projectAgentSha256 };
  await writeFile(join(dir, "report.json"), JSON.stringify(result, null, 2));
  if (day) {
    console.table(Object.fromEntries(result.steps.map(({ step, task, status, ms, seen }) =>
      [step, { task, status, ms: ms ?? "-", seen }])));
    console.log(join(dir, "day.html"));
    if (result.steps.some(step => step.status === "fails")) process.exitCode = 1;
    else if (!result.pass) process.exitCode ??= 2;
  } else {
    console.log(JSON.stringify(result, (key, value) => key === "trials" ? undefined : value, 2));
    if (command !== "lookup" && !result.pass) process.exitCode = 1;
  }
}
