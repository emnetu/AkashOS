// What needs someone is always seen whole, and it never moves the work someone is in.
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

const need = id => `[data-testid="need"][data-id="${id}"]`;
const count = page => page.locator('[data-testid="flag"]').getAttribute("data-count");

/// Changes what the service says before the page reads it.
function answers(change) {
  return async page => {
    await page.route(/\/(api\/|lab\/next\.json)/, async route => {
      const response = await route.fetch().catch(() => null);
      if (!response) return route.abort();
      if (!(response.headers()["content-type"] ?? "").includes("json")) return route.fulfill({ response });
      const told = await response.json();
      change(told, new URL(route.request().url()).pathname);
      return route.fulfill({ response, json: told });
    });
  };
}

/// Everything on which something else lies, among the headings, questions and things that
/// are in sight.
function covered(page) {
  return page.evaluate(() => {
    const found = [];
    for (const place of document.querySelectorAll(".w-place[data-sight]")) {
      const parts = [...place.querySelectorAll(".w-head, .w-need, .w-thing")];
      for (const [at, one] of parts.entries()) {
        const a = one.getBoundingClientRect();
        for (const other of parts.slice(at + 1)) {
          const b = other.getBoundingClientRect();
          const wide = Math.min(a.right, b.right) - Math.max(a.left, b.left);
          const high = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
          if (wide > 0.5 && high > 0.5) {
            found.push(`${place.dataset.id}: ${one.className} and ${other.className} by ${high.toFixed(1)}`);
          }
        }
      }
    }
    return found;
  });
}

function inSight(page) {
  return page.evaluate(() => {
    const at = document.activeElement.getBoundingClientRect();
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    return at.width > 0 && at.top >= sky.top && at.bottom <= sky.bottom && at.left >= sky.left && at.right <= sky.right;
  });
}

/// More questions than the sample has, some of them in one project.
function ask(told) {
  const asked = {
    kite: ["Should both files keep their old names, so that every link to them still works?"],
    ferry: ["Which time zone counts: the station's or the reader's?", "May the tables be printed on both sides?"],
    ledger: ["Round each line, or only the total?"],
  };
  const [{ offers, holds_up }] = told.places.flatMap(place => place.standing.needs);
  for (const place of told.places) {
    for (const [at, asks] of (asked[place.id] ?? []).entries()) {
      place.standing.needs.push({ id: `${place.id}-${at}`, asks, since_ms: told.now_ms - 6e5 * at, by_ms: null, holds_up, from: { from: "akash_os" }, offers });
    }
  }
}

for (const size of [12, 15, 22]) {
  test(`Every question can be read and answered with text of size ${size}`, async () => {
    const page = await open(chrome, {
      width: 1280,
      height: 720,
      before: answers(told => {
        if (told.settings?.text_size) told.settings.text_size = size;
        if (told.places?.some(place => place.id === "ferry")) ask(told);
      }),
    });
    await ready(page);
    const all = Number(await count(page));
    assert.ok(all > 5);
    const seen = new Set();
    for (let at = 0; at < all; at += 1) {
      await page.keyboard.press("F8");
      await still(page);
      assert.deepEqual(await covered(page), []);
      assert.ok(await inSight(page), "The answer that a key would press is in sight");
      const { text, id } = await page.evaluate(() => ({
        text: getComputedStyle(document.querySelector(".w")).fontSize,
        id: document.activeElement.closest("[data-testid=need]")?.dataset.id,
      }));
      assert.equal(text, `${size}px`);
      seen.add(id);
    }
    assert.equal(seen.size, all);
    clean(page);
    await page.context().close();
  });
}

test("A question that comes while someone writes moves nothing until they come again", async () => {
  let more = false;
  const page = await open(chrome, {
    before: answers((told, path) => {
      if (more && path.endsWith("next.json")) {
        const ferry = told.places.find(place => place.id === "ferry");
        const other = told.places.flatMap(place => place.standing.needs)[0];
        ferry.standing.needs.push({ ...other, id: "new", asks: "May the night build use the spare machine?", since_ms: told.now_ms, by_ms: null });
      }
    }),
  });
  await ready(page);
  await page.keyboard.press("5");
  await still(page);
  await page.keyboard.press("Enter");
  await still(page);
  await page.evaluate(() => {
    const text = document.activeElement;
    text.scrollTop = 200;
    text.setSelectionRange(310, 318, "forward");
  });
  const things = () => page.locator('[data-testid="place"][data-id="ferry"] [data-testid="thing"]')
    .evaluateAll(all => all.map(one => JSON.stringify(one.getBoundingClientRect())));
  const [at, stood, before] = [await where(page), await things(), Number(await count(page))];
  assert.equal(at.focus, "TEXTAREA");
  assert.ok(at.inside.startsWith("ferry/"));

  more = true;
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.locator(`[data-testid="flag"][data-count="${before + 1}"]`).waitFor();
  await page.locator(need("new")).waitFor({ state: "attached" });
  await still(page);
  assert.deepEqual(await where(page), at, "The line, the caret and the view stay");
  assert.deepEqual(await things(), stood, "Nothing in the project moves");
  assert.deepEqual(await covered(page), []);

  // The newest one without a deadline is the last of all.
  await page.keyboard.press("F8");
  await page.keyboard.press("Shift+F8");
  await still(page);
  const asked = await page.evaluate(() => document.activeElement.closest("[data-testid=need]")?.dataset.id);
  assert.equal(asked, "new");
  assert.ok(await inSight(page), "The view goes to where it stands");
  assert.deepEqual(await covered(page), []);
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await where(page), at, "One Esc leads back into the line");
  assert.deepEqual(await things(), stood);

  for (const key of ["Escape", "1", "5"]) {
    await page.keyboard.press(key);
    await still(page);
  }
  assert.deepEqual(await covered(page), []);
  const { question, work, frame } = await page.evaluate(() => {
    const box = one => document.querySelector(`[data-testid=place][data-id=ferry] ${one}`).getBoundingClientRect();
    return { question: box("[data-testid=need]"), work: box("[data-testid=thing]"), frame: document.querySelector(".w-sky").getBoundingClientRect() };
  });
  assert.ok(question.top > work.bottom && question.bottom < frame.bottom, "Whoever comes again finds it below the work");
  clean(page);
});
