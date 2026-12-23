import assert from "node:assert/strict";
import { join } from "node:path";
import { withPage } from "./browser.mjs";
import { record } from "./capture.mjs";
import { api, bootPath, origin } from "./contract.mjs";
import { deckQuery, mailQuery, replies } from "./requests.mjs";
import { judge } from "./score.mjs";
import { skipOnboarding } from "./service.mjs";
import {
  canvas, currentGlance, generated, launch, pin, swarmTimes, viewRoot, watchSwarm, workspace,
} from "./surface.mjs";

async function request(page, text) {
  await launch(page);
  await page.keyboard.insertText(text);
  return generated(page);
}

function selection(view) {
  return view.cards.map(card => ({ kind: card.kind, ids: (card.items ?? []).map(item => item.id) }));
}

export async function persistence(browser, { boot, restart }) {
  await skipOnboarding(boot);
  const { pinned, item, temporary } = await withPage(browser, async page => {
    await workspace(page);
    const deck = await request(page, deckQuery);
    const item = await deck.root.getByTestId("item").first().getAttribute("data-item-id");
    assert(item && selection(deck.view).some(card => card.ids.includes(item)));
    const pinned = await pin(page, deck);
    assert.deepEqual(selection(pinned.view), selection(deck.view));
    const mail = await request(page, mailQuery);
    assert.notEqual(mail.view.id, deck.view.id);
    await mail.root.getByTestId("item").first().waitFor();
    assert.deepEqual((await canvas()).map(p => p.view.id), [pinned.view.id]);
    return { pinned, item, temporary: mail.view.id };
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
    await root.locator(`[data-testid="item"][data-item-id=${JSON.stringify(item)}]`).waitFor();
    assert.equal(await root.getAttribute("data-pinned"), "true");
    assert.equal(await viewRoot(page, temporary).count(), 0);
    assert.equal(await page.getByTestId("view").count(), 1);
  });
  return { pinnedRestored: true, temporaryAbsent: true, pass: true };
}

async function demoFlow(page) {
  const stills = {};
  async function dwell(name) {
    await page.waitForTimeout(420);
    stills[name] = await page.evaluate(() => performance.timeOrigin + performance.now());
    await page.waitForTimeout(420);
  }
  async function compose(name, drill) {
    await watchSwarm(page, name);
    const result = await generated(page, drill);
    const [moving, gathering, settled] = await swarmTimes(page, name);
    stills[`${name}-dispersing`] = (moving + gathering) / 2;
    stills[`${name}-forming`] = (gathering + settled) / 2;
    await dwell(name);
    return result;
  }

  await page.goto(origin);
  await page.getByTestId("onboarding").waitFor();
  await page.waitForFunction(() => performance.getEntriesByName("first-contentful-paint").length);
  const start = await page.evaluate(() => performance.timeOrigin +
    performance.getEntriesByName("first-contentful-paint")[0].startTime);
  await dwell("onboarding");
  const provider = page.getByTestId("provider-step");
  const next = page.getByTestId("onboarding-next");
  const name = page.getByTestId("onboarding-name");
  for (let step = 0; !await provider.isVisible(); step++) {
    assert(step < 8, "Onboarding did not advance to provider choice");
    await next.or(name).or(provider).filter({ visible: true }).first().waitFor();
    if (await provider.isVisible()) break;
    if (await name.isVisible() && !await name.inputValue()) {
      await name.pressSequentially("Sol", { delay: 130 });
    }
    await next.click();
    await page.waitForTimeout(600);
  }
  await dwell("provider");
  await page.getByTestId("provider-local").click();
  const finish = page.getByTestId("onboarding-finish");
  const canvas = page.getByTestId("canvas");
  await finish.or(canvas).filter({ visible: true }).first().waitFor();
  if (await finish.isVisible()) await finish.click();
  await canvas.waitFor();
  await dwell("canvas");
  const { settings } = await (await api(bootPath())).json();
  assert(settings.onboarded && settings.provider === null, "Expected the disconnected local composer");

  const input = await launch(page);
  await dwell("launcher");
  await input.pressSequentially(mailQuery, { delay: 64 });
  await currentGlance(page, mailQuery);
  await dwell("concise");
  const mail = await compose("mail");
  assert.equal(judge({ email: replies }, mail), null);
  const drill = mail.root.locator('[data-testid="card"][data-kind="email"]').getByTestId("drill").first();
  const detail = await compose("drill", drill);
  assert.notEqual(detail.view.id, mail.view.id);
  await pin(page, detail);
  await dwell("pinned");
  const end = await page.evaluate(() => performance.timeOrigin + performance.now());
  await page.waitForTimeout(150);
  return { start, end, stills };
}

export function demo(browser, state, dir) {
  return withPage(browser, (page, cdp) => record(page, cdp, join(dir, "demo"), demoFlow));
}
