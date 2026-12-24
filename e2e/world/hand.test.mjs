// What a hand does to the view: it stays where one leaves it, a wheel moves it, Ctrl and the
// wheel goes closer to what is under the pointer, and there is always something to see.
//
//   node --test e2e/world/
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const card = id => `[data-testid="place-card"][data-id="${id}"]`;
const frame = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));

async function overview(options) {
  const page = await open(chrome, options);
  await ready(page);
  await page.keyboard.press("0");
  await still(page);
  return page;
}

/// Where the sheet and the layer under it are, to a fraction of a pixel.
function stands(page) {
  return page.evaluate(() => {
    const { left, top, width } = document.querySelector(".w-far").getBoundingClientRect();
    return { left, top, width };
  });
}

function isSamePlace(a, b, what) {
  for (const side of ["left", "top"]) {
    assert.ok(Math.abs(a[side] - b[side]) <= 1, `${what}: ${side} went from ${a[side]} to ${b[side]}`);
  }
}

/// How much can be seen of the longest line of text in the window that nothing cuts off above
/// or below. What a frame hides of a line that is too long doesn't count.
function longestLine(page) {
  return page.evaluate(() => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const near = document.querySelector("[data-testid=world][data-near]");
    const scene = document.querySelector(near ? ".w-near" : ".w-far");
    const words = document.createTreeWalker(scene, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    const shown = { opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true };
    const opening = text => {
      let { left, top, right, bottom } = sky;
      for (let one = text.parentElement; one !== scene; one = one.parentElement) {
        if (getComputedStyle(one).overflow === "visible") continue;
        const own = one.getBoundingClientRect();
        [left, top] = [Math.max(left, own.left), Math.max(top, own.top)];
        [right, bottom] = [Math.min(right, own.right), Math.min(bottom, own.bottom)];
      }
      return { left, top, right, bottom };
    };
    let longest = 0;
    while (words.nextNode()) {
      const text = words.currentNode;
      if (!text.data.trim() || !text.parentElement.checkVisibility(shown)) continue;
      range.selectNodeContents(text);
      const seen = opening(text);
      for (const line of range.getClientRects()) {
        const wide = Math.min(line.right, seen.right) - Math.max(line.left, seen.left);
        const isWhole = line.top >= seen.top - 1 && line.bottom <= seen.bottom + 1;
        if (isWhole && line.height > 6) longest = Math.max(longest, wide);
      }
    }
    return longest;
  });
}

test("Everything stays where a hand leaves it, until someone asks for all of it", async () => {
  const page = await overview();
  const all = await stands(page);
  const ways = {
    "a drag": async () => {
      await page.mouse.move(700, 470);
      await page.mouse.down();
      await page.mouse.move(560, 330, { steps: 6 });
      await page.mouse.up();
    },
    "the wheel": async () => {
      await page.mouse.move(700, 470);
      await page.mouse.wheel(0, 200);
    },
    "two fingers on a touchpad": async () => {
      await page.mouse.move(700, 470);
      for (let step = 0; step < 8; step += 1) await page.mouse.wheel(12, -20);
    },
  };
  for (const [way, go] of Object.entries(ways)) {
    await go();
    await frame(page);
    const left = await stands(page);
    assert.ok(Math.hypot(left.left - all.left, left.top - all.top) > 80, `${way} moves it`);
    await page.waitForTimeout(1000);
    isSamePlace(left, await stands(page), `A second after ${way}`);
    await page.keyboard.press("0");
    await still(page);
    isSamePlace(all, await stands(page), `Everything again after ${way}`);
  }
  clean(page);
});

test("Nobody can move away from everything there is", async () => {
  const page = await overview();
  await page.mouse.move(700, 470);
  for (const [across, down] of [[0, 9000], [9000, 0], [0, -30000], [-30000, 0]]) {
    await page.mouse.wheel(across, down);
    await still(page);
    assert.ok(await longestLine(page) >= 40, `Something is left after ${across}, ${down}`);
  }
  await page.locator(`${card("harbor")} button`).first().focus();
  await page.keyboard.press("Enter");
  await still(page);
  await page.locator('[data-testid="world"][data-near]').waitFor();
  await page.mouse.move(4, 300);
  for (const [across, down] of [[0, 9000], [9000, 0], [0, -30000], [-30000, 0]]) {
    await page.mouse.wheel(across, down);
    await still(page);
    assert.ok(await longestLine(page) >= 40, `Something of the project is left after ${across}, ${down}`);
  }
  clean(page);
});

test("Going closer keeps what is under the pointer and never ends in an empty window", async () => {
  const page = await overview();
  for (let spot = 0; spot < 10; spot += 1) {
    const at = [90 + (spot % 5) * 315, spot < 5 ? 210 : 660];
    await page.keyboard.press("0");
    await still(page);
    await page.mouse.move(...at);
    await page.keyboard.down("Control");
    for (let turn = 1; turn <= 30; turn += 1) {
      await page.mouse.wheel(0, -100);
      await frame(page);
      assert.ok(await longestLine(page) >= 40, `Empty at ${at} after ${turn} turns`);
    }
    const closest = await where(page);
    await page.mouse.wheel(0, 100);
    await frame(page);
    assert.notEqual((await where(page)).view, closest.view, `The first turn back at ${at} is seen`);
    for (let turn = 0; turn < 30; turn += 1) await page.mouse.wheel(0, 100);
    await page.keyboard.up("Control");
    await still(page);
    assert.equal(await page.locator('[data-testid="world"][data-near]').count(), 0, "And back out again");
  }
  clean(page);
});

test("A spot stays under the pointer to the pixel", async () => {
  const page = await overview();
  const box = () => page.locator(`${card("moth")} button`).first().boundingBox();
  const before = await box();
  const at = { x: Math.round(before.x + before.width * 0.3), y: Math.round(before.y + before.height / 2) };
  await page.mouse.move(at.x, at.y);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -100);
  await page.mouse.wheel(0, -100);
  await frame(page);
  const later = await box();
  const grown = later.width / before.width;
  assert.ok(grown > 1.3 && grown < 1.6, `Two turns are ${grown} times as large`);
  assert.ok(Math.abs((at.x - later.x) - (at.x - before.x) * grown) <= 1, `${later.x} grew from ${before.x}`);
  await page.mouse.wheel(0, 100);
  await page.mouse.wheel(0, 100);
  await page.keyboard.up("Control");
  await still(page);
  const back = await box();
  assert.ok(Math.abs(back.x - before.x) <= 1 && Math.abs(back.y - before.y) <= 1, "And back is the same way");
  clean(page);
});
