// WORLD_SERVICE is an akashd with the window built in. With --features test-hooks,
// AKASH_TEST_PROJECT_AGENT=1 also exercises the local stand-in, never a real account.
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
const standIn = process.env.AKASH_TEST_PROJECT_AGENT === "1";

before(async () => {
  assert(process.env.WORLD_SERVICE, "Set WORLD_SERVICE to akashd with the window built in");
  root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-review-"));
  project = join(root, "Crossing");
  const data = join(root, "data"), keys = join(root, "keys"), scratch = join(root, "scratch");
  await Promise.all([project, data, keys, scratch].map(path => mkdir(path)));
  await mkdir(join(project, ".git", "objects", "pack"), { recursive: true });
  await writeFile(join(project, ".git", "HEAD"), "ref: refs/heads/main\n");
  await writeFile(join(project, "README.md"), "Teh river is quiet.\n");
  await writeFile(join(project, "ferry.md"), Array.from({ length: 160 }, (_, at) => `Crossing ${at + 1} waits for the water.\n`).join(""));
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
      ...(standIn && { AKASH_TEST_PROJECT_AGENT: "1" }),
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

const files = async () => (await readdir(project)).filter(path => ![".git", "README.md", "ferry.md"].includes(path)).sort();
const button = (panel, name) => panel.getByRole("button", { name });

async function inProject(t, before = window.first, size = { width: 1280, height: 800 }) {
  const page = await window.open(chrome, { hash: "#next", ...size, calm: true, before });
  t.after(() => page.context().close());
  await window.ready(page);
  await page.keyboard.press("1");
  await window.still(page);
  return page;
}

async function preview(page, act) {
  const [response] = await Promise.all([page.waitForResponse("**/api/run/preview"), act()]);
  assert(response.ok());
  return { plan: response.request().postDataJSON(), report: await response.json() };
}

async function openFile(page, name) {
  await page.keyboard.press("Control+p");
  await page.getByTestId("ask").fill(`file ${name}`);
  await page.getByRole("option", { name: new RegExp(name) }).first().click();
  const editor = page.getByRole("textbox", { name });
  await editor.locator(".w-work-line").first().waitFor();
  await editor.focus();
  return editor;
}

async function selectFirstLine(page, prefix = "") {
  await openFile(page, "README.md");
  await page.keyboard.press("Control+Home");
  if (prefix) await page.keyboard.type(prefix);
  await page.keyboard.press("Shift+End");
  return preview(page, () => page.keyboard.press("Control+Shift+Enter"));
}

async function enterTwice(page, target) {
  await target.focus();
  assert(await target.evaluate(el => el === document.activeElement));
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await page.keyboard.press("Enter");
  await window.still(page);
}

async function followRun(page, run) {
  await window.still(page);
  await page.keyboard.press("Shift+F9");
  await window.still(page);
  const all = page.getByRole("region", { name: "All agents" });
  if (await all.isVisible()) {
    const name = run.by.agent === "practice" ? `Practice run ${run.name}` : run.name;
    await button(all, `Follow ${run.project} · ${name}:`).click();
  }
  return page.locator(`[data-id="agents/run/${run.run_id}"]`);
}

async function review(t, changes, mentioned = Object.keys(changes), size = undefined, first = null) {
  const script = Object.entries(changes).map(([path, text]) => ({
    do: "use", tool: "write_file", input: { path, text },
  }));
  const sentences = mentioned.map(path => ({ says: `Added ${path}.`, files: [path] }));
  script.push({ do: "use", tool: "finish", input: { report: "Practice only.", sentences } });
  const page = await inProject(t, window.first, size);
  const start = first ? await first(page) : () => button(page, /Have an agent do something/).click();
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
  const form = page.getByRole("region", { name: "Before the agent starts" });
  const begun = await preview(page, start);
  const practice = form.getByRole("radio", { name: "Practice agent" });
  const chosen = standIn ? await preview(page, () => practice.check()) : begun;
  assert.equal(chosen.plan.with.agent, "practice");
  const { blind_spot } = chosen.report;
  assert(blind_spot, "The isolated service has no personal Git settings");
  await form.getByText(blind_spot, { exact: true }).waitFor();
  await page.getByRole("textbox", { name: "What should the agent do?" }).fill("Add the ferry schedule.");
  const started = page.waitForResponse("**/api/run/start");
  await page.keyboard.press("Enter");
  const run = await (await started).json();
  await page.getByRole("region", { name: "Before the agent starts" }).waitFor({ state: "hidden" });
  const follow = await followRun(page, run);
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

test("A draft line can be left out, and a bad path blocks Start", async t => {
  const page = await inProject(t);
  const form = page.getByRole("region", { name: "Before the agent starts" });
  const starts = [];
  page.on("request", r => { if (r.url().endsWith("/api/run/start")) starts.push(r.postDataJSON()); });
  const first = await selectFirstLine(page, "Draft: ");
  assert.equal(first.plan.about.path, "README.md");
  assert.equal(first.plan.about.line, 1);
  assert(first.plan.about.revision);
  assert.deepEqual(first.plan.about.lines, ["Draft: Teh river is quiet."]);
  assert(first.report.unsaved);
  await form.getByText(/last saved version/).waitFor();
  await form.getByText("Draft: Teh river is quiet.", { exact: true }).waitFor();
  const include = form.getByRole("checkbox", { name: /Include line 1 of README.md/ });
  const without = await preview(page, () => include.uncheck());
  assert.equal(without.plan.about, null);
  await form.getByText(/last saved version/).waitFor({ state: "hidden" });
  const task = form.getByRole("textbox", { name: "What should the agent do?" });
  await task.fill("Check the line");
  if (!standIn) {
    assert(await form.getByRole("radio", { name: "Practice agent" }).isChecked());
    await button(form, "Connect Copilot").click();
    await button(page, "Continue with GitHub").waitFor();
    await page.keyboard.press("Escape");
    await window.still(page);
    assert.equal(await task.inputValue(), "Check the line");
    assert(!await include.isChecked());
  }
  await preview(page, () => form.getByRole("radio", { name: "Only named files" }).check());
  const paths = form.getByRole("textbox", { name: "Files the agent may change" });
  const wrong = await preview(page, () => paths.fill("missing.md"));
  await form.getByText(wrong.report.hurdles[0].says, { exact: true }).waitFor();
  assert(await button(form, /^Start /).isDisabled());
  assert.equal(await form.locator("button kbd:visible").filter({ hasText: /^Enter$/ }).count(), 0);
  await enterTwice(page, task);
  assert.equal(await form.locator("button kbd:visible").filter({ hasText: /^Enter$/ }).count(), 0);
  assert.deepEqual(starts, []);
  await page.keyboard.press("Escape");
  await window.still(page);
  assert.equal(await readFile(join(project, "README.md"), "utf8"), "Teh river is quiet.\n");
  window.clean(page);
});

test("A sign-in lost since boot cannot turn a Copilot request into practice", { skip: standIn }, async t => {
  const page = await inProject(t, async page => {
    await window.first(page);
    await page.route(/\/api\/boot/, async route => {
      const response = await route.fetch();
      const boot = await response.json();
      for (const provider of boot.providers) {
        provider.state = { state: "connected", model: "Test only", account: null, method: "sign_in" };
      }
      await route.fulfill({ response, json: boot });
    });
  });
  const form = page.getByRole("region", { name: "Before the agent starts" });
  const starts = [];
  page.on("request", r => { if (r.url().endsWith("/api/run/start")) starts.push(r.postDataJSON()); });
  const { plan, report } = await preview(page, () => button(page, /Have an agent do something/).click());
  assert.deepEqual(plan.with, { agent: "model", provider: "copilot" });
  const hurdle = report.hurdles.find(h => h.at === "with");
  await form.getByText(hurdle.says, { exact: true }).waitFor();
  await form.getByText(/Claude and GPT can answer questions/).waitFor();
  await button(form, "Connect Copilot").waitFor();
  const task = form.getByRole("textbox", { name: "What should the agent do?" });
  await task.fill("Check the line");
  await enterTwice(page, task);
  assert(await button(form, "Start Copilot").isDisabled());
  assert(await form.getByRole("radio", { name: "Copilot" }).isChecked());
  assert.deepEqual(starts, []);
  window.clean(page);
});

test("Copilot by name: the confirmed plan starts once and the answer leads to its copy", { skip: !standIn }, async t => {
  const page = await inProject(t);
  const form = page.getByRole("region", { name: "Before the agent starts" });
  const starts = [];
  page.on("request", r => { if (r.url().endsWith("/api/run/start")) starts.push(r.postDataJSON()); });
  const ask = async words => {
    await page.keyboard.press("Control+k");
    await page.getByTestId("ask").fill(words);
    await page.getByRole("option", { name: /agent/i }).first().waitFor();
    return preview(page, () => page.keyboard.press("Enter"));
  };
  const practice = await ask("Start a practice agent to Check it");
  assert.equal(practice.plan.with.agent, "practice");
  assert(await form.getByRole("radio", { name: "Practice agent" }).isChecked());
  await page.keyboard.press("Escape");
  await window.still(page);
  const rule = "Keep the spelling of place names.";
  await page.evaluate(async ({ project_id, rule }) => {
    const response = await fetch("/api/run/rules/change", {
      method: "POST",
      headers: { "x-akash-window": sessionStorage.getItem("akash.window"), "content-type": "application/json" },
      body: JSON.stringify({ project_id, was: [], rules: [rule] }),
    });
    if (!response.ok) throw new Error(`Setting the project rule failed: ${response.status}`);
  }, { project_id: practice.plan.project_id, rule });
  const task = "fix the typo in the readme";
  const first = await ask(task);
  assert.deepEqual(first.plan.with, { agent: "model", provider: "copilot" });
  assert.deepEqual(first.plan.may_change, { is: "everything" });
  assert(await form.getByRole("radio", { name: "Copilot" }).isChecked());
  assert.equal(await form.getByRole("textbox", { name: "What should the agent do?" }).inputValue(), task);
  await form.getByText(/What it reads in the copy goes to GitHub Copilot/).waitFor();
  await form.getByText(/Local test stand-in/).waitFor();
  await form.getByRole("list", { name: "Project rules" }).getByText(rule).waitFor();
  await preview(page, () => form.getByRole("radio", { name: "Only named files" }).check());
  const chosen = await preview(page, () => form.getByRole("textbox", { name: "Files the agent may change" }).fill("README.md"));
  assert.deepEqual(chosen.plan.may_change, { is: "only", paths: ["README.md"] });
  await form.locator("button.primary:enabled").waitFor();
  assert.deepEqual(starts, []);
  const reply = page.waitForResponse("**/api/run/start");
  await enterTwice(page, button(form, "Start Copilot"));
  const run = await (await reply).json();
  assert.equal(run.by.provider, "copilot");
  assert.equal(run.by.agent, "model");
  assert.deepEqual(starts, [{ project_id: first.plan.project_id, task, with: first.plan.with, may_change: chosen.plan.may_change, others: 0 }]);
  await form.waitFor({ state: "hidden" });
  await page.getByTestId("flag").waitFor();
  const follow = await followRun(page, run);
  await follow.getByText(/May change only README\.md\./).waitFor();
  await button(follow, "Show steps").click();
  await follow.getByRole("list", { name: "Steps" }).getByText("README.md", { exact: true }).first().waitFor();
  await page.keyboard.press("F8");
  const answer = page.getByRole("textbox", { name: "Your answer" });
  const send = page.getByRole("region", { name: "A question" }).locator("button.primary kbd");
  await answer.focus();
  assert(!await send.isVisible());
  await answer.fill("yes");
  assert.equal(await send.innerText(), "Enter");
  assert(await send.isVisible());
  await answer.press("Enter");
  const receipt = page.getByRole("region", { name: "What became of your answer" });
  await button(receipt, "Review the result").click();
  const review = page.getByRole("region", { name: "Review the result" });
  const sentence = button(review, "Show the lines for sentence 1");
  await sentence.waitFor();
  assert.match(await sentence.innerText(), /README\.md now says/);
  const lines = review.getByRole("region", { name: "The lines" });
  assert.equal(await lines.locator(".add code").innerText(), "The river is quiet.");
  assert.equal(await lines.locator(".cut code").innerText(), "Teh river is quiet.");
  assert.equal(await readFile(join(project, "README.md"), "utf8"), "Teh river is quiet.\n");
  await button(review, /Apply all to Crossing/).click();
  const undo = button(review, /^Undo:/);
  await undo.waitFor();
  assert.equal(await readFile(join(project, "README.md"), "utf8"), "The river is quiet.\n");
  await undo.click();
  await undo.waitFor({ state: "hidden" });
  assert.equal(await readFile(join(project, "README.md"), "utf8"), "Teh river is quiet.\n");
  window.clean(page);
});

test("Copilot receives the selected lines and F9 stops that agent", { skip: !standIn }, async t => {
  const page = await inProject(t);
  const { plan } = await selectFirstLine(page);
  assert.deepEqual(plan.about.lines, ["Teh river is quiet."]);
  const form = page.getByRole("region", { name: "Before the agent starts" });
  const task = form.getByRole("textbox", { name: "What should the agent do?" });
  await task.fill("keep talking until stopped");
  await form.locator("button.primary:enabled").waitFor();
  const [started] = await Promise.all([page.waitForResponse("**/api/run/start"), task.press("Enter")]);
  const run = await started.json();
  assert.equal(run.by.provider, "copilot");
  assert.deepEqual(started.request().postDataJSON().about, plan.about);
  assert.deepEqual(run.about, plan.about);
  await form.waitFor({ state: "hidden" });
  const follow = await followRun(page, run);
  await follow.locator("q").filter({ hasText: /This local test/ }).waitFor();
  await window.still(page);
  const [reply] = await Promise.all([page.waitForResponse("**/api/run/stop"), page.keyboard.press("F9")]);
  const stopped = await reply.json();
  assert.equal(stopped.run_id, run.run_id);
  assert.equal(stopped.state, "stopped");
  await button(follow, `Let ${run.name} go on`).waitFor();
  window.clean(page);
});

test("Even with Apply ready, repeated Enter only reads and the named choice alone admits extra work", async t => {
  const changes = { "times.md": "Sailing times\n", "extra.md": "Extra note\n" };
  const { page, panel, read, decisions, undo } = await review(t, changes, ["times.md"]);
  const lines = panel.getByRole("region", { name: "The lines" });
  const extra = panel.getByRole("checkbox", { name: /Include additional changes: extra\.md/ });
  const apply = button(panel, "Apply 1 change to Crossing");
  const card = page.getByRole("article").filter({ has: panel });
  assert.equal(await card.locator("button kbd:visible").filter({ hasText: /^Esc$/i }).count(), 1);
  const enter = panel.locator("button kbd:visible").filter({ hasText: /^Enter$/ });
  assert(await apply.isEnabled());
  for (const [index, path] of Object.keys(changes).entries()) {
    const row = panel.locator("[data-sentence]").nth(index);
    await row.focus();
    assert.equal(await enter.count(), 0);
    await enterTwice(page, row);
    assert(await lines.evaluate(el => el === document.activeElement));
    assert.equal(await enter.count(), 0);
    await lines.getByText(path, { exact: true }).waitFor();
    await enterTwice(page, lines);
    await enterTwice(page, lines.locator(".source").first());
  }
  await enterTwice(page, panel.getByRole("region", { name: "The sentences" }));
  const send = panel.getByRole("textbox", { name: "What should be different?" });
  await enterTwice(page, send);
  assert.equal(await enter.count(), 0);
  await send.fill("Just the times?");
  assert.equal(await enter.count(), 1);
  assert(await button(panel, "Send it back").locator("kbd").isVisible());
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
  const width = await card.evaluate(el => el.offsetWidth);
  await enterTwice(page, button(panel, "Review again"));
  await apply.waitFor();
  await window.still(page);
  assert(await card.evaluate(el => el.offsetWidth) > width, "Reopening restores the wide review");
  assert(!await extra.isChecked());
  await extra.press("Space");
  await enterTwice(page, button(panel, "Show the lines for change 2"));
  assert.deepEqual(await files(), []);
  await enterTwice(page, button(panel, /Apply all to/));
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
  const extra = panel.getByRole("checkbox", { name: /Include additional changes: extra\.md/ });
  const apply = button(panel, "Apply 2 changes to Crossing");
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
  const all = button(panel, /Apply all to/);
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
  const apply = button(panel, /Apply \d+ changes? to Crossing/);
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

for (const [width, height] of [[1280, 720], [1920, 1080], [3440, 1440]]) {
  test(`A receipt stands beside the file one was in: ${width} by ${height}`, async t => {
    let was;
    const line = page => page.evaluate(() => {
      const box = one => (({ left, top, right, bottom }) => ({ left, top, right, bottom }))(one.getBoundingClientRect());
      const here = document.querySelector(".w-work-lines [data-here]");
      const inside = (one, other) => one.left >= other.left - 1 && one.top >= other.top - 1 && one.right <= other.right + 1 && one.bottom <= other.bottom + 1;
      const file = box(here.closest("[data-testid=thing]"));
      const receipt = document.querySelector(".w-agents-receipt")?.closest("[data-testid=thing]");
      const sky = box(document.querySelector(".w-sky"));
      return {
        text: here.textContent,
        top: Math.round(here.getBoundingClientRect().top),
        file, receipt: receipt && box(receipt),
        inSight: { file: inside(file, sky), receipt: receipt ? inside(box(receipt), sky) : null },
      };
    });
    const picture = async (page, name) => {
      if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, `receipt-${width}-${name}.png`) });
    };
    const { page, panel, undo } = await review(t, { "times.md": "Sailing times\n" }, undefined, { width, height }, async page => {
      const editor = await openFile(page, "ferry.md");
      for (let pages = 0; pages < 3; pages++) await page.keyboard.press("PageDown");
      await window.still(page);
      was = await line(page);
      await picture(page, "before");
      assert(await editor.evaluate(el => el === document.activeElement));
      return () => page.keyboard.press("Control+Shift+Enter");
    });
    await picture(page, "review");
    const isBeside = async when => {
      await window.still(page);
      await picture(page, when);
      const now = await line(page);
      assert.equal(now.text, was.text, when);
      assert.deepEqual(now.inSight, { file: true, receipt: true }, when);
      assert(now.receipt.left > now.file.right || now.receipt.bottom < now.file.top || now.receipt.top > now.file.bottom, when);
      assert(Math.abs(now.top - was.top) <= 1, `${when}: the line is at ${now.top} and was at ${was.top}`);
    };
    await button(panel, /Apply all to/).click();
    await button(panel, /^Undo:/).waitFor();
    await isBeside("put in");
    await undo();
    await isBeside("undone");
    await page.keyboard.press("Escape");
    await window.still(page);
    const now = await line(page);
    await picture(page, "back");
    assert.deepEqual([now.text, now.top], [was.text, was.top]);
    window.clean(page);
  });
}

test("A late receipt keeps the new draft in focus in a narrow window", async t => {
  const { page, panel, undo } = await review(t, { "late.md": "Morning\n" }, undefined, { width: 820, height: 740 });
  const release = Promise.withResolvers();
  const waiting = Promise.withResolvers();
  await page.route("**/api/run/apply", async route => {
    waiting.resolve();
    await release.promise;
    await route.continue();
  }, { times: 1 });
  const apply = button(panel, /Apply all to/);
  const width = await panel.evaluate(el => el.getBoundingClientRect().width);
  assert(width <= 820, "The complete decision fits inside the window");
  await apply.click();
  await waiting.promise;
  const ask = page.getByTestId("ask");
  try {
    await page.keyboard.press("Control+k");
    await ask.fill("The next question");
  } finally {
    release.resolve();
  }
  await panel.locator(".w-agents-receipt").waitFor();
  await window.still(page);
  assert(await ask.evaluate(el => el === document.activeElement));
  assert.equal(await ask.inputValue(), "The next question");
  await page.keyboard.press("Escape");
  await window.still(page);
  const receipt = panel.locator(".w-agents-receipt");
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, "returned-receipt.png") });
  const visible = await receipt.evaluate(el => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const bounds = el.closest(".w-full").getBoundingClientRect();
    return bounds.left >= sky.left - 1 && bounds.top >= sky.top - 1 &&
      bounds.right <= sky.right + 1 && bounds.bottom <= sky.bottom + 1;
  });
  assert(visible, "Escape must restore the receipt at its new position");
  assert(await receipt.evaluate(el => document.activeElement === el), "Focus returns to the receipt, not an action");
  await undo();
  window.clean(page);
});
