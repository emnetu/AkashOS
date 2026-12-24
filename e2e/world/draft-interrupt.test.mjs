// Use a disposable project and an actual waiting practice run. WORLD_SERVICE embeds the window.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, afterEach, before, describe, test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";

const line = "let crossing_number = 27;";
const source = Array.from({ length: 96 }, (_, i) => i === 26 ? line : `// Ferry stop ${i + 1}`).join("\n") + "\n";
const question = "The next question";
let root, file, service, chrome, window;

before(async () => {
  assert(process.env.WORLD_SERVICE, "Set WORLD_SERVICE to akashd with the window built in");
  root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-interrupt-"));
  const project = join(root, "crossing"), data = join(root, "data"), keys = join(root, "keys"), scratch = join(root, "scratch");
  await Promise.all([join(project, "src"), data, keys, scratch].map(path => mkdir(path, { recursive: true })));
  file = join(project, "src", "board.rs");
  await writeFile(file, source);
  const socket = createServer().listen(Number(process.env.WORLD_TEST_PORT ?? 0), "127.0.0.1");
  await once(socket, "listening");
  const address = `127.0.0.1:${socket.address().port}`;
  socket.close();
  await once(socket, "close");
  service = spawn(process.env.WORLD_SERVICE, {
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: root, TMP: root,
      AKASH_ADDR: address, AKASH_PROJECT: project, AKASH_DATA: data, AKASH_KEYS: keys, AKASH_SCRATCH: scratch,
    },
    windowsHide: true, stdio: "ignore",
  });
  await once(service, "spawn");
  const origin = `http://${address}`;
  for (let left = 150; ; left--) {
    assert(left && service.exitCode === null, "The service did not start");
    if (await fetch(`${origin}/api/health`).then(response => response.ok, () => false)) break;
    await wait(100);
  }
  Object.assign(process.env, { WORLD_ORIGIN: origin, WORLD_DATA: data, WORLD_KEYS: keys });
  window = await import("./window.mjs");
  chrome = await window.browser();
});

afterEach(async t => {
  if (chrome) await window.leave(chrome, t);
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

async function visit(surface) {
  const [width, height] = surface === "overview" ? [1600, 1000] : surface === "selected code" ? [1920, 1080] : [1440, 900];
  const page = await window.open(chrome, {
    hash: "#next", width, height, calm: surface === "answer",
    before: async page => {
      await window.first(page);
      await page.emulateMedia({ colorScheme: surface === "answer" ? "dark" : "light" });
    },
  });
  await window.ready(page);
  await window.still(page);
  if (surface === "overview") {
    await page.locator("[data-testid=world]:not([data-near])").waitFor();
  } else if (surface === "answer") {
    await page.keyboard.press("Control+k");
    await page.keyboard.type("show my mail");
    await page.keyboard.press("Enter");
    await page.locator(".w-answer-body").waitFor();
    await window.still(page);
    await page.locator(".w-answer-body button").first().focus();
  } else {
    await page.keyboard.press("1");
    await window.still(page);
    await page.keyboard.press("Control+p");
    await page.keyboard.type("board.rs");
    await page.keyboard.press("Enter");
    await page.locator(".w-work-lines:focus:not([aria-busy])").waitFor();
    await page.keyboard.press("Control+g");
    await page.keyboard.type("27");
    await page.keyboard.press("Enter");
    await page.locator(".w-work-lines:focus [data-here]").filter({ hasText: line }).waitFor();
    if (surface === "unsaved file") {
      await page.keyboard.press("End");
      await page.keyboard.type(" // local");
    }
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+End");
    await window.still(page);
  }
  return page;
}

async function editor(page) {
  return page.evaluate(() => {
    const code = document.querySelector(".w-work-lines");
    if (!code) return null;
    return {
      text: code.textContent, here: code.querySelector("[data-here]").textContent,
      selected: getSelection().toString(), focus: code === document.activeElement,
      state: document.querySelector(".w-work-said").textContent,
    };
  });
}

const field = page => page.getByTestId("ask");
const draft = page => field(page).evaluate(input => [
  document.activeElement === input, input.value, input.selectionStart, input.selectionEnd, input.selectionDirection,
]);

async function leaveAndReturn(page, key) {
  await page.keyboard.press(key);
  await page.locator(key === "F1" ? ".w-keys:focus" : '[data-id="agents/question"] input:focus').waitFor();
  await window.still(page);
  await page.keyboard.press("Escape");
  await window.still(page);
}

async function interrupt(page, key, direction) {
  const before = await editor(page);
  const from = await window.where(page);
  await page.keyboard.press("Control+k");
  await page.keyboard.type(question);
  await page.keyboard.press("Home");
  const forward = direction === "forward";
  for (let i = 0; i < (forward ? 4 : 8); i++) await page.keyboard.press("ArrowRight");
  for (let i = 0; i < 4; i++) await page.keyboard.press(forward ? "Shift+ArrowRight" : "Shift+ArrowLeft");
  const expected = [true, question, 4, 8, direction];
  assert.deepEqual(await draft(page), expected);
  await leaveAndReturn(page, key);
  const back = await draft(page);
  const picture = process.env.SHOTS && before?.here === line && direction === "forward";
  if (picture) await page.screenshot({ path: join(process.env.SHOTS, `${key}-back.png`) });
  // Type before asserting so a regression records the actual destination of these keys.
  await page.keyboard.type("last");
  await window.still(page);
  const typed = await draft(page);
  const now = await editor(page);
  if (picture) await page.screenshot({ path: join(process.env.SHOTS, `${key}-typed.png`) });
  assert.deepEqual({ back, typed, line: now?.here }, {
    back: expected, typed: [true, "The last question", 8, 8, "forward"], line: before?.here,
  });
  if (before) {
    assert.equal(now.text, before.text);
    assert.equal(now.state, before.state);
  }
  if (direction === "backward") {
    await page.keyboard.press("ArrowRight");
    await leaveAndReturn(page, key);
    assert.deepEqual(await draft(page), [true, "The last question", 9, 9, "forward"]);
    await page.keyboard.type("small ");
    assert.equal(await field(page).inputValue(), "The last small question");
  }
  await page.keyboard.press("Escape");
  await window.still(page);
  assert.deepEqual(await editor(page), before);
  const after = await window.where(page);
  assert.deepEqual([after.focus, after.inside, after.view], [from.focus, from.inside, from.view]);
  assert.equal(await readFile(file, "utf8"), source);
}

async function startPractice() {
  const page = await visit("overview");
  await page.keyboard.press("1");
  await window.still(page);
  await page.keyboard.press("Control+Shift+Enter");
  await page.getByRole("textbox", { name: "What should the agent do?" }).fill("Check the ferry schedule.");
  await page.getByRole("button", { name: "Start practice agent" }).click();
  await page.locator('[data-testid=flag][data-count="1"]').waitFor();
  window.clean(page);
  await page.context().close();
}

for (const key of ["F1", "F8"]) describe(`Draft interrupted by ${key}`, () => {
  if (key === "F8") before(startPractice);
  for (const surface of ["selected code", "unsaved file", "answer", "overview"]) {
    test(`${key} and Esc return to the draft above ${surface}`, async () => {
      const page = await visit(surface);
      if (key === "F8") await page.locator('[data-testid=flag][data-count="1"]').waitFor();
      const before = await editor(page);
      if (surface === "selected code" || surface === "unsaved file") {
        assert.equal(before.selected, surface === "selected code" ? line : `${line} // local`);
        assert.equal(before.state, surface === "selected code" ? "Saved" : "Draft · not saved");
        assert.ok(before.focus);
      }
      for (const direction of ["forward", "backward"]) await interrupt(page, key, direction);
      window.clean(page);
      await page.context().close();
    });
  }
});

test("Esc on a submitted miss returns to the selected line", async () => {
  const page = await visit("selected code");
  const before = await editor(page);
  assert.equal(before.selected, line);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("zebra crossing");
  await page.keyboard.press("Enter");
  await page.getByTestId("said").getByText(/^Nothing/).waitFor();
  await page.keyboard.press("Escape");
  await window.still(page);
  assert.deepEqual(await editor(page), before);
  await page.keyboard.type("last");
  assert.equal((await editor(page)).here, "last");
  assert.equal(await readFile(file, "utf8"), source);
  window.clean(page);
  await page.context().close();
});
