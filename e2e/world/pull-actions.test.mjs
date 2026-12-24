// Run against a disposable AKASH_SAMPLE_DAY=15:20 service. No decision leaves the test.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { browser, clean, first, open, ready, still } from "./window.mjs";

const row = (page, n) => page.locator(`[data-field="pull-${n}"]`);
const actions = (page, n) => page.locator(`.w-work-one[aria-label="Pull request ${n}"] .w-work-acts`);
const widths = [1280, 1366, 1120, 1024, 820, 720, 1440, 1920];
const normal = { width: 1280, height: 720 };

async function review(chrome, t, { size, decide, viaAsk = false }) {
  const sent = [];
  const page = await open(chrome, {
    hash: "#next", ...normal,
    before: async page => {
      await first(page);
      if (viaAsk) {
        await page.emulateMedia({ colorScheme: "light" });
      } else {
        await page.route("**/api/boot?*", async route => {
          const response = await route.fetch();
          const boot = await response.json();
          boot.settings.text_size = size;
          await route.fulfill({ response, json: boot });
        });
      }
      await page.route(/\/api\/(run\/say|live\/pulls\/do)$/, route => {
        const path = new URL(route.request().url()).pathname;
        sent.push(path);
        if (decide && path.endsWith("/do")) return decide(route);
        return route.abort();
      });
    },
  });
  t.after(() => page.context().close());
  await ready(page);
  await page.getByTestId("sample-day").waitFor();
  await page.locator('[data-testid="flag"][data-count="5"]').waitFor();
  if (viaAsk) {
    // Changing the size here leaves a receipt above the field, reducing the visible height.
    await page.keyboard.press("Control+k");
    await page.getByTestId("ask").fill(`text size ${size}`);
    await page.keyboard.press("Enter");
    await page.waitForFunction(n => document.querySelector(".w").style.getPropertyValue("--w-size") === String(n), size);
    await page.getByTestId("said").getByRole("button", { name: /Undo/ }).waitFor();
    await still(page);
  }
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press("F8");
    await still(page);
  }
  await actions(page, 31).locator("button.primary:not([aria-disabled])").waitFor();
  assert(await row(page, 31).evaluate(el => document.activeElement === el));
  return { page, sent };
}

// A transparent part of a neighbouring button can intercept a click even where
// the intended button's colour and text are completely visible.
async function geometry(footer, count, at) {
  const result = await footer.evaluate(foot => {
    const buttons = [...foot.querySelectorAll("button")];
    const box = foot.getBoundingClientRect();
    const sky = foot.closest(".w-sky").getBoundingClientRect();
    const inside = r => r.left >= sky.left && r.right <= sky.right && r.top >= sky.top && r.bottom <= sky.bottom;
    const problems = [];
    const rects = buttons.map(button => button.getBoundingClientRect());
    for (const [i, r] of rects.entries()) {
      const button = buttons[i];
      if (!inside(r)) problems.push(`action ${i} is outside the window`);
      const x = r.left + r.width / 2, y = r.top + r.height / 2;
      for (const [px, py] of [[r.left + 2, y], [r.right - 2, y], [x, r.top + 2], [x, r.bottom - 2]]) {
        if (document.elementFromPoint(px, py)?.closest("button") !== button) {
          problems.push(`action ${i} missed at ${px},${py}`);
        }
      }
      for (const other of rects.slice(i + 1)) {
        const gap = Math.max(other.left - r.right, other.top - r.bottom);
        if (gap < 11.9) problems.push(`action ${i} has only ${gap}px clearance`);
      }
      const effect = document.getElementById(button.getAttribute("aria-describedby"));
      const text = effect.getBoundingClientRect();
      if (!inside(text) || Math.abs(text.left - r.left) > 1 || text.top < r.bottom || text.bottom > box.bottom + 1
          || text.right > box.right + 1 || effect.scrollWidth > effect.clientWidth + 1) {
        problems.push(`action ${i} has a clipped or misplaced explanation`);
      }
      if (button.scrollWidth > button.clientWidth + 1 || button.scrollHeight > button.clientHeight + 1) {
        problems.push(`action ${i} has an overflowing label or key`);
      }
    }
    return { problems, boxes: rects.map(r => [r.x, r.y, r.width, r.height]) };
  });
  assert.equal(result.boxes.length, count, at);
  assert.deepEqual(result.problems, [], `${at} ${JSON.stringify(result)}`);
  return result.boxes;
}

if (process.env.AKASH_SAMPLE_DAY === "15:20") {
  let chrome;
  before(async () => { chrome = await browser(); });
  after(() => chrome?.close());

  for (const size of [15, 22]) {
    test(`Review buttons and their explanations stay separate at text size ${size}`, async t => {
      const { page, sent } = await review(chrome, t, { size });
      for (const [n, count] of [[31, 3], [32, 3], [1183, 2], [1176, 2]]) {
        if (n === 1183) await page.keyboard.press("F8");
        else if (n !== 31) await row(page, n).click();
        const footer = actions(page, n);
        await footer.waitFor();
        await still(page);
        if (n === 32) {
          const disabled = footer.locator('button[aria-disabled="true"]').filter({ hasText: "Merge 32" });
          const box = await disabled.boundingBox();
          await page.mouse.click(box.x + box.width - 2, box.y + box.height / 2);
          await disabled.press("Enter");
          assert.equal(await page.getByTestId("agent-message").count(), 0);
        }
        for (const width of widths) {
          await page.setViewportSize({ width, height: width >= 1440 ? 900 : 720 });
          await still(page);
          if (!await footer.isVisible()) {
            await row(page, n).press("Enter");
            await footer.waitFor();
            await still(page);
          }
          await geometry(footer, count, `pull ${n} at ${width} / ${size}`);
        }
        await page.setViewportSize(normal);
        await still(page);
      }
      assert.deepEqual(sent, []);
      clean(page);
    });
  }

  test("A fitted review stays at reading size when a narrow window grows", async t => {
    const { page, sent } = await review(chrome, t, { size: 22, viaAsk: true });
    const check = async n => {
      await still(page);
      const at = `pull ${n} at ${page.viewportSize().width}`;
      const selected = row(page, n);
      assert(await selected.evaluate(el => el.matches('[aria-current="true"]:focus')), at);
      const footer = actions(page, n);
      await geometry(footer, 3, at);
      const fit = await footer.evaluate(foot => {
        const sky = document.querySelector(".w-sky").getBoundingClientRect();
        const margin = parseFloat(foot.closest(".w").style.getPropertyValue("--beside"));
        const { left, right } = foot.closest(".w-full").getBoundingClientRect();
        const zoom = new DOMMatrix(getComputedStyle(foot.closest(".w-world")).transform).a;
        return { zoom, left: left - sky.left, right: sky.right - right, margin };
      });
      assert.equal(fit.zoom, 1, at);
      assert(Math.abs(fit.left - fit.margin) <= 1 && fit.right >= fit.margin - 1, `${at} ${JSON.stringify(fit)}`);
    };
    // Moving focus to a button can bring it back into view and conceal the failure.
    const resize = async width => {
      await page.setViewportSize({ width, height: 720 });
      await check(31);
    };
    for (const width of [1024, 1120, 1366, 1280, 1366]) await resize(width);
    // The unlabeled slice of Close 31 used to be actionable at this point.
    assert(await page.evaluate(() => !document.elementFromPoint(1351, 388)?.closest("button")));
    for (const [key, n] of [["Enter", 31], ["ArrowDown", 32], ["ArrowUp", 31]]) {
      await page.keyboard.press(key);
      await check(n);
    }
    for (const n of [32, 31]) {
      await row(page, n).click();
      await check(n);
    }
    for (const width of [1120, 1024, 1280]) await resize(width);
    assert.deepEqual(sent, []);
    await page.getByTestId("said").getByRole("button", { name: /Undo/ }).click();
    await still(page);
    clean(page);
  });

  test("A hand-positioned review keeps its pan and zoom through a resize", async t => {
    const { page, sent } = await review(chrome, t, { size: 22 });
    const camera = () => page.locator(".w-world").evaluate(layer => {
      const { a, e } = new DOMMatrix(getComputedStyle(layer).transform);
      return { zoom: a, left: e };
    });
    const start = await camera();
    await page.mouse.move(8, 300);
    await page.mouse.wheel(60, 0);
    await still(page);
    assert(Math.abs((await camera()).left - start.left) > 30);
    await page.keyboard.press("=");
    await still(page);
    const chosen = await camera();
    assert(chosen.zoom > 1);
    await page.setViewportSize({ width: 1024, height: 720 });
    await still(page);
    assert((await camera()).zoom > 1);
    await page.setViewportSize(normal);
    await still(page);
    const back = await camera();
    assert.equal(back.zoom, chosen.zoom);
    assert(Math.abs(back.left - chosen.left) <= 1);
    assert.deepEqual(sent, []);
    clean(page);
  });

  test("A click near the right edge of Merge 31 cannot send it back", async t => {
    const pending = Promise.withResolvers();
    const { page, sent } = await review(chrome, t, { size: 22, decide: route => pending.resolve(route) });
    const footer = actions(page, 31);
    const merge = footer.locator("button.primary");
    await merge.focus();
    assert(await merge.locator("kbd").isVisible());
    const before = await geometry(footer, 3, "before pressing Merge");
    const [, [left, top, , height]] = before;
    await page.mouse.click(left + 2, top + height / 2);
    const message = page.getByTestId("agent-message");
    await message.getByText(/Dunlin/).waitFor();
    await page.keyboard.press("Escape");
    await message.waitFor({ state: "hidden" });
    await still(page);
    assert.deepEqual(sent, []);
    // Both reported x coordinates were painted blue but hit Send it back.
    // The y position depends on whether a Settings receipt is still visible.
    const y = before[0][1] + before[0][3] / 2;
    for (const x of [789, 790]) {
      assert(await merge.evaluate((el, [x, y]) => document.elementFromPoint(x, y)?.closest("button") === el, [x, y]));
    }
    await page.mouse.click(789, y);
    await footer.locator('button.primary[aria-busy="true"]').waitFor();
    assert.equal(await message.count(), 0);
    const route = await pending.promise;
    assert.deepEqual(sent, ["/api/live/pulls/do"]);
    assert.deepEqual(await geometry(footer, 3, "while merging"), before);
    await route.fulfill({ json: {
      number: 31, did: { do: "merge", how: "squash" }, at_ms: Date.now(),
      back: { does: { do: "revert" }, seen: "", says: "A second pull request can take it back." },
    } });
    await page.getByTestId("said").filter({ hasText: "31 was merged" }).waitFor();
    await footer.getByRole("button", { name: "Take it back" }).waitFor();
    await geometry(footer, 1, "after merging");
    clean(page);
  });

  test("Closing 1183 keeps the other button in place and offers Undo once", async t => {
    const pending = Promise.withResolvers();
    const { page, sent } = await review(chrome, t, { size: 22, decide: route => pending.resolve(route) });
    await page.keyboard.press("F8");
    const footer = actions(page, 1183);
    const send = footer.locator("button").first();
    await footer.locator("button:not([aria-disabled])").filter({ hasText: "Close 1183" }).waitFor();
    await still(page);
    assert(await send.locator("kbd").isVisible());
    const before = await geometry(footer, 2, "before closing");
    const [x, y, , height] = before[1];
    await page.mouse.click(x + 2, y + height / 2);
    await footer.locator('button[aria-busy="true"]').waitFor();
    const route = await pending.promise;
    assert.deepEqual(sent, ["/api/live/pulls/do"]);
    assert.equal(await send.locator("kbd").isVisible(), false);
    assert.equal(await send.getAttribute("aria-keyshortcuts"), null);
    assert.deepEqual(await geometry(footer, 2, "while closing"), before);
    await route.fulfill({ json: {
      number: 1183, did: { do: "close" }, at_ms: Date.now(),
      back: { does: { do: "reopen" }, seen: "", says: "It can be opened again." },
    } });
    await page.getByTestId("said").getByRole("button", { name: /Undo/ }).waitFor();
    assert.equal(await footer.locator("button").count(), 0);
    await page.keyboard.press("Control+g");
    await footer.getByRole("button", { name: "Open it again" }).waitFor();
    await geometry(footer, 1, "after dismissing Undo");
    assert.deepEqual(sent, ["/api/live/pulls/do"]);
    clean(page);
  });
}
