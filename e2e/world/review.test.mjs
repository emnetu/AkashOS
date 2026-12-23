// WORLD_SERVICE is an akashd with the window built in. Only the practice script
// is supplied here; the changes, review, decision and undo all go through it.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";

let root, project, service, chrome, window;

before(async () => {
  assert(process.env.WORLD_SERVICE, "Set WORLD_SERVICE to akashd with the window built in");
  root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-review-"));
  project = join(root, "Crossing");
  const data = join(root, "data"), keys = join(root, "keys"), scratch = join(root, "scratch");
  await Promise.all([project, data, keys, scratch].map(path => mkdir(path)));
  await mkdir(join(project, ".git", "objects", "pack"), { recursive: true });
  await writeFile(join(project, ".git", "HEAD"), "ref: refs/heads/main\n");
  await writeFile(join(project, "README.md"), "Ferry times\n");
  const socket = createServer().listen(0, "127.0.0.1");
  await once(socket, "listening");
  const address = `127.0.0.1:${socket.address().port}`;
  socket.close();
  await once(socket, "close");
  service = spawn(process.env.WORLD_SERVICE, {
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: root, TMP: root,
      AKASH_ADDR: address, AKASH_PROJECT: project, AKASH_DATA: data, AKASH_KEYS: keys,
      AKASH_SCRATCH: scratch, AKASH_VESSEL: "docker",
    },
    windowsHide: true, stdio: "ignore",
  });
  await once(service, "spawn");
  const origin = `http://${address}`;
  for (let left = 150; ; left--) {
    assert(left && service.exitCode === null, "Review service did not start");
    try {
      assert.equal(await (await fetch(`${origin}/api/health`)).text(), "ok");
      break;
    } catch (error) {
      if (error.cause?.code !== "ECONNREFUSED") throw error;
      await delay(100);
    }
  }
  Object.assign(process.env, { WORLD_ORIGIN: origin, WORLD_DATA: data, WORLD_KEYS: keys });
  window = await import("./window.mjs");
  chrome = await window.browser();
});

after(async () => {
  await chrome?.close();
  if (service?.exitCode === null && service.signalCode === null) {
    const ended = once(service, "exit");
    service.kill();
    await ended;
  }
  if (root) await rm(root, { recursive: true, maxRetries: 5 });
});

const files = async () => (await readdir(project)).filter(path => ![".git", "README.md"].includes(path)).sort();
const button = (panel, name) => panel.getByRole("button", { name });

async function enterTwice(page, target) {
  await target.focus();
  assert(await target.evaluate(el => el === document.activeElement));
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await page.keyboard.press("Enter");
  await window.still(page);
}

async function review(t, changes, mentioned = Object.keys(changes)) {
  const script = Object.entries(changes).map(([path, text]) => ({
    do: "use", tool: "write_file", input: { path, text },
  }));
  const sentences = mentioned.map(path => ({ says: `Added ${path}.`, files: [path] }));
  script.push({ do: "use", tool: "finish", input: { report: "Practice only.", sentences } });
  const page = await window.open(chrome, { hash: "#next", width: 1280, height: 800, calm: true });
  t.after(() => page.context().close());
  await window.ready(page);
  await page.route("**/api/run/start", route => {
    const request = route.request().postDataJSON();
    assert.equal(request.with.agent, "practice");
    request.with.script = script;
    return route.continue({ postData: request });
  }, { times: 1 });
  const decisions = [];
  page.on("request", request => {
    if (new URL(request.url()).pathname === "/api/run/apply") decisions.push(request.postDataJSON().blocks);
  });
  await page.keyboard.press("1");
  await window.still(page);
  const preview = page.waitForResponse("**/api/run/preview");
  await button(page, /Have an agent do something/).click();
  const { blind_spot } = await (await preview).json();
  assert(blind_spot, "The isolated service has no personal Git settings");
  await page.getByRole("region", { name: "Before the agent starts" }).getByText(blind_spot, { exact: true }).waitFor();
  await page.getByRole("textbox", { name: "What should the agent do?" }).fill("Add the ferry schedule.");
  const started = page.waitForResponse("**/api/run/start");
  await page.keyboard.press("Enter");
  const run = await (await started).json();
  await page.getByRole("region", { name: "Before the agent starts" }).waitFor({ state: "hidden" });
  await window.still(page);
  await page.keyboard.press("Shift+F9");
  await window.still(page);
  const all = page.getByRole("region", { name: "All agents" });
  if (await all.isVisible()) await button(all, `Follow Crossing · Practice run ${run.name}:`).click();
  const follow = page.locator(`[data-id="agents/run/${run.run_id}"]`);
  await button(follow, "Review the result").waitFor();
  const result = page.waitForResponse("**/api/run/review");
  await button(follow, "Review the result").click();
  const read = await (await result).json();
  assert.equal(read.run_id, run.run_id);
  assert.equal(read.why_not, null);
  assert.equal(read.handed.sentences.length, mentioned.length);
  const panel = page.getByRole("region", { name: "Review the result" });
  await button(panel, "Show the lines for sentence 1").waitFor();
  await window.still(page);
  assert.deepEqual(await files(), []);
  const card = page.getByRole("article").filter({ has: panel });
  const readingHeight = await card.evaluate(el => el.offsetHeight);
  const checkReceipt = async () => {
    await window.still(page);
    const [slot, sheet] = await card.evaluate(el => [el.offsetHeight, el.querySelector(".w-full").offsetHeight]);
    assert.equal(slot, sheet);
    assert(slot < readingHeight);
    assert.equal(await card.locator("button kbd:visible").filter({ hasText: /^Esc$/i }).count(), 1);
    assert.equal(await button(panel, "Back to your line").locator("kbd:visible").innerText(), "Esc");
  };
  const undo = async (byKey = false) => {
    await checkReceipt();
    const back = button(panel, /^Undo:/);
    if (byKey) {
      await panel.locator(".w-agents-receipt").focus();
      await page.keyboard.press("ControlOrMeta+z");
    } else {
      await back.click();
    }
    await back.waitFor({ state: "hidden" });
    await checkReceipt();
    assert.deepEqual(await files(), []);
  };
  return { page, panel, read, decisions, undo };
}

test("Even with Apply ready, repeated Enter only reads and the named choice alone admits extra work", async t => {
  const changes = { "times.md": "Sailing times\n", "extra.md": "Extra note\n" };
  const { page, panel, read, decisions, undo } = await review(t, changes, ["times.md"]);
  const lines = panel.getByRole("region", { name: "The lines" });
  const extra = panel.getByRole("checkbox", { name: /Include what you didn.t ask for: extra\.md/ });
  const apply = button(panel, "Put in what you asked for");
  const card = page.getByRole("article").filter({ has: panel });
  assert.equal(await card.locator("button kbd:visible").filter({ hasText: /^Esc$/i }).count(), 1);
  assert(await apply.isEnabled());
  for (const [index, path] of Object.keys(changes).entries()) {
    const row = panel.locator("[data-sentence]").nth(index);
    await enterTwice(page, row);
    assert(await lines.evaluate(el => el === document.activeElement));
    await lines.getByText(path, { exact: true }).waitFor();
    await enterTwice(page, lines);
    await enterTwice(page, lines.locator(".source").first());
  }
  await enterTwice(page, panel.getByRole("region", { name: "The sentences" }));
  const send = panel.getByRole("textbox", { name: "What should be different?" });
  await enterTwice(page, send);
  await send.fill("Just the times?");
  await enterTwice(page, button(panel, "Send it back"));
  await panel.getByText(/Nothing was sent back/).waitFor();
  await enterTwice(page, extra);
  assert(!await extra.isChecked());
  assert.deepEqual(decisions, []);
  assert.deepEqual(await files(), []);
  await enterTwice(page, apply);
  await button(panel, /^Undo:/).waitFor();
  assert.deepEqual(decisions, [[read.blocks.findIndex(block => block.path === "times.md")]]);
  assert.deepEqual(await files(), ["times.md"]);
  await panel.getByText(/extra\.md Left out/).waitFor();
  await undo(true);
  await enterTwice(page, button(panel, "Review again"));
  await apply.waitFor();
  assert(!await extra.isChecked());
  await extra.press("Space");
  await enterTwice(page, button(panel, "Show the lines for change 2"));
  assert.deepEqual(await files(), []);
  await enterTwice(page, button(panel, /Put it all into/));
  await button(panel, /^Undo:/).waitFor();
  assert.deepEqual(decisions[1], [0, 1]);
  assert.deepEqual(await files(), ["extra.md", "times.md"]);
  await undo();
  window.clean(page);
});

test("Review points to the omitted lines of exactly the selected blocks", async t => {
  const long = Array.from({ length: 90 }, (_, i) => `Sailing ${i + 1}\n`).join("");
  const other = Array.from({ length: 181 }, (_, i) => `Extra ${i + 1}\n`).join("");
  const changes = { "index.md": "Times\n", "times.md": long, "extra.md": other };
  const { page, panel, read, decisions, undo } = await review(t, changes, ["index.md", "times.md"]);
  const lines = panel.getByRole("region", { name: "The lines" });
  const extra = panel.getByRole("checkbox", { name: /Include what you didn.t ask for: extra\.md/ });
  const apply = button(panel, "Put in what you asked for");
  const more = button(panel.locator("footer"), "30 lines not shown yet");
  assert.equal(read.blocks.find(block => block.path === "times.md").more, 30);
  assert(await more.isVisible());
  assert(await apply.isDisabled());
  await more.press("Enter");
  await lines.getByText("Sailing 90", { exact: true }).waitFor();
  await more.waitFor({ state: "hidden" });
  assert(await lines.evaluate(el => el === document.activeElement));
  assert.equal(await lines.locator("code").first().textContent(), "Sailing 61");
  assert(await apply.isEnabled());
  await extra.press("Space");
  const all = button(panel, /Put it all into/);
  assert(await all.isDisabled());
  await button(panel, "121 lines not shown yet").press("Enter");
  await button(panel, "61 lines not shown yet").waitFor();
  assert.equal(await lines.locator("code").first().textContent(), "Extra 61");
  await button(lines, "Next lines").press("Enter");
  await button(panel, "1 line not shown yet").waitFor();
  assert(await all.isDisabled());
  await button(panel, "1 line not shown yet").press("Enter");
  await lines.getByText("Extra 181", { exact: true }).waitFor();
  assert(await all.isEnabled());
  await extra.press("Space");
  assert.deepEqual(decisions, []);
  await enterTwice(page, apply);
  await button(panel, /^Undo:/).waitFor();
  assert.deepEqual(decisions, [read.blocks.flatMap((b, i) => b.path === "extra.md" ? [] : [i])]);
  assert.deepEqual(await files(), ["index.md", "times.md"]);
  assert.equal(await readFile(join(project, "times.md"), "utf8"), long);
  await undo(true);
  window.clean(page);
});

test("Each file that acts later needs its own named choice, even when a sentence claims it", async t => {
  const changes = { "build.rs": "// Practice only.\n", "package.json": "{}\n", "times.md": "Morning\n" };
  const { page, panel, read, decisions, undo } = await review(t, changes);
  const later = read.files.filter(file => file.runs_later);
  assert.equal(later.length, 2);
  const choice = path => panel.getByRole("checkbox", { name: new RegExp(path) });
  const apply = button(panel, /Put selected changes/);
  for (const file of later) {
    const box = choice(file.path);
    assert(await box.isVisible(), file.path);
    assert((await box.locator("..").innerText()).includes(file.runs_later.why));
    await enterTwice(page, box);
    assert(!await box.isChecked());
  }
  const times = read.blocks.findIndex(block => block.path === "times.md");
  const build = read.blocks.findIndex(block => block.path === "build.rs");
  await enterTwice(page, apply);
  await button(panel, /^Undo:/).waitFor();
  assert.deepEqual(decisions, [[times]]);
  assert.deepEqual(await files(), ["times.md"]);
  assert.match(await panel.innerText(), /other files stayed out/i);
  await undo();
  await button(panel, "Review again").click();
  await choice("build.rs").press("Space");
  assert(await choice("build.rs").isChecked());
  assert(!await choice("package.json").isChecked());
  await apply.click();
  await button(panel, /^Undo:/).waitFor();
  assert.deepEqual(decisions, [[times], [build, times].sort((a, b) => a - b)]);
  assert.deepEqual(await files(), ["build.rs", "times.md"]);
  await undo();
  window.clean(page);
});
