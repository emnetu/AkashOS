import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { withChrome } from "./browser.mjs";
import { proof } from "./capture.mjs";
import { demo, persistence } from "./flows.mjs";
import { score } from "./score.mjs";
import { withService } from "./service.mjs";

const [command, binary] = process.argv.slice(2);
const flows = { demo, persistence };
if (command !== "proof" && ((!Object.hasOwn(flows, command) && command !== "score") || !binary)) {
  throw new Error("Usage: node e2e\\run.mjs proof | <score|persistence|demo> <path-to-akashd.exe>");
}

const root = String.raw`D:\akash-build\quality`;
await mkdir(root, { recursive: true });
const dir = await mkdtemp(join(root, `${command}-`));
process.env.TMP = process.env.TEMP = dir;
console.log(`Run directory: ${dir}`);
const result = command === "proof" ? await withChrome(browser => proof(browser, dir))
  : await withService(resolve(binary), dir, state => command === "score" ? score()
    : withChrome(browser => flows[command](browser, state, dir)));
const report = JSON.stringify(result, null, 2);
await writeFile(join(dir, "report.json"), report);
console.log(report);
if (!result.pass) process.exitCode = 1;
