// The overview: every project has its spot, and every way in leads back to it.
//
//   node --test e2e/world/
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const card = id => `[data-testid="place-card"][data-id="${id}"]`;
const on = page => page.evaluate(() => document.activeElement.closest("[data-testid=place-card]")?.dataset.id);

/// Changes the sample before the page reads it.
function sample(change) {
  return page => page.route(/\/lab\/next\.json/, async route => {
    const response = await route.fetch();
    const told = await response.json();
    change(told);
    return route.fulfill({ response, json: told });
  });
}

/// Where every card stands, and what is cut off or covered.
function cards(page) {
  return page.evaluate(() => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const all = [...document.querySelectorAll(".w-far .w-card:not([hidden])")].map(one => {
      const { left, top, right, bottom } = one.getBoundingClientRect();
      return { id: one.dataset.id, left, top, right, bottom };
    });
    const wrong = [];
    for (const [at, a] of all.entries()) {
      if (a.left < sky.left || a.right > sky.right || a.top < sky.top || a.bottom > sky.bottom + 0.5) wrong.push(`${a.id} is cut off`);
      for (const b of all.slice(at + 1)) {
        const wide = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const high = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (wide > 0.5 && high > 0.5) wrong.push(`${a.id} and ${b.id} cover each other`);
      }
    }
    return { all, wrong };
  });
}

for (const count of [1, 2, 5, 50]) {
  test(`Everything is in sight with ${count === 1 ? "one project" : `${count} projects`}`, async () => {
    for (const [width, height] of [[1280, 720], [1440, 900], [1920, 1080], [3440, 1440]]) {
      const page = await open(chrome, { width, height, hash: count === 50 ? "#next/fixture" : `#next/fixture/${count}` });
      await ready(page);
      await still(page);
      const { all, wrong } = await cards(page);
      assert.equal(all.length, count);
      assert.deepEqual(wrong, [], `${width} by ${height}`);
      clean(page);
      await page.context().close();
    }
  });
}

test("A quiet project that suddenly needs someone says so where it is", async () => {
  let more = false;
  const page = await open(chrome, {
    before: sample(told => {
      if (!more) return;
      const [need] = told.places.flatMap(place => place.standing.needs);
      const kiln = told.places.find(place => place.id === "kiln");
      kiln.standing.needs = [{ ...need, id: "new", asks: "May the night build use the spare machine?" }];
    }),
  });
  await ready(page);
  await still(page);
  const { all } = await cards(page);
  more = true;
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.locator(`${card("kiln")}[data-looks="asks"]`).waitFor();
  await still(page);
  const later = await cards(page);
  assert.deepEqual(later.wrong, []);
  const stands = ({ id, left, right }) => [id, Math.round(left), Math.round(right)];
  assert.deepEqual(later.all.map(stands), all.map(stands), "Nobody changes the order or the column");
  const kiln = found => found.find(one => one.id === "kiln");
  assert.ok(Math.abs(kiln(later.all).top - kiln(all).top) < 60, "It stays about where it was");
  const others = all.filter(one => Math.round(one.left) !== Math.round(kiln(all).left));
  for (const one of others) {
    assert.equal(later.all.find(other => other.id === one.id).top, one.top, `${one.id} stands still`);
  }
  await page.locator(`${card("kiln")} [data-testid=short-offer]`).first().waitFor();
  clean(page);
});

test("Every way into a project leads back to its spot", async () => {
  const page = await open(chrome);
  await ready(page);
  await still(page);
  const { all } = await cards(page);
  const moth = await page.locator(`${card("moth")} button`).first().boundingBox();
  const middle = [moth.x + moth.width / 2, moth.y + moth.height / 2];
  const ways = {
    "a click": () => page.mouse.click(...middle),
    "Ctrl and the wheel": async () => {
      await page.mouse.move(...middle);
      await page.keyboard.down("Control");
      for (let turn = 0; turn < 4; turn += 1) await page.mouse.wheel(0, -100);
      await page.keyboard.up("Control");
    },
    Enter: async () => {
      assert.equal(await on(page), "moth");
      await page.keyboard.press("Enter");
    },
    "+": async () => {
      for (let turn = 0; turn < 3; turn += 1) await page.keyboard.press("+");
    },
  };
  for (const [way, go] of Object.entries(ways)) {
    await go();
    await still(page);
    await page.locator('[data-testid="world"][data-near]').waitFor();
    assert.equal((await where(page)).inside, "moth", `In by ${way}`);
    await page.keyboard.press("Escape");
    await still(page);
    assert.equal(await on(page), "moth", `Out again after ${way}`);
    assert.deepEqual((await cards(page)).all, all, `Everything stands where it did after ${way}`);
  }
  clean(page);
});

test("What is asked for stands out where it is, and the rest can't be hit by mistake", async () => {
  const page = await open(chrome);
  await ready(page);
  await still(page);
  const { all } = await cards(page);
  await page.keyboard.type("wi");
  await page.locator(`${card("harbor")}[data-missed]`).waitFor();
  const found = await page.locator(".w-far .w-card:not([data-missed]):not([hidden])").evaluateAll(all => all.map(one => one.dataset.id));
  assert.deepEqual(found.sort(), ["wicker", "windmill"]);
  assert.deepEqual((await cards(page)).all, all, "Nothing moves");
  await page.keyboard.press("Escape");
  assert.equal(await page.locator(".w-far [data-missed]").count(), 0);
  clean(page);
});

// Run against an isolated service with two disposable projects. The fixture
// exercises the shared sheet but has no real repository previews.
test("The preview owns its zoom target and its agent, independently of the row beside it",
  { skip: process.env.WORLD_NAVIGATOR !== "1" }, async () => {
    const page = await open(chrome, { hash: "#next", before: first, width: 1280, height: 720 });
    await ready(page);
    await still(page);
    const rows = page.locator(".w-card:not([data-desk])");
    const firstRow = rows.nth(0), secondRow = rows.nth(1);
    const preview = row => row.getByRole("button", { name: "Preview project", exact: true });
    const key = row => row.getAttribute("data-id");
    await preview(secondRow).click();
    assert.equal(await preview(secondRow).getAttribute("aria-pressed"), "true");
    assert(await secondRow.locator(".w-preview").isVisible());
    await preview(firstRow).click();
    const pane = await firstRow.locator(".w-nearby").boundingBox();
    const second = await secondRow.boundingBox();
    const y = second.y + second.height / 2;
    assert(y > pane.y && y < pane.y + pane.height);
    const zoom = async delta => {
      await page.keyboard.down("Control");
      for (let turn = 0; turn < 4; turn++) await page.mouse.wheel(0, delta);
      await page.keyboard.up("Control");
      await still(page);
    };
    await page.mouse.move(pane.x + pane.width / 2, y);
    await zoom(-100);
    assert.equal((await where(page)).inside, await key(firstRow));
    await zoom(100);
    assert(!(await page.locator(".w[data-near]").count()));
    const returned = await firstRow.locator(".w-nearby").boundingBox();
    for (const axis of ["x", "y"]) assert(Math.abs(pane[axis] - returned[axis]) <= 1, axis);
    await preview(secondRow).click();
    const name = await secondRow.locator(".w-preview-name > span").innerText();
    await secondRow.getByRole("button", { name: "New agent" }).click();
    const form = page.getByRole("region", { name: "Before the agent starts" });
    await form.waitFor();
    assert.equal(await form.locator("select[aria-label=Project] option:checked").innerText(), name);
    clean(page);
  });
