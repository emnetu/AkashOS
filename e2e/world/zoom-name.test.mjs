// The first step onto the overview must show the selected project's name.
// Needs a service with a project. The folder without Git and the finished run are local to this window.
import assert from "node:assert/strict";
import test from "node:test";
import { agent, memory } from "./memory.mjs";
import { browser, clean, open, ready, still } from "./window.mjs";

const pointer = { x: 1400, y: 405 };
const name = "Lantern";

async function lantern(chrome) {
  const kept = memory({
    change(place) {
      place.name = name;
      place.hint = null;
      place.standing = { line: "", since_ms: null, pace: "quiet", needs: [] };
    },
    runs(place) {
      const run = agent(place, "Kite", "ready", "Practice only.");
      run.by = { agent: "practice" };
      run.task = "Write a short note for the garden walk.";
      run.seen = true;
      run.last.kind = "undone";
      return [run];
    },
  });
  const page = await open(chrome, {
    hash: "#next", width: 1600, height: 1000,
    before: async page => {
      await page.emulateMedia({ colorScheme: "light" });
      await kept.before(page);
      await page.route("**/api/live/repository", route => route.fulfill({
        status: 404, json: { message: "This folder has no Git repository." },
      }));
      await page.route("**/api/live/search", route => route.fulfill({ json: {
        matches: [{ kind: "name", path: "README.md", score: 100, positions: [], private: false }],
        cursor: null, partial: false,
      } }));
      await page.route("**/api/live/read", route => route.fulfill({ json: {
        text: "# Lantern\n\nA walk through the gardens.\n\nThe glasshouse opens at nine.\nMeet at the copper gate.\nFollow the path past the pond.\n",
        revision: "",
      } }));
    },
  });
  await ready(page);
  await page.keyboard.press("1");
  await still(page);
  await page.keyboard.press("Control+p");
  await page.getByTestId("ask").fill("file README.md");
  await page.keyboard.press("Enter");
  await page.locator(".w-work-lines:focus .w-work-line").first().waitFor();
  await page.locator('[data-id^="agents/run/"]:not([data-near]) .w-short')
    .filter({ hasText: /Practice run Kite.*Undone/ }).waitFor();
  await still(page);
  return page;
}

// Measure the text itself. A wide, focused button can cover the screen while its name is outside.
async function selected(page, when) {
  const mark = await page.evaluate(() => {
    const label = document.querySelector(".w-card[data-chosen] .w-way-in:focus .project-name > span");
    if (!label) return null;
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(label);
    const { left, top, right, bottom } = range.getBoundingClientRect();
    const whole = left >= sky.left && top >= sky.top && right <= sky.right && bottom <= sky.bottom;
    const visible = label.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    const zoom = new DOMMatrix(getComputedStyle(document.querySelector(".w-world")).transform).a;
    return { name: label.textContent, left, top, right, bottom, zoom, whole, visible };
  });
  assert.ok(mark, `The selected project has focus ${when}`);
  assert.equal(mark.name, name);
  assert.ok(mark.whole && mark.visible && mark.right > mark.left && mark.bottom > mark.top,
    `${when}: ${JSON.stringify(mark)}`);
  return mark;
}

async function turn(page, delta) {
  const previous = await page.locator(".w-world").evaluate(world => world.style.transform);
  await page.mouse.wheel(0, delta);
  await page.waitForFunction(previous => document.querySelector(".w-world").style.transform !== previous, previous);
}

async function release(page, from) {
  await page.keyboard.up("Control");
  await page.mouse.move(800, 700);
  await still(page);
  const to = await selected(page, "after release");
  assert.equal(to.zoom, from.zoom);
  assert.ok(Math.abs(to.left - from.left) <= 1 && Math.abs(to.top - from.top) <= 1, "The name stays where the wheel left it");
  return to;
}

test("Zooming out past the editor keeps a whole project name on the first turn back", async t => {
  const chrome = await browser();
  t.after(() => chrome.close());
  const page = await lantern(chrome);
  const near = page.locator("[data-testid=world][data-near]");
  assert.equal(await near.count(), 1);
  await page.mouse.move(pointer.x, pointer.y);
  await page.keyboard.down("Control");
  let entered = false;
  for (let step = 1; step <= 6; step++) {
    await turn(page, 33);
    if (!entered && !await near.count()) {
      await selected(page, `on entering the overview at step ${step}`);
      entered = true;
    }
  }
  assert.ok(entered, "Six wheel steps lead to the overview");
  const out = await release(page, await selected(page, "after six steps"));
  await page.mouse.move(pointer.x, pointer.y);
  await page.keyboard.down("Control");
  await turn(page, -33);
  const back = await release(page, await selected(page, "on the first turn back"));
  const scale = back.zoom / out.zoom;
  assert.ok(scale > 1, "The first turn back zooms in");
  for (const [side, at] of [["left", pointer.x], ["top", pointer.y]]) {
    const expected = at + (out[side] - at) * scale;
    assert.ok(Math.abs(back[side] - expected) <= 1, `${side} stays anchored at the pointer`);
  }
  clean(page);
});
