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

const isNear = async page => await page.locator('[data-testid="world"][data-near]').count() > 0;

async function press(page, key) {
  await page.keyboard.press(key);
  await still(page);
}

/// The same key leads there and back, so it may take a second one.
async function toEverything(page) {
  await press(page, "0");
  if (await isNear(page)) await press(page, "0");
  assert.ok(!await isNear(page), "Everything is in view");
}

async function overview(options) {
  const page = await open(chrome, options);
  await ready(page);
  await toEverything(page);
  return page;
}

/// Where what one sees is, to a fraction of a pixel: the sheet, or the world with a project.
function stands(page) {
  return page.evaluate(() => {
    const near = document.querySelector("[data-testid=world][data-near]");
    const { left, top, width } = document.querySelector(near ? ".w-world" : ".w-far").getBoundingClientRect();
    return { left, top, width };
  });
}

function isSamePlace(a, b, what) {
  for (const side of ["left", "top"]) {
    assert.ok(Math.abs(a[side] - b[side]) <= 1, `${what}: ${side} went from ${a[side]} to ${b[side]}`);
  }
}

/// The line of text in the window whose letters nothing cuts off above or below and of which
/// one sees most, and how much of it that is. What a frame hides of a line that is too long
/// doesn't count.
function longestLine(page) {
  return page.evaluate(() => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const near = document.querySelector("[data-testid=world][data-near]");
    const scene = document.querySelector(near ? ".w-near" : ".w-far");
    const words = document.createTreeWalker(scene, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    const shown = { opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true };
    const opening = from => {
      let { left, top, right, bottom } = sky;
      for (let one = from; one !== scene; one = one.parentElement) {
        if (getComputedStyle(one).overflow === "visible") continue;
        const own = one.getBoundingClientRect();
        [left, top] = [Math.max(left, own.left), Math.max(top, own.top)];
        [right, bottom] = [Math.min(right, own.right), Math.min(bottom, own.bottom)];
      }
      return { left, top, right, bottom };
    };
    const longest = { wide: 0, text: "" };
    const look = (lines, from, text) => {
      const seen = opening(from);
      for (const line of lines) {
        const wide = Math.min(line.right, seen.right) - Math.max(line.left, seen.left);
        // A line is higher than its letters, often even than the frame around it.
        const high = line.bottom - line.top;
        const isWhole = line.top + 0.2 * high >= seen.top && line.bottom - 0.2 * high <= seen.bottom;
        if (isWhole && high > 6 && wide > longest.wide) Object.assign(longest, { wide, text });
      }
    };
    while (words.nextNode()) {
      const text = words.currentNode;
      const around = text.parentElement;
      if (around.tagName === "TEXTAREA" || !text.data.trim() || !around.checkVisibility(shown)) continue;
      range.selectNodeContents(text);
      look(range.getClientRects(), around, text.data.trim());
    }
    // What is written in a field isn't in the page. A copy of it says where the lines are.
    for (const field of scene.querySelectorAll("textarea")) {
      if (!field.checkVisibility(shown)) continue;
      const [box, style] = [field.getBoundingClientRect(), getComputedStyle(field)];
      const copy = document.body.appendChild(document.createElement("div"));
      for (const name of ["font", "letterSpacing", "padding", "tabSize", "overflowWrap"]) copy.style[name] = style[name];
      const whiteSpace = field.wrap === "off" ? "pre" : "pre-wrap";
      const place = { position: "fixed", left: 0, top: 0, visibility: "hidden", boxSizing: "border-box" };
      Object.assign(copy.style, place, { width: `${field.clientWidth}px`, whiteSpace });
      copy.textContent = field.value || field.placeholder;
      const from = copy.getBoundingClientRect();
      const drawn = box.width / field.offsetWidth;
      const across = x => box.left + (x - from.left - field.scrollLeft) * drawn;
      const down = y => box.top + (y - from.top - field.scrollTop) * drawn;
      for (const { index, 0: line } of copy.textContent.matchAll(/\S.*/g)) {
        range.setStart(copy.firstChild, index);
        range.setEnd(copy.firstChild, index + line.trimEnd().length);
        const lines = [...range.getClientRects()].map(({ left, top, right, bottom }) => (
          { left: across(left), top: down(top), right: across(right), bottom: down(bottom) }
        ));
        look(lines, field, line);
      }
      copy.remove();
    }
    return longest;
  });
}

async function hasSomething(page, when) {
  const { wide, text } = await longestLine(page);
  assert.ok(wide >= 40, `Empty ${when}: ${Math.round(wide)} pixels of "${text.slice(0, 40)}"`);
}

/// How much there is to go by: names of projects from far away, and from close by what is in
/// one. All of it is in the window, or a third of the window is full of it.
function landmarks() {
  const sky = document.querySelector(".w-sky").getBoundingClientRect();
  const near = document.querySelector("[data-testid=world][data-near]");
  const all = document.querySelectorAll(near
    ? ".w-near :is(.w-thing[data-placed], .w-head)"
    : ".w-far .project-name");
  const shown = { opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true };
  const isEnough = (start, end, first, last) => (
    Math.min(end, last) - Math.max(start, first) >= Math.min(end - start, (last - first) / 3) - 1
  );
  return [...all].filter(one => {
    const { left, top, right, bottom, width } = one.getBoundingClientRect();
    return width > 0 && one.checkVisibility(shown)
      && isEnough(left, right, sky.left, sky.right) && isEnough(top, bottom, sky.top, sky.bottom);
  }).length;
}

async function hasLandmark(page, when) {
  assert.ok(await page.evaluate(landmarks) > 0, `Nothing is whole ${when}`);
  // Some names are short. What stands in a project isn't, unless it is empty.
  if (await isNear(page)) await hasSomething(page, when);
}

/// Counts them in every frame, until the function it returns is called. That says how many
/// there were at least.
async function watchLandmarks(page) {
  await page.evaluate(`{
    const landmarks = ${landmarks};
    window.least = Infinity;
    const look = () => {
      window.least = Math.min(window.least, landmarks());
      window.looking = requestAnimationFrame(look);
    };
    look();
  }`);
  return () => page.evaluate(() => {
    cancelAnimationFrame(window.looking);
    return window.least;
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
    await press(page, "0");
    isSamePlace(all, await stands(page), `Everything again after ${way}`);
  }
  clean(page);
});

/// However far a hand pushes, something is left to go by, and the first turn back is seen at
/// once, whatever has come under the pointer.
async function pushAround(page, from) {
  for (const [across, down] of [[0, 9000], [9000, 0], [0, -30000], [-30000, 0], [9000, 4000]]) {
    await page.mouse.wheel(across, down);
    await still(page);
    await page.waitForTimeout(400);
    const when = `after ${across}, ${down} from ${from}`;
    await hasLandmark(page, when);
    const { left, top } = await stands(page);
    const [right, up] = [Math.sign(across) * 120, Math.sign(down) * 55];
    await page.mouse.wheel(-right, -up);
    await frame(page);
    isSamePlace({ left: left + right, top: top + up }, await stands(page), `The first turn back ${when}`);
  }
}

test("Nobody can move away from everything there is", async () => {
  const few = await overview({ hash: "#next/fixture/2" });
  await few.mouse.move(700, 470);
  await pushAround(few, "two projects");
  clean(few);
  const page = await overview();
  await page.mouse.move(700, 470);
  await pushAround(page, "fifty projects");
  await page.locator(`${card("harbor")} button`).first().focus();
  await press(page, "Enter");
  await page.locator('[data-testid="world"][data-near]').waitFor();
  await page.mouse.move(4, 300);
  await pushAround(page, "a project");
  clean(page);
});

for (const [width, height, turns] of [[1440, 900, 12], [1920, 1080, 16], [3440, 1440, 29]]) {
  test(`A sweep across everything stops before the last name is gone, in a window ${width} wide`, async () => {
    const page = await overview({ width, height });
    await page.mouse.move(700, 470);
    const least = await watchLandmarks(page);
    for (let turn = 0; turn < turns; turn += 1) {
      await page.mouse.wheel(120, 55);
      await page.waitForTimeout(65);
    }
    const left = await stands(page);
    await page.waitForTimeout(1000);
    isSamePlace(left, await stands(page), "A second later");
    assert.ok(await least() > 0, "There was a whole name in every frame");
    await hasLandmark(page, "after the sweep");
    await page.mouse.wheel(-120, -55);
    await frame(page);
    const back = { ...left, left: left.left + 120, top: left.top + 55 };
    isSamePlace(back, await stands(page), "The first turn back");
    // What was there only because the pointer was on it doesn't count.
    await page.mouse.wheel(120, 55);
    await page.mouse.move(700, 700);
    await page.waitForTimeout(400);
    await hasLandmark(page, "once the pointer has gone");
    clean(page);
  });
}

for (const [from, begin] of [["everything", toEverything], ["a project", page => press(page, "1")]]) {
  test(`Going closer never ends in an empty window, from ${from}`, async () => {
    const page = await overview();
    const spots = [210, 660].flatMap(y => [90, 405, 720, 1035, 1350].map(x => [x, y]));
    for (const at of [...spots, [144, 720]]) {
      await begin(page);
      const large = () => page.evaluate(() => new DOMMatrix(getComputedStyle(document.querySelector(".w-world")).transform).a);
      const first = await large();
      await page.mouse.move(...at);
      await page.keyboard.down("Control");
      for (let turn = 1; turn <= 30; turn += 1) {
        await page.mouse.wheel(0, -100);
        await frame(page);
        await hasSomething(page, `at ${at} after ${turn} turns`);
      }
      const closest = await large();
      assert.ok(closest > first, `One gets closer at ${at}: ${closest}`);
      await page.mouse.wheel(0, 100);
      await frame(page);
      assert.ok(await large() < closest, `The first turn back at ${at} is seen`);
      for (let turn = 0; turn < 30; turn += 1) await page.mouse.wheel(0, 100);
      await page.keyboard.up("Control");
      await still(page);
      assert.ok(!await isNear(page), "And back out again");
    }
    clean(page);
  });
}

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
