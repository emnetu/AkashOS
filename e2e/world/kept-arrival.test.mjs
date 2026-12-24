// A fresh window has the answer's corner but only an estimate of its height.
// Needs the sample mail and one project. All placements and viewpoints stay in this test.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { memory } from "./memory.mjs";
import { browser, clean, leave, noted, open, ready, still } from "./window.mjs";

let chrome, pin, saved, project, headline, measured;
const answer = ".w-answer-view[data-pinned=true]";

async function fresh(view, pins = [pin], { neighbor = false, width = 1600, height = 1000, hidden = false } = {}) {
  const kept = memory({
    change(place) {
      place.name = "Lantern";
      place.hint = null;
      place.spot = { x: 4500, y: 600 };
      place.standing = { line: "", since_ms: null, pace: "quiet", needs: [] };
    },
  });
  kept.view = view;
  kept.answers = pins;
  const page = await open(chrome, {
    hash: "#next", width, height,
    before: async page => {
      await page.emulateMedia({ colorScheme: "light" });
      if (hidden) await page.addInitScript(() => {
        const hide = new MutationObserver(() => {
          const sky = document.querySelector(".w-sky");
          if (!sky) return;
          hide.disconnect();
          sky.style.display = "none";
        });
        hide.observe(document, { childList: true, subtree: true });
      });
      await kept.before(page);
      if (neighbor) await page.route("**/api/world", async route => {
        const response = await route.fetch();
        const world = await response.json();
        const place = world.places.find(place => place.project);
        const next = { ...place, id: "orchard", name: "Orchard", project: null, spot: { x: 4500, y: 600 } };
        world.places = [next, { ...place, name: "Lantern", hint: null, spot: { x: 7500, y: 600 } }];
        await route.fulfill({ response, json: { ...world, view } });
      });
      await page.route("**/api/boot?*", async route => {
        const response = await route.fetch();
        await route.fulfill({ response, json: { ...await response.json(), canvas: pins } });
      });
      await page.route("**/api/live/repository", route => route.fulfill({
        status: 404, json: { message: "This folder has no Git repository." },
      }));
      await page.route("**/api/live/search", route => route.fulfill({ json: {
        matches: [{ kind: "name", path: "README.md", score: 100, positions: [], private: false }],
        cursor: null, partial: false,
      } }));
      await page.route("**/api/live/read", route => route.fulfill({ json: {
        text: "# Lantern\n\nThe glasshouse opens at nine.\n", revision: "",
      } }));
    },
  });
  if (hidden) {
    const sky = page.locator(".w-sky");
    await sky.waitFor({ state: "attached" });
    assert.equal(await sky.evaluate(node => node.offsetHeight), 0);
    assert.equal(await page.locator("[data-testid=world][data-ready]").count(), 0);
    await sky.evaluate(node => node.style.removeProperty("display"));
  }
  await ready(page);
  await still(page);
  return { page, kept };
}

async function ask(page, words) {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.keyboard.press("Enter");
}

before(async () => {
  chrome = await browser();
  const { page, kept } = await fresh(null, []);
  await page.keyboard.press("1");
  await still(page);
  await page.keyboard.press("Control+p");
  await page.keyboard.type("README.md");
  await page.keyboard.press("Enter");
  await page.locator(".w-work-lines:focus:not([aria-busy])").waitFor();
  await still(page);
  await noted(page);
  project = kept.view;
  await ask(page, "What needs me?");
  await page.getByTestId("said").filter({ hasText: /Nothing/ }).waitFor();
  await ask(page, "What needs a reply?");
  await page.getByTestId("pin").waitFor();
  await still(page);
  const placed = page.waitForResponse("**/api/canvas/*");
  await page.getByTestId("pin").click();
  assert.ok((await placed).ok());
  await still(page);
  await noted(page);
  [pin] = kept.answers;
  saved = kept.view;
  headline = await page.locator(`${answer} h1`).innerText();
  measured = await page.locator(answer).evaluate(node => node.closest("[data-testid=thing]").offsetHeight);
  // View coordinates are stored at half the scale of placements.
  assert.ok(saved.y * 2 < pin.y, "The camera center lies just above the answer");
  clean(page);
  await page.context().close();
});

afterEach(t => leave(chrome, t));
after(() => chrome?.close());

async function visible(label) {
  return label.evaluate(node => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const { left, top, right, bottom } = node.getBoundingClientRect();
    return node.checkVisibility({ visibilityProperty: true, opacityProperty: true }) &&
      left >= sky.left - 1 && top >= sky.top - 1 && right <= sky.right + 1 && bottom <= sky.bottom + 1;
  });
}

for (const [name, change] of [
  ["as saved beside the file", () => saved],
  ["one unit above its top", () => ({ ...saved, y: (pin.y - 1) / 2 })],
  ["one unit below its top", () => ({ ...saved, y: (pin.y + 1) / 2 })],
  ["zoomed out", () => ({ ...saved, zoom: 0.9 })],
  ["zoomed in", () => ({ ...saved, x: (pin.x + pin.width / 2) / 2, zoom: 1.1 })],
]) {
  test(`The kept answer returns in sight ${name}`, async () => {
    const view = change();
    const { page } = await fresh(view);
    await page.waitForFunction(answer => {
      const slot = document.querySelector(answer)?.closest("[data-testid=thing]");
      return slot && slot.offsetHeight === slot.querySelector(".w-full").offsetHeight;
    }, answer);
    await still(page);
    const shown = page.locator(answer);
    assert.equal(await shown.getAttribute("data-view-id"), pin.view.id);
    assert.equal(await shown.locator("h1").innerText(), headline);
    assert.equal(await shown.locator("tbody tr").count(), 3);
    const geometry = await shown.evaluate(node => {
      const slot = node.closest("[data-testid=thing]");
      const zoom = new DOMMatrix(getComputedStyle(document.querySelector(".w-world")).transform).a;
      return [parseFloat(slot.style.left), parseFloat(slot.style.top), slot.offsetHeight, zoom];
    });
    assert.deepEqual(geometry, [pin.x, pin.y, measured, view.zoom]);
    assert.ok(await visible(shown.locator("h1")), "The measured headline is visible without any input");
    assert.ok(await visible(shown.locator("tbody")), "All three rows are in sight");
    clean(page);
    await page.context().close();
  });
}

test("The restored answer stays readable through a resize and returns to the same view", async () => {
  const { page } = await fresh(saved);
  const layer = page.locator(".w-world");
  const original = await layer.evaluate(node => node.style.transform);
  for (const size of [{ width: 1280, height: 720 }, { width: 1600, height: 1000 }]) {
    await page.setViewportSize(size);
    await still(page);
    assert.ok(await visible(page.locator(`${answer} h1`)));
  }
  assert.equal(await layer.evaluate(node => node.style.transform), original);
  clean(page);
  await page.context().close();
});

async function expectProject(view, pins, neighbor) {
  const { page } = await fresh(view, pins, { neighbor });
  const name = page.locator(".w-head .w-name").filter({ hasText: "Lantern" });
  assert.equal(await name.innerText(), "Lantern");
  assert.ok(await visible(name));
  clean(page);
  await page.context().close();
}

test("Returning to the project deliberately leaves the answer below it", async () => {
  await expectProject(project, [pin]);
});

test("The space between two pins does not count as looking at either", async () => {
  const second = structuredClone(pin);
  second.id = second.view.id = "v-second";
  const x = saved.x * 2;
  await expectProject({ ...saved, y: (pin.y + 100) / 2 }, [
    { ...pin, x: x - pin.width - 60 }, { ...second, x: x + 60 },
  ]);
});

test("Another project's answer reaches across the boundary without drawing the view away", async () => {
  // Orchard ends at 12000. Its answer extends into Lantern.
  await expectProject({ x: 12050 / 2, y: (pin.y + 100) / 2, zoom: 1 }, [{ ...pin, x: 11900 }], true);
});

test("An overview reopens as an overview, as does a desk with nothing left", async () => {
  for (const [view, pins] of [[{ ...saved, zoom: 0.25 }, [pin]], [{ x: 750, y: 350, zoom: 1 }, []]]) {
    const { page } = await fresh(view, pins);
    assert.equal(await page.locator("[data-testid=world][data-near]").count(), 0);
    assert.ok(await visible(page.locator(".w-card .project-name").filter({ hasText: "Lantern" })));
    clean(page);
    await page.context().close();
  }
});

const note = "What does my hinge note say?";
const mail = "What needs a reply?";

async function keep(page, words) {
  const next = await page.getByTestId("pin").count();
  await ask(page, words);
  const button = page.getByTestId("pin").nth(next);
  await button.waitFor();
  await still(page);
  const placed = page.waitForResponse("**/api/canvas/*");
  await button.click();
  const response = await placed;
  assert.ok(response.ok());
  await still(page);
  return response.request().postDataJSON();
}

// Use the actual article height and the readable part of the window above the footer.
async function reading(page, pins) {
  const boxes = [];
  for (const { view } of pins) {
    const shown = page.locator(`${answer}[data-view-id="${view.id}"]`);
    await page.waitForFunction(id => {
      const slot = document.querySelector(`[data-view-id="${id}"]`)?.closest("[data-testid=thing]");
      return slot && slot.offsetHeight === slot.querySelector(".w-full").offsetHeight;
    }, view.id);
    const title = shown.locator("h1");
    boxes.push({
      id: view.id, title: await title.innerText(), visible: await visible(title),
      rect: await shown.evaluate(node => {
        const box = node.closest("[data-testid=thing]");
        return [box.offsetLeft, box.offsetTop, box.offsetWidth, box.offsetHeight];
      }),
    });
  }
  const camera = await page.locator(".w-world").evaluate(node => node.style.transform);
  return { camera, boxes };
}

async function savedAnswers(size, questions, pan = false) {
  const { page, kept } = await fresh(null, [], size);
  await page.keyboard.press("1");
  await still(page);
  const pins = [];
  for (const question of questions) pins.push(await keep(page, question));
  if (size.height === 1180) {
    await page.locator(`${answer} h1`).filter({ hasText: "Hinge ideas" }).click();
  }
  if (pan) {
    await page.mouse.move(1400, 310);
    await page.mouse.wheel(60, 15);
    await still(page);
  }
  await noted(page);
  const before = await reading(page, pins);
  assert.ok(before.boxes.at(-1).visible, "The latest heading fits before leaving");
  if (size.height !== 900) assert.ok(before.boxes.every(box => box.visible));
  clean(page);
  await page.context().close();
  return { before, pins, view: kept.view };
}

for (const [label, questions, pan] of [
  ["beside a single note", [note], false],
  ["between two columns", [note, mail], false],
  ["shifted by a manual pan", [mail, note], true],
]) {
  test(`The 1920-wide window keeps the reading position with its center ${label}`, async () => {
    const size = { width: 1920, height: 1080 };
    const { before, pins, view } = await savedAnswers(size, questions, pan);
    assert.equal(before.boxes.some(({ rect: [x, , w] }) => x <= view.x * 2 && view.x * 2 <= x + w), pan);
    const { page } = await fresh(view, pins, size);
    assert.deepEqual(await reading(page, pins), before);
    clean(page);
    await page.context().close();
  });
}

test("An initially hidden window restores its two columns once the sky has a size", async () => {
  const size = { width: 1920, height: 1080 };
  const { before, pins, view } = await savedAnswers(size, [note, mail]);
  const { page } = await fresh(view, pins, { ...size, hidden: true });
  assert.deepEqual(await reading(page, pins), before);
  clean(page);
  await page.context().close();
});

for (const [height, first, second] of [[1180, note, mail], [1180, mail, note], [900, note, mail], [900, mail, note]]) {
  test(`At height ${height}, a stacked pair starting with “${first}” keeps its corners in either storage order`, async () => {
    const size = { width: 1440, height };
    const { before, pins, view } = await savedAnswers(size, [first, second]);
    const [upper, lower] = before.boxes.map(box => box.rect);
    assert.equal(lower[1] - upper[1] - upper[3], 24);
    for (const order of [pins, [...pins].reverse()]) {
      const { page } = await fresh(view, order, size);
      // A displaced answer can still have an article on the distant Desk.
      const places = await page.locator("[data-loose]").evaluateAll(slots =>
        slots.map(slot => [slot.dataset.id, slot.offsetLeft, slot.offsetTop]).sort());
      assert.deepEqual(places, pins.map(p => [`kept-${p.view.id}`, p.x, p.y]).sort());
      assert.deepEqual(await reading(page, pins), before);
      if (height === 900) {
        // The upper heading really was above the screen. A short pan reaches it here.
        await page.mouse.move(1330, 310);
        await page.mouse.wheel(0, -110);
        await still(page);
        assert.ok((await reading(page, pins)).boxes.every(box => box.visible));
      }
      clean(page);
      await page.context().close();
    }
  });
}

for (const down of [0, 120]) test(`A real overlap of two answers ${down} units apart is resolved`, async () => {
  const other = structuredClone(pin);
  other.id = other.view.id = "v-collision";
  other.y += down;
  const { page } = await fresh(saved, [pin, other]);
  // A genuine collision may leave one article too far away to render its contents.
  await page.waitForFunction(() => [...document.querySelectorAll("[data-loose][data-near]")].every(slot =>
    slot.querySelector("[data-view-id]") && slot.offsetHeight === slot.querySelector(".w-full").offsetHeight));
  const boxes = await page.locator("[data-loose]").evaluateAll(slots =>
    slots.map(slot => slot.getBoundingClientRect().toJSON()));
  assert.equal(boxes.length, 2);
  const [a, b] = boxes;
  assert.ok(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top);
  clean(page);
  await page.context().close();
});
