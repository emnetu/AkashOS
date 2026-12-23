// What someone sees fits the window they have now: opened again in another size, with larger
// text, and while the size changes. Needs a service with the sample world and a project.
//
//   node --test e2e/world/fit.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { memory } from "./memory.mjs";
import { browser, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const large = { width: 1440, height: 900 };
const small = { width: 1280, height: 720 };
const wide = { width: 1920, height: 1080 };
const widest = { width: 3440, height: 1440 };
const project = ".w-head .w-name, .w-head .w-line, .w-need, [data-testid=place] [data-testid=thing]";
const heading = ".w-head .w-name, .w-head .w-line";
const opened = "[data-testid=thing][data-loose]";

async function look(kept, size) {
  const page = await open(chrome, { ...size, hash: "#next", before: kept.before });
  await ready(page);
  await still(page);
  return page;
}

async function enter(page, kept) {
  await page.locator(`[data-testid="place-card"][data-id="${kept.project}"] button`).first().click();
  await page.locator("[data-testid=place] [data-testid=thing]").first().waitFor();
  await still(page);
}

/// Does something, and closes the window once the service knows the view it has led to: one
/// inside a project, and none after it.
async function leaveAfter(page, kept, action) {
  await action();
  await still(page);
  let told;
  for (let tries = 0; tries < 10 && !(kept.view?.zoom > 0.42 && kept.view === told); tries += 1) {
    told = kept.view;
    await page.waitForTimeout(1200);
  }
  assert.ok(kept.view?.zoom > 0.42, "The service knows the view");
  await page.context().close();
}

/// What isn't whole in sight, of everything this finds.
function cutOff(page, what) {
  return page.evaluate(what => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const parts = [...document.querySelectorAll(what)]
      .map(part => [part, part.getBoundingClientRect()])
      .filter(([, box]) => box.width > 0 && box.height > 0);
    if (!parts.length) return [`nothing is there: ${what}`];
    return parts
      .filter(([, box]) => box.left < sky.left - 0.5 || box.top < sky.top - 0.5 || box.right > sky.right + 0.5 || box.bottom > sky.bottom + 0.5)
      .map(([part, box]) => `${part.dataset.id ?? part.className} at ${[box.left, box.top, box.right, box.bottom].map(Math.round)}`);
  }, what);
}

async function resize(page, size) {
  await page.setViewportSize(size);
  await still(page);
}

for (const [was, now, text] of [[large, small, 15], [small, large, 15], [large, small, 22], [large, wide, 15], [small, widest, 15], [widest, small, 22]]) {
  const sizes = `${was.width} by ${was.height}, then ${now.width} by ${now.height}`;
  test(`A project is seen as if one had just gone there: ${sizes}, text ${text}`, async () => {
    const kept = memory();
    const before = await look(kept, was);
    await leaveAfter(before, kept, () => enter(before, kept));
    kept.text = text;
    const page = await look(kept, now);
    assert.deepEqual(await cutOff(page, project), []);
    const { view } = await where(page);
    await page.keyboard.press("0");
    await still(page);
    await enter(page, kept);
    assert.equal((await where(page)).view, view);
    await page.context().close();
  });
}

test("What was open beside a project is gone after a restart, and leaves no empty view", async () => {
  const kept = memory();
  const before = await look(kept, large);
  await enter(before, kept);
  await leaveAfter(before, kept, () => before.keyboard.press("Control+,"));
  const page = await look(kept, small);
  assert.deepEqual(await cutOff(page, project), []);
  await page.context().close();
});

test("From something that was opened far below a project, a restart leads back into the project", async () => {
  const kept = memory();
  const before = await look(kept, large);
  await leaveAfter(before, kept, () => enter(before, kept));
  kept.view.y += 900;
  const page = await look(kept, large);
  assert.deepEqual(await cutOff(page, project), []);
  await page.context().close();
});

test("An answer that is kept beside a project is still there after a restart, below the same heading", async () => {
  const kept = memory();
  const before = await look(kept, large);
  await enter(before, kept);
  await before.keyboard.press("Control+k");
  await before.keyboard.type("show my mail");
  await before.keyboard.press("Enter");
  await before.locator(".w-answer-body h1").waitFor();
  await leaveAfter(before, kept, async () => {
    await still(before);
    await before.locator(".w-answer-body [data-testid=pin]").click();
    await before.waitForTimeout(1200);
    await before.keyboard.press("Escape");
    await before.keyboard.press("ArrowLeft");
  });
  assert.equal(kept.answers.length, 1);
  const page = await look(kept, large);
  assert.deepEqual(await cutOff(page, `${heading}, ${opened}`), []);
  await page.context().close();
});

test("A window that changes its size keeps the project whole, and gives the old view back", async () => {
  const kept = memory();
  const page = await look(kept, large);
  await enter(page, kept);
  const { view } = await where(page);
  // In the work, which is part of the project.
  await page.locator("[data-testid=place] [data-testid=thing]").first().click({ position: { x: 300, y: 200 } });
  await still(page);
  for (const size of [{ width: 1390, height: 840 }, small, widest, wide]) {
    await resize(page, size);
    assert.deepEqual(await cutOff(page, project), []);
  }
  await resize(page, large);
  assert.equal((await where(page)).view, view);
  await page.context().close();
});

test("What is open stays in sight beside the project in every window, and Esc leads back to a whole project", async () => {
  const kept = memory();
  const page = await look(kept, large);
  await enter(page, kept);
  await page.keyboard.press("Control+,");
  await page.locator(opened).waitFor();
  await still(page);
  const { view } = await where(page);
  for (const size of [large, small, widest, wide]) {
    await resize(page, size);
    assert.deepEqual(await cutOff(page, `${project}, ${opened}`), [], `${size.width} by ${size.height}`);
  }
  await resize(page, large);
  assert.equal((await where(page)).view, view);
  await resize(page, small);
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await cutOff(page, project), []);
  await page.context().close();
});

test("Larger text leaves the project whole", async () => {
  const kept = memory();
  const page = await look(kept, small);
  await enter(page, kept);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("text size 22");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector(".w").style.getPropertyValue("--w-size") === "22");
  await still(page);
  assert.deepEqual(await cutOff(page, project), []);
  await page.context().close();
});

test("When a hand has moved the heading out of sight, its name above the world leads back to it", async () => {
  const kept = memory();
  const page = await look(kept, small);
  await enter(page, kept);
  const { view } = await where(page);
  const name = page.locator(".w-here button");
  assert.equal(await name.count(), 0);
  await page.mouse.move(20, 400);
  await page.mouse.down();
  await page.mouse.move(420, 120, { steps: 6 });
  await page.mouse.up();
  await still(page);
  assert.notDeepEqual(await cutOff(page, heading), []);
  await name.click();
  await still(page);
  assert.equal((await where(page)).view, view);
  assert.equal(await name.count(), 0);
  await page.context().close();
});
