// Focus and return, with real clicks and keys. Every interruption leads back to the same
// line, caret, scroll position and view.
//
//   node --test e2e/world/
//
// WORLD_ORIGIN, WORLD_SERVICE, WORLD_DATA and WORLD_KEYS say which service to use.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const world = '[data-testid="world"]';
const thing = id => `[data-testid="thing"][data-id="${id}"]`;
const card = id => `[data-testid="place-card"][data-id="${id}"]`;

/// Goes into the first project's work and leaves the caret in the middle of it, with a
/// few characters selected and the text scrolled.
async function working(options) {
  const page = await open(chrome, options);
  await ready(page);
  await page.keyboard.press("1");
  await still(page);
  await page.keyboard.press("Enter");
  await still(page);
  await page.evaluate(() => {
    const text = document.activeElement;
    text.scrollTop = 420;
    text.setSelectionRange(1210, 1216, "forward");
  });
  const at = await where(page);
  assert.equal(at.focus, "TEXTAREA");
  assert.equal(at.inside, "harbor/work");
  assert.ok(at.scroll > 400, "The text can be scrolled");
  return { page, at };
}

async function comesBack(page, at, how) {
  await still(page);
  assert.deepEqual(await where(page), at, how);
}

test("What needs someone interrupts, and Esc leads back", async () => {
  const { page, at } = await working();
  await page.keyboard.press("F8");
  await still(page);
  const first = await where(page);
  assert.equal(first.focus, "offer");
  await page.keyboard.press("F8");
  await still(page);
  assert.notDeepEqual(await where(page), first, "F8 goes on to the next one");
  await page.keyboard.press("Shift+F8");
  await comesBack(page, first, "Shift+F8 goes back by one");
  await page.keyboard.press("Escape");
  await comesBack(page, at, "However many there were, one Esc leads back");
  clean(page);
});

test("Asking interrupts, and Esc leads back", async () => {
  const { page, at } = await working();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("kite");
  assert.equal((await where(page)).focus, "ask");
  await page.keyboard.press("Escape");
  await comesBack(page, at, "Out of the field");
  await page.keyboard.press("Control+k");
  await page.keyboard.type("keys");
  await page.keyboard.press("Enter");
  await page.locator(thing("help")).waitFor();
  await still(page);
  await page.keyboard.press("Escape");
  await comesBack(page, at, "What was asked for opens, and Esc leads to before the question");
  assert.equal(await page.locator(thing("help")).count(), 0);
  clean(page);
});

test("A look at everything leads back", async () => {
  const { page, at } = await working();
  await page.locator(".w-where button").first().click();
  await still(page);
  assert.equal(await page.locator(`${world}[data-near]`).count(), 0);
  await page.keyboard.press("Escape");
  await comesBack(page, at, "By a click on the line at the top");
  clean(page);
});

test("Something new stands beside the work without covering it", async () => {
  const { page, at } = await working();
  await page.keyboard.press("F1");
  const help = page.locator(thing("help"));
  await help.waitFor();
  await still(page);
  const boxes = await page.locator('[data-testid="thing"]').evaluateAll(things =>
    things.map(one => {
      const { left, top, right, bottom } = one.getBoundingClientRect();
      return { id: one.dataset.id, left, top, right, bottom };
    }),
  );
  const own = boxes.find(box => box.id === "help");
  for (const box of boxes.filter(box => box !== own)) {
    const apart = own.right <= box.left || own.left >= box.right || own.bottom <= box.top || own.top >= box.bottom;
    assert.ok(apart, `Help covers ${box.id}`);
  }
  assert.ok(own.left >= 0 && own.right <= 1440 && own.top >= 0 && own.bottom <= 900, "All of it is in sight");
  await page.keyboard.press("Escape");
  await comesBack(page, at, "Esc closes it and leads back");
  clean(page);
});

test("A hand on the ground takes nothing away", async () => {
  const { page, at } = await working();
  await page.mouse.move(700, 5 + 60);
  const box = await page.locator(thing("harbor/work")).boundingBox();
  // The ground beside the sheet.
  const ground = { x: Math.max(6, box.x - 10), y: 400 };
  await page.mouse.move(ground.x, ground.y);
  await page.mouse.down();
  await page.mouse.move(ground.x + 90, ground.y + 40, { steps: 5 });
  await page.mouse.up();
  await still(page);
  const moved = await where(page);
  assert.notEqual(moved.view, at.view, "The world has moved");
  assert.deepEqual({ ...moved, view: at.view }, at, "The caret is where it was");
  await page.keyboard.type("x");
  assert.equal((await where(page)).caret, 1211, "And typing goes on there");
  clean(page);
});

test("Looking around by hand and coming near again leads back into the line", async () => {
  const { page, at } = await working();
  await page.mouse.move(720, 420);
  await page.keyboard.down("Control");
  for (let turn = 0; turn < 24; turn++) await page.mouse.wheel(0, 240);
  await page.keyboard.up("Control");
  await still(page);
  assert.equal(await page.locator(`${world}[data-near]`).count(), 0, "Far enough for the short forms");
  assert.notEqual((await where(page)).focus, "TEXTAREA");
  await page.keyboard.press("Escape");
  await comesBack(page, at, "Esc leads back");
  clean(page);
});

test("The focus never falls out of the world", async () => {
  const page = await open(chrome);
  await ready(page);
  await page.locator(`${card("kite")} button`).first().click();
  await still(page);
  assert.equal((await where(page)).inside, "kite");
  await page.keyboard.press("Escape");
  await still(page);
  const out = await where(page);
  assert.equal(out.inside, null);
  const on = () => page.evaluate(() => document.activeElement.closest("[data-testid=place-card]")?.dataset.id);
  assert.equal(await on(), "kite", "Out of a project, its card has the focus");
  await page.keyboard.press("0");
  await still(page);
  assert.equal(await on(), "kite", "Looking at everything again changes nothing");
  await page.keyboard.press("ArrowDown");
  await still(page);
  assert.equal(await on(), "cartwheel", "An arrow goes on from there");
  await page.keyboard.press("Enter");
  await still(page);
  assert.equal((await where(page)).inside, "cartwheel");
  clean(page);
});

test("Keys opens from far away too", async () => {
  const page = await open(chrome);
  await ready(page);
  const from = await where(page);
  await page.keyboard.press("?");
  await page.locator(thing("help")).waitFor();
  await still(page);
  const box = await page.locator(thing("help")).boundingBox();
  assert.ok(box.width > 300, `It can be read: ${box.width} px wide`);
  await page.keyboard.press("Escape");
  await still(page);
  assert.equal((await where(page)).view, from.view);
  clean(page);
});

test("What can't be undone is asked about first", async () => {
  const page = await open(chrome);
  await ready(page);
  await page.keyboard.press("F8");
  await still(page);
  assert.equal((await where(page)).focus, "offer");
  const need = page.locator('[data-testid="need"]').filter({ hasText: "Publish Lantern" });
  const said = () => page.getByTestId("said").innerText();
  await need.getByTestId("offer").first().dblclick();
  await need.getByTestId("sure").waitFor();
  assert.equal(await said(), "", "A double click doesn't confirm it");
  await need.getByTestId("not-now").click();
  assert.equal(await need.getByTestId("sure").count(), 0);
  assert.equal(await said(), "", "Not now does nothing");
  await need.getByTestId("offer").first().click();
  await need.getByTestId("sure").waitFor();
  await page.waitForTimeout(600);
  await need.getByTestId("sure").click();
  assert.notEqual(await said(), "", "The second time it is carried out");
  clean(page);
});