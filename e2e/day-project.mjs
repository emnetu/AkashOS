import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import { ProtocolError, send, windowTimeout } from "./contract.mjs";

const execute = promisify(execFile);
export const projectName = "AkashOS-day";
export const file = "crates/akash-figures/src/timetable.rs";
export const halfName = "timeta";
export const word = "HourTick";

export async function withProjectCopy(executable, dir, run, source) {
  const sandbox = await mkdtemp(join(dir, "work-"));
  try {
    const repo = await copyProject(sandbox, source?.revision);
    // Don't lock another developer's build output on Windows.
    const binary = join(sandbox, "akashd.exe");
    await copyFile(executable, binary);
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(binary)) hash.update(chunk);
    const binarySha256 = hash.digest("hex");
    if (source?.binarySha256 !== undefined) {
      assert.equal(binarySha256, source.binarySha256, "The executable changed between screen sizes.");
    }
    return await run({ binary, sandbox, repo, binarySha256 });
  } finally {
    await rm(sandbox, { recursive: true, maxRetries: 3 });
  }
}

export async function copyProject(dir, ref = "refs/heads/main") {
  const path = join(dir, projectName);
  await mkdir(path);
  const git = async (...args) => {
    const { stdout } = await execute("git", ["--no-pager", ...args], {
      cwd: path, windowsHide: true, timeout: 60_000,
      env: { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, HOME: dir,
        TEMP: dir, TMP: dir, GIT_CONFIG_NOSYSTEM: "1", GIT_TERMINAL_PROMPT: "0" },
    });
    return stdout.trim();
  };
  // Never share the original's object store, hard links, remotes or uncommitted files.
  await git("clone", "--quiet", "--no-local", "--depth=1", `--revision=${ref}`, "--no-tags",
    "-c", "core.autocrlf=false", "--", resolve(import.meta.dirname, ".."), ".");
  await git("remote", "remove", "origin");
  await git("switch", "--quiet", "-c", "day");
  const revision = await git("rev-parse", "HEAD");
  async function checkClean() {
    assert(await git("rev-parse", "HEAD") === revision && !await git("status", "--porcelain", "--ignored"),
      "The project copy is not clean at the original commit.");
  }
  await checkClean();
  const lines = matchingLines(await git("grep", "-IinFo", "-e", word, "--"));
  return { path, revision, lines, original: await readFile(join(path, file), "utf8"), checkClean };
}

export function matchingLines(grep) {
  const lines = grep.trim().split(/\r?\n/).map(hit => hit.slice(0, hit.lastIndexOf(":"))).sort();
  assert(lines.some(hit => hit.startsWith(`${file}:`)) && lines.some(hit => !hit.startsWith(`${file}:`)),
    "Expected a word in the selected file and at least one other file");
  return lines;
}

export class NotBuilt extends Error {}

export async function route(path, body, method = body ? "POST" : "GET") {
  const response = await send(path, method, body);
  if (response.status === 404 && (path.startsWith("/api/run/") ||
      ["/api/world", "/api/live/search", "/api/live/diff", "/api/history"].includes(path))) {
    await response.body?.cancel();
    throw new NotBuilt(`${path} is not available in this build (404).`);
  }
  if (!response.ok) {
    await response.body?.cancel();
    throw new ProtocolError(`${path}: HTTP ${response.status}`);
  }
  return response.json();
}

export function grant(boot) {
  const projects = boot.live?.projects;
  assert(projects?.length === 1 && projects[0].name === projectName && projects[0].project_id,
    "Boot did not grant just the disposable project");
  return projects[0];
}

export async function currentStanding(project) {
  // Give the cold repository scan as long as the window gets to open the project.
  const deadline = performance.now() + windowTimeout(12_000);
  for (;;) {
    const { places } = await route("/api/world");
    const place = places.find(p => p.id === project.place);
    assert(place && place.name === projectName && place.project === project.project_id,
      "The world did not connect this place to the granted project");
    if (place.standing.line) return place.standing;
    assert(performance.now() < deadline, "The place stayed silent after the first repository scan");
    await delay(100);
  }
}

export async function standing(boot) {
  const project = grant(boot);
  const { line, pace } = await currentStanding(project);
  const repo = await route("/api/live/repository", { project_id: project.project_id });
  assert(repo.branch === "day" && repo.changes.length === 0, "Repository status differs from Git");
  // A clean Git copy can still contain files the service can't compare.
  const expected = repo.partial ? "Some files couldn't be compared." : "Everything is committed on day.";
  assert(pace === "quiet" && line === expected, "Standing disagrees with the repository report");
  return line;
}

async function search(project_id, kind, query) {
  const hits = [];
  let partial = false;
  let page = await route("/api/live/search", { project_id, kind, query });
  const cursors = new Set();
  for (;;) {
    assert(Array.isArray(page.matches) && typeof page.partial === "boolean", "Malformed search results");
    hits.push(...page.matches);
    partial ||= page.partial;
    const { cursor } = page;
    if (cursor === null) return { hits, partial };
    // An empty page is not the end of a scan. Each cursor can be used only once.
    assert(Number.isSafeInteger(cursor) && !cursors.has(cursor) && cursors.size < 256,
      "Search did not advance to the last page");
    cursors.add(cursor);
    page = await route("/api/live/search/more", { project_id, cursor });
  }
}

export async function findInProject(boot, lines) {
  const { project_id } = grant(boot);
  const names = await search(project_id, "name", halfName);
  assert(names.hits.some(hit => hit.kind === "name" && hit.path === file), "Half the filename did not find the file");
  const text = await search(project_id, "text", word);
  const found = text.hits.map(hit => {
    assert(hit.kind === "text" && hit.snippet.toLowerCase().includes(word.toLowerCase()),
      "A search result did not show the requested word");
    return `${hit.path}:${hit.line}`;
  });
  assert.deepEqual(found.sort(), lines, "The matching lines differ from git grep on the copy");
  return { matches: found.length, files: new Set(text.hits.map(hit => hit.path)).size,
    namesPartial: names.partial, textPartial: text.partial };
}
