import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { withChrome } from "./browser.mjs";
import { proof } from "./capture.mjs";
import { demo, persistence } from "./flows.mjs";
import { hostile } from "./hostile.mjs";
import { measure } from "./performance.mjs";
import { score } from "./score.mjs";
import { withService } from "./service.mjs";

const [command, binary] = process.argv.slice(2);
const flows = { demo, persistence, measure };
if (command !== "proof" && (!binary || ![...Object.keys(flows), "score", "hostile"].includes(command))) {
  throw new Error("Usage: node e2e\\run.mjs proof | <score|hostile|persistence|measure|demo> <path-to-akashd.exe>");
}

const root = String.raw`D:\akash-build\quality`;
await mkdir(root, { recursive: true });
const dir = await mkdtemp(join(root, `${command}-`));
process.env.TMP = process.env.TEMP = dir;
console.log(`Run directory: ${dir}`);
async function run() {
  if (command === "proof") return withChrome(browser => proof(browser, dir));
  const executable = resolve(binary);
  if (command === "hostile") return hostile(executable, dir);
  return withService(executable, dir, state => command === "score" ? score()
    : withChrome(browser => flows[command](browser, state, dir)));
}
const result = await run();
await writeFile(join(dir, "report.json"), JSON.stringify(result, null, 2));
console.log(JSON.stringify(result, (key, value) => key === "trials" ? undefined : value, 2));
if (!result.pass) process.exitCode = 1;
