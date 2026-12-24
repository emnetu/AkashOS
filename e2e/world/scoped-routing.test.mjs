// Run alone with WORLD_SERVICE pointing to an akashd with its window built in.
// The projects, practice copies and window are real. No glance or request is intercepted.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";

const projects = ["boats", "crossing", "foldmouth"];
const source = "fn shore_light() {}\n";
const field = page => page.getByTestId("ask");
const status = page => page.getByTestId("said");
let root, service, window, chrome, review, waiting;

before(async () => {
  assert(process.env.WORLD_SERVICE, "Set WORLD_SERVICE to akashd with its window built in");
  root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-routing-"));
  const data = join(root, "data"), keys = join(root, "keys"), scratch = join(root, "scratch");
  const grants = projects.map(name => ({ path: join(root, name) }));
  for (const path of [data, keys, scratch, ...grants.map(g => g.path)]) await mkdir(path);
  for (const name of projects) await writeFile(join(root, name, "README.md"), `# ${name}\n`);
  await mkdir(join(root, "foldmouth", "src"));
  await writeFile(join(root, "foldmouth", "src", "shore light.rs"), source);

  const socket = createServer().listen(Number(process.env.WORLD_TEST_PORT ?? 0), "127.0.0.1");
  await once(socket, "listening");
  const address = `127.0.0.1:${socket.address().port}`;
  socket.close();
  await once(socket, "close");
  service = spawn(process.env.WORLD_SERVICE, {
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: root, TMP: root,
      AKASH_ADDR: address, AKASH_DATA: data, AKASH_KEYS: keys, AKASH_SCRATCH: scratch,
      AKASH_PROJECTS: JSON.stringify(grants),
    },
    windowsHide: true, stdio: "ignore",
  });
  await once(service, "spawn");
  const origin = `http://${address}`;
  for (let left = 150; ; left--) {
    assert(left && service.exitCode === null, "The routing service did not start");
    if (await fetch(`${origin}/api/health`).then(r => r.ok, () => false)) break;
    await wait(100);
  }
  Object.assign(process.env, { WORLD_ORIGIN: origin, WORLD_DATA: data, WORLD_KEYS: keys });
  window = await import("./window.mjs");
  chrome = await window.browser();
  const page = await desk();
  const { places } = await api(page, "/api/world");
  const start = (name, task) => api(page, "/api/run/start", {
    project_id: places.find(place => place.name === name).project, task, with: { agent: "practice" },
  });
  review = await start("boats", "Check the lantern title");
  waiting = await start("crossing", "Check the ferry schedule");
  const { question } = await state(page, review, "needs_you");
  const choice = question.choices.findIndex(option => option.writes.some(file => file.path === "practice-run.md"));
  assert.notEqual(choice, -1);
  await api(page, "/api/run/answer", {
    run_id: review.run_id, question_id: question.question_id, answer: { with: "choice", choice },
  });
  await state(page, review, "ready");
  await state(page, waiting, "needs_you");

  // The first lookup can start the index. Wait for a known path before testing an absent one.
  const place = places.find(place => place.name === "foldmouth");
  for (let seq = 1; ; seq++) {
    const { offers } = await api(page, "/api/glance", { seq, query: 'open "src/shore light.rs"', at: place.id });
    if (offers[0]?.deed.do === "open_file" && offers[0].deed.project === place.project) break;
    assert(seq < 50, "The service could not find the existing project file");
    await wait(100);
  }
  await page.context().close();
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

function api(page, path, body) {
  return page.evaluate(async ({ path, body }) => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window"), "content-type": "application/json" };
    const result = await fetch(path, { headers, method: body ? "POST" : "GET", body: JSON.stringify(body) });
    if (!result.ok) throw new Error(`${path} returned ${result.status}`);
    return result.json();
  }, { path, body });
}

async function state(page, run, expected) {
  for (let left = 150; ; left--) {
    const { run: current } = await api(page, "/api/run/get", { run_id: run.run_id });
    assert.equal(current.by.agent, "practice");
    if (current.state === expected) return current;
    assert(left && current.state === "working", `${current.name} is ${current.state}, expected ${expected}`);
    await wait(100);
  }
}

async function desk(t, project) {
  const page = await window.open(chrome, { hash: "#next", width: 1920, height: 1080 });
  t?.after(() => page.context().close());
  page.setDefaultTimeout(7000);
  await window.ready(page);
  await page.keyboard.press("0");
  await window.still(page);
  if (project) {
    await page.getByRole("list", { name: "Projects" }).getByRole("button", { name: project, exact: true }).click();
    await page.getByTestId("place").getByRole("heading", { name: project, exact: true }).waitFor();
    await window.still(page);
  }
  return page;
}

async function enter(page, words) {
  await page.keyboard.press("Control+k");
  const calls = [];
  const record = request => {
    const path = new URL(request.url()).pathname;
    if (/^\/api\/(ask|run\/(start|preview|answer|apply|resume|review|stop))$/.test(path)) {
      calls.push(path === "/api/run/review" ? request.postDataJSON().run_id : path);
    }
  };
  page.on("request", record);
  const final = page.waitForResponse(r => new URL(r.url()).pathname === "/api/glance" &&
    r.request().postDataJSON().query === words);
  await field(page).fill(words);
  await (await final).finished();
  await page.getByRole("option", { selected: true }).waitFor();
  await page.keyboard.press("Enter");
  await window.still(page);
  if (process.env.SHOTS) {
    const name = words.replace(/[^a-z0-9.]+/gi, "-");
    await page.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });
  }
  return calls;
}

async function miss(page, words, expected) {
  const things = () => page.getByTestId("thing").evaluateAll(all => all.map(el => el.dataset.id));
  const before = await things();
  const calls = await enter(page, words);
  assert.equal(await status(page).innerText(), expected, words);
  assert.deepEqual(await things(), before);
  assert.equal(await page.getByRole("option").count(), 0);
  assert.equal(await field(page).inputValue(), words);
  assert.ok(await field(page).evaluate(el => el === document.activeElement));
  await page.keyboard.press("End");
  await page.keyboard.type("?");
  assert.equal(await field(page).inputValue(), words + "?");
  await page.keyboard.press("Escape");
  await window.still(page);
  assert.deepEqual(calls, [], "A scoped miss should not ask, start an agent or open a review");
  window.clean(page);
}

for (const [label, request] of [
  ["by project", () => "Open the pending agent review in boats"],
  ["by agent and project", name => `Open the pending agent review from ${name} in boats`],
  ["by the agent's result", name => `Show ${name}'s result in boats`],
]) {
  test(`Enter opens the review ${label} while another project has a question`, async t => {
    const page = await desk(t);
    const words = request(review.name);
    const calls = await enter(page, words);
    const result = page.locator(`[data-id="agents/review/${review.run_id}"]`);
    const sheet = result.getByRole("region", { name: "Review the result" });
    assert(!calls.includes("/api/ask"), `${words} fell through to Ask`);
    await sheet.getByRole("button", { name: "Apply 1 change to boats" }).waitFor();
    await window.still(page);
    const text = await sheet.innerText();
    assert.match(text, /practice-run\.md/);
    assert.match(text, /practice-run\.unmentioned\.md/);
    assert.equal(await page.locator('[data-id="agents/question"], .w-answer-body').count(), 0);
    assert.equal((await state(page, review, "ready")).can_undo, false);
    assert.equal((await state(page, waiting, "needs_you")).question.state.is, "open");
    assert.deepEqual(calls, [review.run_id], words);
    assert.deepEqual(await readdir(join(root, "boats")), ["README.md"]);
    assert.equal(await readFile(join(root, "boats", "README.md"), "utf8"), "# boats\n");
    window.clean(page);
  });
}

for (const [kind, project] of [["question", "boats"], ["review", "crossing"]]) {
  test(`A pending ${kind} in another project cannot answer for ${project}`, async t => {
    const page = await desk(t);
    await miss(page, `Open the pending agent ${kind} in ${project}`, `No pending agent ${kind} in ${project}.`);
  });
}

test("A review cannot stand in for a question from the same agent", async t => {
  const page = await desk(t);
  await miss(page, `Open the pending agent question from ${review.name} in boats`,
    `No pending agent question from ${review.name} in boats.`);
});

test("Naming the right agent in the wrong project cannot open the review", async t => {
  const page = await desk(t);
  await miss(page, `Open the pending agent review from ${review.name} in crossing`,
    `No pending agent review from ${review.name} in crossing.`);
});

for (const path of ['"src/missing room.rs"', "src/missing.rs"]) {
  test(`An absent path stays in its project: ${path}`, async t => {
    const page = await desk(t, "foldmouth");
    await enter(page, 'open "src/shore light.rs"');
    const editor = page.getByRole("textbox", { name: "src/shore light.rs", exact: true });
    await editor.getByText("shore_light", { exact: false }).first().waitFor();
    await window.still(page);
    await miss(page, `open ${path}`, `Couldn't find “${path.replaceAll('"', "")}” in foldmouth.`);
  });
}

test("Stopping the waiting agent retires its question and a miss preserves an unrelated Undo", async t => {
  const page = await desk(t);
  const words = "Open the pending agent question in crossing";
  await enter(page, words);
  const sheet = page.getByRole("region", { name: "A question", exact: true });
  await sheet.getByText(waiting.task).waitFor();
  const stopped = page.waitForResponse("**/api/run/stop");
  await page.keyboard.press("F9");
  assert.equal((await (await stopped).json()).run_id, waiting.run_id);
  await state(page, waiting, "stopped");
  await window.still(page);

  await enter(page, "make it darker");
  const undo = status(page).getByRole("button", { name: /^Undo/ });
  await undo.waitFor();
  const [change] = (await api(page, "/api/history")).entries;
  assert.equal(change.target.setting, "appearance");
  const original = await status(page).innerText();
  await miss(page, words, "No pending agent question in crossing.");
  assert.equal(await status(page).innerText(), original);
  const undone = page.waitForResponse("**/api/history/*/undo");
  await undo.click();
  const outcome = await (await undone).json();
  assert.equal(outcome.undone.seq, change.seq);
  assert.equal(outcome.now.settings.appearance, "auto");
  await state(page, waiting, "stopped");
  assert.equal((await api(page, "/api/run/updates", { after: 0 })).runs.length, 2);
  window.clean(page);
});
