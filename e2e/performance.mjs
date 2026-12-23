import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { withPage } from "./browser.mjs";
import { glance } from "./contract.mjs";
import { demoQuery, headcountQuery, replies, scripted } from "./requests.mjs";
import { judge } from "./score.mjs";
import { skipOnboarding } from "./service.mjs";
import { pacingSummary, summary } from "./stats.mjs";
import { generated, launch, swarmTimes, watchSwarm, workspace } from "./surface.mjs";
import { analyze, trace } from "./trace.mjs";

function lookupTimes(samples) {
  return {
    serviceUs: summary(samples.map(s => s.serviceUs)),
    roundTripMs: summary(samples.map(s => s.roundTripMs)),
  };
}

function claimsNothing({ headline }) {
  if (headline === null) return false;
  const text = headline.trim();
  return /^(?:(?:yes|no),\s+)?nothing\b/i.test(text) ||
    /^no\s+(?:matches|results|items|(?:unread )?emails?|(?:finished )?tasks|photos|files|notes|numbers|events)\b/i.test(text);
}

export async function prefixLookups(requests, sample) {
  const trials = [];
  for (const [index, request] of requests.entries()) {
    let prefix = "";
    let characters = 0;
    for (const char of request) {
      prefix += char;
      trials.push({ request: index + 1, characters: ++characters, complete: prefix === request,
        ...await sample(prefix) });
    }
  }

  // A silent preview isn't a negative answer. A negative headline can also
  // appear above suggested items, so counting empty hit lists isn't enough.
  const unfinished = trials.filter(t => !t.complete);
  const negative = unfinished.filter(claimsNothing);
  return {
    ...lookupTimes(trials),
    unfinished: {
      ...lookupTimes(unfinished),
      noHits: unfinished.filter(t => !t.hitCount).length,
      claimsNothing: negative.length,
      bareNothing: negative.filter(t => t.headline.trim() === "Nothing.").length,
      withHits: negative.filter(t => t.hitCount > 0).length,
      affectedRequests: new Set(negative.map(t => t.request)).size,
    },
    trials,
  };
}

export async function lookups({ boot }) {
  await skipOnboarding(boot);
  let seq = 0;
  async function sample(query) {
    const start = performance.now();
    const result = await glance(query, ++seq);
    return { roundTripMs: performance.now() - start, serviceUs: result.took_us,
      headline: result.headline, hitCount: result.hits.length };
  }
  // Preserve the original complete-request benchmark, including its order.
  const complete = [];
  for (let pass = 0; pass < 3; pass++) {
    for (const [query] of scripted) complete.push(await sample(query));
  }
  const prefixes = await prefixLookups(scripted.map(([query]) => query), sample);
  const example = [];
  for (const query of ["what", "what needs", demoQuery.toLowerCase()]) {
    example.push({ query, ...await sample(query) });
  }
  return { ...lookupTimes(complete), trials: complete, prefixes, example };
}

// Mark input at its browser event timestamp, not after Playwright returns.
// Mark visible content inside a render cycle; trace.mjs follows it to display.
function observe({ query, ids }) {
  const visible = el => {
    if (!el?.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.left < innerWidth && r.top < innerHeight &&
      r.right > 0 && r.bottom > 0;
  };
  const find = id => document.querySelector(`[data-testid="${id}"]`);
  function time(event, start, end, ready) {
    performance.mark(`qa-${start}`, { startTime: event.timeStamp });
    performance.mark(`qa-${start}-received`);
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
        if (!view?.dataset.viewId || !visible(view)) return false;
        // The article has a box well before the email ink begins to appear.
        const items = () => [...view.querySelectorAll('[data-testid="card"] [data-testid="item"]')];
        const shown = item => visible(item) && item.textContent.trim();
        if (!items().some(shown)) return false;
        function complete() {
          const current = items();
          const allShown = ids.every(id => current.some(item => item.dataset.itemId === id && shown(item)));
          if (allShown && !view.getAnimations({ subtree: true }).some(
            animation => animation.playState === "running" && animation.effect.getTiming().iterations !== Infinity
          )) performance.mark("qa-complete");
          else requestAnimationFrame(complete);
        }
        complete();
        return true;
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

export async function trial(page, cdp, query, path) {
  await workspace(page);
  await page.evaluate(() => document.fonts.ready);
  const ids = query === demoQuery ? replies : ["email-venue-headcount"];
  await page.evaluate(observe, { query, ids });
  const wait = (name, hold = 0) => page.waitForFunction(({ name, hold }) => {
    const [mark] = performance.getEntriesByName(`qa-${name}`);
    return mark && performance.now() - mark.startTime >= hold;
  }, { name, hold });
  let answer;
  const start = Date.now();
  const data = await trace(cdp, async () => {
    // Trace a few real canvas frames before keydown so the interval crossing
    // the key is measured, not mistaken for missing presentation feedback.
    await page.evaluate(async () => {
      for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
    });
    await launch(page);
    // Leave the marked result on screen long enough to present before the next input.
    await wait("launcher", 100);
    await page.keyboard.insertText(query);
    await wait("glance", 100);
    await watchSwarm(page, "qa");
    answer = await generated(page);
    await wait("complete");
    await swarmTimes(page, "qa");
    // Presentation feedback trails the JS callbacks by several vsyncs.
    await page.waitForTimeout(200);
  });
  const end = Date.now();
  await writeFile(path, JSON.stringify(data));
  const renderer = await page.getByTestId("swarm").getAttribute("data-renderer");
  assert.equal(renderer, "webgl2", "The actual swarm did not use the WebGL renderer");
  assert.equal(answer.ask.request, query);
  assert.equal(judge({ email: ids }, answer), null);
  const network = await page.evaluate(() => {
    const end = (path, mark) => performance.getEntriesByName(location.origin + path, "resource").at(-1).responseEnd -
      performance.getEntriesByName(`qa-${mark}`)[0].startTime;
    return { glance: end("/api/glance", "query"), ask: end("/api/ask", "submit") };
  });
  return { start, end, renderer, variant: answer.view.cards[0].variant, networkEndMs: network,
    serviceMs: answer.timing.total_ms, ...analyze(data) };
}

export async function measure(browser, state, dir) {
  const lookup = await lookups(state);
  const runs = [];
  for (const rate of [1, 4]) {
    const trials = [];
    for (let i = 0; i < 10; i++) {
      const query = i % 2 === 0 ? demoQuery : headcountQuery;
      const path = join(dir, `trace-${rate}x-${i + 1}.json`);
      trials.push(await withPage(browser, (page, cdp) => trial(page, cdp, query, path), rate));
    }
    const timingsMs = {};
    for (const key of Object.keys(trials[0].timingsMs)) {
      timingsMs[key] = summary(trials.map(t => t.timingsMs[key]));
    }
    const transitions = pacingSummary(trials.map(t => t.transitions));
    const swarm = pacingSummary(trials.map(t => t.swarm));
    const cleanTrials = trials.filter(t => t.pass).length;
    runs.push({ cpuSlowdown: rate, timingsMs, transitions, swarm, worstFrameMs: transitions.worstFrameMs,
      cleanTrials, pass: cleanTrials === trials.length, trials });
  }
  return { lookup, runs, pass: runs.every(r => r.pass) };
}
