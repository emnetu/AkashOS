// What was asked never leaves the window. It stands in the field until it stands above its
// answer, and nothing crosses the window in between. Needs a service with the sample's mail
// and a project called lighthouse.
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
    const readable = one => {
      const { x, y } = one.getBoundingClientRect();
      const shown = one.checkVisibility({ opacityProperty: true, visibilityProperty: true });
      return shown && x >= 0 && y >= 0 && x < innerWidth && y < innerHeight;
    };
    port1.onmessage = () => {
      const field = document.querySelector("[data-testid=ask]");
      const seen = field.value === words ? ["field"] : [];
      // Whatever carries the words counts, so a copy under way would be found too. Only the
      // list above the field may offer them again.
      for (const one of document.querySelectorAll("body *")) {
        if (one.closest(".w-ask-more")) continue;
        const says = [...one.childNodes].some(node => node.nodeType === 3 && plain(node.data) === words);
        if (says && !older.has(one) && readable(one)) seen.push(one.matches("[data-asked]") ? "answer" : "copy");
      }
      frames.push(seen);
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

/// The words are there once in every frame, first in the field and then above their answer.
function staysOnce(frames) {
  const told = frames.map(seen => seen.join("+") || "nothing").join(" ");
  assert.match(told, /^(field )+answer( answer)*$/);
}

for (const [width, height] of [[1280, 720], [1920, 1080], [3440, 1440]]) {
  test(`What was asked stands in the field until it stands above its answer, from everywhere: ${width} by ${height}`, async () => {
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
  assert.ok(await page.locator("[data-asked]").first().isVisible());
  clean(page);
});

test("Without movement the words are there at once", async () => {
  const page = await overview({ calm: true });
  staysOnce(await ask(page, words));
  clean(page);
});
