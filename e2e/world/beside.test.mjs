// What is opened beside the work takes its room from the work. Neither of them leaves the
// window, and whoever was in a line is still in it, at the same height. Needs a service with a
// project that has changes.
//
//   node --test e2e/world/beside.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { agent, memory, minute } from "./memory.mjs";
import { browser, clean, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const things = "[data-testid=thing]";
const code = ".w-work-lines";
const lines = Array.from({ length: 300 }, (_, at) => {
  const hour = `let hour_${at} = tide.at(${at});`;
  return at % 3 ? `    ${hour}` : `    ${hour} // The station counts from the night before, so this one belongs to the day that has just begun.`;
});

/// Someone in the middle of a long file, with the caret where they clicked.
async function working(width, height, more = {}) {
  const kept = memory({ lines, ...more });
  const page = await open(chrome, { width, height, hash: "#next", before: kept.before });
  await ready(page);
  await page.locator(`[data-testid="place-card"][data-id="${kept.project}"] button`).first().click();
  const name = await page.locator("[data-testid=place] button.w-work-change code").last().textContent();
  await page.keyboard.press("Control+p");
  await page.keyboard.type(name);
  // The list already shows what was found while it still looks, and `Enter` takes the chosen one.
  await page.locator('[data-testid="entry"][aria-selected="true"]', { hasText: name.split("/").pop() }).waitFor();
  await page.keyboard.press("Enter");
  await page.locator(code).getByText("hour_12 ").first().waitFor();
  await still(page);
  const box = await page.locator(code).boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, 3000);
  await page.waitForTimeout(300);
  await page.mouse.click(box.x + 200, box.y + box.height * 0.7);
  await still(page);
  return { page, kept, at: await line(page) };
}

/// The line with the caret and how high it stands in the window.
async function line(page) {
  await still(page);
  await page.waitForTimeout(150);
  return page.evaluate(code => {
    const lines = document.querySelector(code);
    const row = lines.querySelector("[data-here]");
    const { left, width } = lines.closest("[data-testid=thing]").getBoundingClientRect();
    return {
      focus: document.activeElement === lines,
      text: row.textContent,
      top: row.getBoundingClientRect().top,
      scroll: lines.scrollTop,
      left,
      width,
    };
  }, code);
}

const isNear = (now, then, what) => assert.ok(Math.abs(now - then) < 1.5, `${what}: ${now}, and it was ${then}`);

async function isSameLine(page, at, when) {
  const now = await line(page);
  assert.equal(now.text, at.text, `${when}, the caret is in the same line`);
  isNear(now.top, at.top, `${when}, the line stands as high as before`);
  isNear(now.left, at.left, `${when}, the file begins where it did`);
  return now;
}

async function isBack(page, at, when) {
  const now = await isSameLine(page, at, when);
  assert.ok(now.focus, `${when}, the caret is in the file`);
  isNear(now.width, at.width, `${when}, the file is as wide as before`);
  isNear(now.scroll, at.scroll, `${when}, it is scrolled as before`);
}

/// The heading and all that is open are in the window as a whole.
async function isAllInSight(page, which = things) {
  const cut = await page.evaluate(which => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    return [...document.querySelectorAll(`.w-near .w-head, ${which}`)]
      .map(one => [one.dataset.id ?? "the heading", one.getBoundingClientRect()])
      .filter(([, { left, top, right, bottom }]) => left < sky.left || top < sky.top || right > sky.right || bottom > sky.bottom)
      .map(([name, { left, top, right, bottom }]) => `${name}: ${[left, top, right, bottom].map(Math.round)}`);
  }, which);
  assert.deepEqual(cut, [], "Nothing reaches out of the window");
}

for (const [width, height] of [[1280, 720], [1440, 900], [1920, 1080], [3440, 1440]]) {
  test(`What is opened beside a file takes its room from the file: ${width} by ${height}`, async () => {
    const { page, at } = await working(width, height);
    for (const [name, key] of [["Settings", "Control+,"], ["What changed", "Control+h"], ["Help", "F1"]]) {
      await page.keyboard.press(key);
      await page.locator(`${things}[data-loose]`).waitFor();
      await isSameLine(page, at, `With ${name}`);
      await isAllInSight(page);
      await page.keyboard.press("Escape");
      await isBack(page, at, `Without ${name}`);
    }
    clean(page);
    await page.context().close();
  });

  test(`An agent takes no room from a file until someone follows it: ${width} by ${height}`, async () => {
    const { page, kept, at } = await working(width, height);
    await kept.appear(page, [agent(kept.place, "Juniper", "working", "I'm reading how the station counts its hours.")]);
    await page.locator(things).nth(1).waitFor();
    await isBack(page, at, "With an agent at work");
    await page.getByRole("button", { name: /^Follow/ }).first().click();
    await isSameLine(page, at, "Following it");
    await isAllInSight(page);
    await page.keyboard.press("Escape");
    const now = await isSameLine(page, at, "Back from it");
    assert.ok(now.focus, "The caret is in the file again");
    clean(page);
    await page.context().close();
  });
}

for (const [width, height, isSeen] of [[1280, 720, false], [1440, 900, false], [1920, 1080, true], [3440, 1440, true]]) {
  test(`Finished agents stand small at the foot and take nothing from the file: ${width} by ${height}`, async () => {
    const { page, kept, at } = await working(width, height);
    const done = ["Juniper", "Maple"].map(name => agent(kept.place, name, "applied", "The station counts from the night before."));
    await kept.appear(page, done);
    await page.locator(things).nth(2).waitFor();
    await isBack(page, at, "With two finished agents");
    const [file, ...agents] = await page.locator(things).evaluateAll(all => all.map(one => {
      const { left, top, right, bottom, height } = one.getBoundingClientRect();
      return { left, top, right, bottom, height, text: one.innerText };
    }));
    for (const one of agents) {
      assert.ok(one.height < 140, `It is small: ${Math.round(one.height)}`);
      assert.match(one.text, /Juniper|Maple/, "It says whose work it is");
      assert.ok(one.left >= file.right || one.top >= file.bottom, "It doesn't lie on the file");
    }
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/finished-${width}.png` });
    if (isSeen) {
      await isAllInSight(page);
      // Going to one gives it a column, and the file keeps its line.
      await page.locator(things).nth(1).click();
      await isSameLine(page, at, "At a finished one");
      await isAllInSight(page);
    }
    clean(page);
    await page.context().close();
  });
}

/// Something waits for an answer below the work, which leaves less room above it.
function waits(place) {
  place.standing.needs = [{
    id: "need-key",
    asks: "Pictures are waiting for a key. Should the project carry on without them until you have one?",
    since_ms: Date.now() - 50 * minute,
    by_ms: null,
    holds_up: [],
    from: { from: "akash_os" },
    offers: [{ label: "Carry on without pictures", effect: "Pictures come later.", way_back: true, deed: { do: "not_possible", what: "carry on without pictures" } }],
  }];
}

for (const text of [15, 22]) {
  test(`What is taller than the work beside it scrolls inside: text ${text}`, async () => {
    const { page, at } = await working(1280, 720, { text, change: waits });
    await page.keyboard.press("Control+,");
    const body = page.locator(`${things}[data-loose] .w-body`);
    await body.waitFor();
    await isSameLine(page, at, "With settings");
    await isAllInSight(page);
    const { x, y, width, height } = await body.boundingBox();
    const left = () => body.evaluate(body => body.scrollHeight - body.clientHeight - body.scrollTop);
    assert.ok(await left() > 0, "There is more of it than there is room for");
    await page.mouse.move(x + width / 2, y + height / 2);
    await page.mouse.wheel(0, 3000);
    await page.waitForTimeout(300);
    assert.ok(await left() < 1.5, "All of it can be reached");
    await isSameLine(page, at, "Settings scrolled");
    await page.keyboard.press("Escape");
    await isBack(page, at, "Without settings");
    clean(page);
    await page.context().close();
  });
}
