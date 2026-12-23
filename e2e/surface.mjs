import assert from "node:assert/strict";
import { api, enterWindow, events, origin } from "./contract.mjs";

export async function workspace(page, base = origin) {
  await enterWindow(page, base);
  await page.getByTestId("canvas").waitFor();
}

export async function launch(page) {
  await page.keyboard.press("Control+Space");
  await page.getByTestId("launcher").waitFor();
  const input = page.getByTestId("launcher-input");
  await input.waitFor();
  await page.waitForFunction(() =>
    document.activeElement?.getAttribute("data-testid") === "launcher-input");
  return input;
}

export async function currentGlance(page, query) {
  await page.waitForFunction(query => {
    const result = document.querySelector('[data-testid="glance"]');
    return result?.dataset.query === query && result.textContent.trim() &&
      result.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  }, query);
}

export function askResponse(page) {
  return page.waitForResponse(response =>
    response.url() === `${origin}/api/ask` && response.request().method() === "POST");
}

export function viewRoot(page, id) {
  assert(typeof id === "string" && id.length);
  return page.locator(`[data-testid="view"][data-view-id=${JSON.stringify(id)}]`);
}

export async function generated(page, drill) {
  const [response] = await Promise.all([
    askResponse(page),
    drill ? drill.click() : page.keyboard.press("Enter"),
  ]);
  const { ask } = response.request().postDataJSON();
  assert.equal(ask.type, drill ? "drill" : "request");
  assert.equal(response.status(), 200);
  const { view, notice, timing } = events(await response.text());
  assert(view, `Expected a generated view, got ${notice?.reason}`);
  assert.equal(view.provenance.by, "local");
  const root = viewRoot(page, view.id);
  await root.waitFor();
  await root.getByTestId("card").first().waitFor();
  assert.equal(await root.getAttribute("data-provenance"), "local");
  assert.equal(await root.getAttribute("data-pinned"), "false");
  return { view, root, ask, timing };
}

export async function canvas() {
  return (await api("/api/canvas")).json();
}

export async function pin(page, result) {
  const [saved] = await Promise.all([
    page.waitForResponse(r => r.url().startsWith(`${origin}/api/canvas/`) &&
      r.request().method() === "PUT"),
    result.root.getByTestId("pin").click(),
  ]);
  assert(saved.ok(), `Pin returned HTTP ${saved.status()}`);
  await result.root.and(page.locator('[data-pinned="true"]')).waitFor();
  const placements = await canvas();
  assert.equal(placements.length, 1);
  assert.equal(placements[0].view.id, result.view.id);
  return placements[0];
}

// Read short-lived draw phases in-page; driver round trips can miss a frame.
export async function watchSwarm(page, prefix) {
  await page.evaluate(prefix => {
    const phases = ["dispersing", "forming", "settled"];
    const observer = new MutationObserver(() => {
      const swarm = document.querySelector('[data-testid="swarm"]');
      if (swarm?.dataset.phase !== phases[0]) return;
      if (phases[0] !== "settled" &&
          !swarm.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return;
      performance.mark(`${prefix}-${phases.shift()}`);
      if (!phases.length) observer.disconnect();
    });
    observer.observe(document, {
      attributes: true, attributeFilter: ["data-phase"], childList: true, subtree: true,
    });
  }, prefix);
}

export async function swarmTimes(page, prefix) {
  await page.waitForFunction(prefix =>
    performance.getEntriesByName(`${prefix}-settled`).length === 1, prefix);
  return page.evaluate(prefix =>
    ["dispersing", "forming", "settled"].map(phase =>
      performance.timeOrigin + performance.getEntriesByName(`${prefix}-${phase}`)[0].startTime), prefix);
}
