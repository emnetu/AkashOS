import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { score } from "./score.mjs";
import { withService } from "./service.mjs";

const [command, binary] = process.argv.slice(2);
if (command !== "score" || !binary) {
  throw new Error("Usage: node e2e\\run.mjs score <path-to-akashd.exe>");
}

const root = String.raw`D:\akash-build\quality`;
await mkdir(root, { recursive: true });
const dir = await mkdtemp(join(root, `${command}-`));
process.env.TMP = process.env.TEMP = dir;
console.log(`Run directory: ${dir}`);
const result = await withService(resolve(binary), dir, score);
const report = JSON.stringify(result, null, 2);
await writeFile(join(dir, "report.json"), report);
console.log(report);
if (!result.pass) process.exitCode = 1;
