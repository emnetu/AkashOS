// What was asked never leaves the window. It stands in the field, goes to the top of its
// answer and stays there. Only a hand is faster. Needs a service with the sample's mail.
//
//   node --test e2e/world/asked.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const words = "show my mail";
const card = (page, name) => page.getByTestId("place-card").filter({ hasText: name });

async function overview(options) {
  const page = await open(chrome, { hash: "#next", ...options });
  await ready(page);
  await page.keyboard.press("0");
  await still(page);
  // A folder without a repository says so while the page loads.
  page.wrong.length = 0;
  return page;
}

/// From now on, notes after every frame where the words can be read, but for older answers.
function watch(page, words) {
  return page.evaluate(words => {
    const plain = text => text.replace(/\s+/g, " ").trim();
    const frames = (window.frames_seen = []);
    const older = new Set(document.querySelectorAll("[data-asked]"));
    const { port1, port2 } = new MessageChannel();
    const next = () => requestAnimationFrame(() => port2.postMessage(0));
    const line = (kind, one) => {
      const range = document.createRange();
      range.selectNodeContents(one);
      const { x, y, height } = range.getClientRects()[0];
      return { kind, x, y: y + height / 2 };
    };
    const readable = one => {
      const { x, y } = one.getBoundingClientRect();
      const shown = one.checkVisibility({ opacityProperty: true, visibilityProperty: true });
      return shown && x >= 0 && y >= 0 && x < innerWidth && y < innerHeight;
    };
    port1.onmessage = () => {
      const seen = [];
      const field = document.querySelector("[data-testid=ask]");
      if (field.value === words) {
        const { x, y, height } = field.getBoundingClientRect();
        seen.push({ kind: "field", x: x + parseFloat(getComputedStyle(field).paddingLeft), y: y + height / 2 });
      }
      for (const [kind, name] of [["line", ".w-ask-sent"], ["answer", "[data-asked]"]]) {
        for (const one of document.querySelectorAll(name)) {
          if (!older.has(one) && plain(one.textContent) === words && readable(one)) seen.push(line(kind, one));
        }
      }
      frames.push({ at: performance.now(), seen });
      if (window.frames_seen === frames) next();
    };
    next();
  }, words);
}

const seen = page => page.evaluate(() => {
  const frames = window.frames_seen;
  window.frames_seen = null;
  return frames;
});

const kinds = frames => frames.map(({ seen }) => seen.map(({ kind }) => kind).join("+") || "nothing");
const apart = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);

/// Types a question, and gives every frame from `Enter` until the answer rests.
async function ask(page, words) {
  const answers = page.locator("[data-asked]");
  const before = await answers.count();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await watch(page, words);
  await page.waitForFunction(() => window.frames_seen.length > 1);
  await page.keyboard.press("Enter");
  await answers.nth(before).waitFor({ state: "attached" });
  await still(page);
  await page.waitForTimeout(300);
  return seen(page);
}

/// The words are there once in every frame, and on their way they only come closer.
function staysOnce(frames) {
  const told = kinds(frames).join(" ");
  assert.ok(frames.every(({ seen }) => seen.length === 1), told);
  const way = frames.map(({ seen: [one] }) => one);
  const end = way.at(-1);
  assert.equal(end.kind, "answer", told);
  const last = way.findLastIndex(({ kind }) => kind === "field");
  const line = way.slice(last + 1).filter(({ kind }) => kind === "line");
  assert.ok(line.length > 2, `It goes there: ${told}`);
  assert.ok(apart(way[last], line[0]) < 80, `It sets off ${apart(way[last], line[0])} away from the field`);
  let left = Infinity;
  for (const one of line) {
    assert.ok(apart(one, end) <= left + 1, `It went back: ${JSON.stringify(way)}`);
    left = apart(one, end);
  }
  assert.ok(left < 12, `It stops ${left} before the answer`);
}

for (const [width, height] of [[1280, 720], [1920, 1080], [3440, 1440]]) {
  test(`What was asked goes to its answer, from everywhere: ${width} by ${height}`, async () => {
    const page = await overview({ width, height });
    staysOnce(await ask(page, words));
    staysOnce(await ask(page, words));
    await page.keyboard.press("0");
    await still(page);
    await card(page, "lighthouse").first().locator("button").first().click();
    await page.locator('[data-testid="world"][data-near]').waitFor();
    await still(page);
    staysOnce(await ask(page, words));
    clean(page);
  });
}

test("Who writes on isn't kept waiting by what they asked", async () => {
  const page = await overview();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.keyboard.press("Enter");
  await page.locator("[data-asked]").first().waitFor({ state: "attached" });
  await page.keyboard.type("tasks");
  assert.equal(await page.getByTestId("ask").inputValue(), "tasks");
  assert.equal(await page.locator(".w-ask-sent, [data-comes]").count(), 0);
  assert.ok(await page.locator("[data-asked]").first().isVisible());
  clean(page);
});

test("Without movement the words are there at once", async () => {
  const page = await overview({ calm: true });
  const frames = await ask(page, words);
  assert.ok(frames.every(({ seen }) => seen.length === 1 && seen[0].kind !== "line"), kinds(frames).join(" "));
  clean(page);
});
