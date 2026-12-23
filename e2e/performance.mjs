import { withPage } from "./browser.mjs";
import { glance } from "./contract.mjs";
import { deckQuery, mailQuery, scripted } from "./requests.mjs";
import { skipOnboarding } from "./service.mjs";
import { summary } from "./stats.mjs";
import { generated, launch, swarmTimes, watchSwarm, workspace } from "./surface.mjs";
import { analyze, trace } from "./trace.mjs";

export async function lookups({ boot }) {
  await skipOnboarding(boot);
  const serviceUs = [];
  const roundTripMs = [];
  for (let i = 0; i < 3 * scripted.length; i++) {
    const [query] = scripted[i % scripted.length];
    const start = performance.now();
    const result = await glance(query, i + 1);
    roundTripMs.push(performance.now() - start);
    serviceUs.push(result.took_us);
  }
  return { serviceUs: summary(serviceUs), roundTripMs: summary(roundTripMs) };
}

// Mark input at its browser event timestamp, not after Playwright returns.
// Mark visible content inside a render cycle; trace.mjs follows it to display.
function observe(query) {
  const visible = el => {
    if (!el?.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.left < innerWidth && r.top < innerHeight &&
      r.right > 0 && r.bottom > 0;
  };
  const find = id => document.querySelector(`[data-testid="${id}"]`);
  function time(event, start, end, ready) {
    performance.mark(`qa-${start}`, { startTime: event.timeStamp });
    function sample() {
      if (ready()) performance.mark(`qa-${end}`);
      else requestAnimationFrame(sample);
    }
    requestAnimationFrame(sample);
  }
  window.addEventListener("keydown", event => {
    if (event.ctrlKey && event.code === "Space") {
      time(event, "key", "launcher", () => visible(find("launcher")) && visible(find("launcher-input")));
    }
    if (event.key === "Enter" && event.target === find("launcher-input")) {
      time(event, "submit", "view", () => {
        const view = find("view");
        return view?.dataset.viewId && visible(view) && visible(view.querySelector('[data-testid="card"]'));
      });
    }
  }, true);
  window.addEventListener("input", event => {
    if (event.target !== find("launcher-input") || event.target.value !== query) return;
    time(event, "query", "glance", () => {
      const result = find("glance");
      return result?.dataset.query === query && result.textContent.trim() && visible(result);
    });
  }, true);
}

export async function trial(page, cdp, query) {
  await workspace(page);
  await page.evaluate(() => document.fonts.ready);
  await page.evaluate(observe, query);
  const wait = name => page.waitForFunction(name =>
    performance.getEntriesByName(`qa-${name}`).length === 1, name);
  const data = await trace(cdp, async () => {
    await launch(page);
    await wait("launcher");
    await page.keyboard.insertText(query);
    await wait("glance");
    await watchSwarm(page, "qa");
    await generated(page);
    await wait("view");
    await swarmTimes(page, "qa");
    // Presentation feedback trails the JS callbacks by several vsyncs.
    await page.waitForTimeout(200);
  });
  return analyze(data);
}

export async function measure(browser, state) {
  const lookup = await lookups(state);
  const runs = [];
  for (const rate of [1, 4]) {
    const trials = [];
    for (let i = 0; i < 10; i++) {
      const query = i % 2 === 0 ? mailQuery : deckQuery;
      trials.push(await withPage(browser, (page, cdp) => trial(page, cdp, query), rate));
    }
    const timingsMs = {};
    for (const key of Object.keys(trials[0].timingsMs)) {
      timingsMs[key] = summary(trials.map(t => t.timingsMs[key]));
    }
    const worstFrameMs = Math.max(...trials.map(t => t.transitions.gapsMs.max));
    runs.push({ cpuSlowdown: rate, timingsMs, worstFrameMs, pass: trials.every(t => t.pass), trials });
  }
  return { lookup, runs, pass: runs.every(r => r.pass) };
}
