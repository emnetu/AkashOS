import assert from "node:assert/strict";
import { join } from "node:path";
import { withPage } from "./browser.mjs";
import { record } from "./capture.mjs";
import { api, bootPath, enterWindow } from "./contract.mjs";
import { demoQuery, headcountQuery, replies } from "./requests.mjs";
import { judge } from "./score.mjs";
import { skipOnboarding } from "./service.mjs";
import {
  canvas, currentGlance, generated, launch, pin, swarmTimes, viewRoot, watchSwarm, workspace,
} from "./surface.mjs";

const theoId = "email-brass-delay";

function itemIn(root, id) {
  return root.locator(`[data-testid="item"][data-item-id=${JSON.stringify(id)}]`);
}

async function mailView(page, name, ids, drill) {
  await watchSwarm(page, name);
  const result = await generated(page, drill);
  assert.equal(judge({ email: ids }, result), null);
  const phases = await swarmTimes(page, name);
  for (const id of ids) await itemIn(result.root, id).waitFor();
  return { ...result, phases };
}

async function openTheo(page, list) {
  const drill = itemIn(list.root, theoId).getByTestId("drill");
  const letter = await mailView(page, "theo", [theoId], drill);
  assert.deepEqual(letter.ask.target, { to: "item", id: theoId });
  assert.notEqual(letter.view.id, list.view.id);
  return letter;
}

function selection(view) {
  return view.cards.map(card => ({ kind: card.kind, ids: (card.items ?? []).map(item => item.id) }));
}

export async function persistence(browser, { boot, restart, servicePids }) {
  await skipOnboarding(boot);
  const { pinned, temporary } = await withPage(browser, async page => {
    await workspace(page);
    await launch(page);
    await page.keyboard.insertText(demoQuery);
    const list = await mailView(page, "mail", replies);
    const letter = await openTheo(page, list);
    const pinned = await pin(page, letter);
    assert.deepEqual(selection(pinned.view), selection(letter.view));
    await launch(page);
    await page.keyboard.insertText(headcountQuery);
    const temporary = await mailView(page, "temporary", ["email-venue-headcount"]);
    assert.notEqual(temporary.view.id, pinned.view.id);
    assert.deepEqual((await canvas()).map(p => p.view.id), [pinned.view.id]);
    return { pinned, temporary: temporary.view.id };
  });

  const restored = await restart();
  for (const placements of [restored.canvas, await canvas()]) {
    assert.equal(placements.length, 1);
    for (const key of ["id", "x", "y", "width", "z"]) {
      assert.equal(placements[0][key], pinned[key]);
    }
    assert.equal(placements[0].view.id, pinned.view.id);
    assert.deepEqual(selection(placements[0].view), selection(pinned.view));
  }
  await withPage(browser, async page => {
    await workspace(page);
    const root = viewRoot(page, pinned.view.id);
    await itemIn(root, theoId).waitFor();
    assert.equal(await root.getAttribute("data-pinned"), "true");
    assert.equal(await viewRoot(page, temporary).count(), 0);
    assert.equal(await page.getByTestId("view").count(), 1);
  });
  return { servicePids, pinnedId: pinned.view.id, pinnedItems: selection(pinned.view), temporaryId: temporary,
    pinnedRestored: true, temporaryAbsent: true, pass: true };
}

export async function demoFlow(page) {
  const stills = {};
  async function dwell(name) {
    await page.waitForTimeout(420);
    stills[name] = await page.evaluate(() => performance.timeOrigin + performance.now());
    await page.waitForTimeout(420);
  }
  async function show(name, { phases: [moving, gathering, settled] }) {
    stills[`${name}-dispersing`] = (moving + gathering) / 2;
    stills[`${name}-forming`] = (gathering + settled) / 2;
    await dwell(name);
  }

  await enterWindow(page);
  await page.getByTestId("onboarding").waitFor();
  await page.waitForFunction(() => performance.getEntriesByName("first-contentful-paint").length);
  const start = await page.evaluate(query => {
    const mark = (name, event) => performance.mark(`demo-${name}`, { startTime: event.timeStamp });
    window.addEventListener("click", event => {
      const button = event.target.closest('[data-testid="provider-local"], [data-testid="drill"], [data-testid="pin"]');
      if (button) mark(button.dataset.testid, event);
    }, true);
    window.addEventListener("keydown", event => {
      if (event.ctrlKey && event.code === "Space") mark("launcher", event);
      if (event.key === "Enter") mark("submit", event);
    }, true);
    window.addEventListener("input", event => {
      if (event.target.dataset.testid !== "launcher-input") return;
      if (event.target.value.length === 1) mark("typing", event);
      if (event.target.value === query) mark("typed", event);
    }, true);
    return performance.timeOrigin + performance.getEntriesByName("first-contentful-paint")[0].startTime;
  }, demoQuery);
  await dwell("onboarding");
  await page.getByTestId("provider-step").waitFor();
  await dwell("provider");
  await page.getByTestId("provider-local").click();
  await page.getByTestId("canvas").waitFor();
  await dwell("canvas");
  const { settings } = await (await api(bootPath())).json();
  assert(settings.onboarded && settings.provider === null, "Expected the disconnected local composer");

  const input = page.getByTestId("launcher-input");
  if (!await input.isVisible()) await launch(page);
  await dwell("launcher");
  await input.pressSequentially(demoQuery, { delay: 64 });
  await currentGlance(page, demoQuery);
  await dwell("concise");
  const mail = await mailView(page, "mail", replies);
  await show("mail", mail);
  const detail = await openTheo(page, mail);
  await show("theo", detail);
  await pin(page, detail);
  await dwell("pinned");
  const { end, steps } = await page.evaluate(() => ({
    end: performance.timeOrigin + performance.now(),
    steps: Object.fromEntries(performance.getEntriesByType("mark")
      .filter(m => /^(demo|mail|theo)-/.test(m.name))
      .map(m => [m.name, performance.timeOrigin + m.startTime])),
  }));
  await page.waitForTimeout(150);
  return { start, end, stills, steps };
}

export function demo(browser, state, dir) {
  return withPage(browser, (page, cdp) => record(page, cdp, join(dir, "demo"), demoFlow));
}
