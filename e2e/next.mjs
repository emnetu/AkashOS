import assert from "node:assert/strict";
import { enterWindow, events, origin } from "./contract.mjs";
import { projectName, standing, withProjectCopy } from "./day-project.mjs";
import { onScreen } from "./day-ui.mjs";
import { withBuildMonitor, withLoad } from "./load.mjs";
import { timingSeries } from "./performance.mjs";
import { demoQuery, replies } from "./requests.mjs";
import { judge } from "./score.mjs";
import { skipOnboarding, withService } from "./service.mjs";
import { pacingSummary, summary } from "./stats.mjs";
import { presentationTimeline, saveTrace, trace } from "./trace.mjs";

function observeAsk({ query, ids }) {
  const input = document.querySelector('[role="combobox"]');
  function visible(el) {
    if (!el?.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width && r.height && r.left < innerWidth && r.top < innerHeight && r.right > 0 && r.bottom > 0;
  }
  function when(name, ready) {
    requestAnimationFrame(() => {
      if (ready()) performance.mark(`qa-${name}`);
      else when(name, ready);
    });
  }
  window.addEventListener("input", event => {
    if (event.target === input && input.value === query) {
      performance.mark("qa-query", { startTime: event.timeStamp });
    }
  }, true);
  window.addEventListener("keydown", event => {
    if (event.ctrlKey && event.code === "KeyK") {
      performance.mark("qa-key", { startTime: event.timeStamp });
      when("ask", () => input === document.activeElement && input.ariaExpanded === "true" && visible(input) &&
        [...document.querySelectorAll('[role="option"]')].some(el => visible(el) && el.textContent.trim()));
    }
    if (event.key === "Enter" && event.target === input && input.value === query) {
      performance.mark("qa-submit", { startTime: event.timeStamp });
      when("answer", () => [...document.querySelectorAll('[data-testid="view"] [data-testid="item"]')]
        .some(el => ids.includes(el.dataset.itemId) && el.textContent.trim() && visible(el)));
    }
  }, true);
}

function observeZoom() {
  const world = document.querySelector('[data-testid="world"]');
  let direction;
  window.addEventListener("keydown", event => {
    if (!["1", "0"].includes(event.key)) return;
    direction = event.key === "1" ? "in" : "out";
    performance.mark(`qa-${direction}`, { startTime: event.timeStamp });
  }, true);
  new MutationObserver(() => {
    if (!direction) return;
    const moving = world.hasAttribute("data-moving");
    performance.mark(`qa-${direction}-${moving ? "moving" : "still"}`);
    if (!moving) direction = undefined;
  }).observe(world, { attributes: true, attributeFilter: ["data-moving"] });
}

async function waitForMark(page, name, hold = 400) {
  await page.waitForFunction(name => performance.getEntriesByName(`qa-${name}`).length, name);
  // Allow presentation feedback to arrive before typing or ending the trace.
  await page.waitForTimeout(hold);
}

async function firstContent(page, cdp) {
  const [boot] = await Promise.all([
    page.waitForResponse(r => r.url().startsWith(`${origin}/api/boot`)),
    enterWindow(page),
  ]);
  assert(boot.ok(), "Window boot failed");
  // The ticket takes the fragment. Start a new navigation on the admitted origin.
  await page.goto("about:blank");
  await cdp.send("Network.clearBrowserCache");
  await page.goto(`${origin}/#next`);
  await page.getByRole("list", { name: "Projects" }).getByRole("button", { name: new RegExp(projectName) }).waitFor();
  await page.waitForFunction(() => performance.getEntriesByName("first-contentful-paint").length);
  await page.evaluate(() => document.fonts.ready);
  const { fcp, transferred } = await page.evaluate(() => ({
    fcp: performance.getEntriesByName("first-contentful-paint")[0].startTime,
    transferred: performance.getEntriesByType("resource").some(r => r.name.endsWith(".wasm") && r.transferSize > 0),
  }));
  assert(transferred && fcp > 0, "Expected a new #next navigation with a transferred Wasm module");
  return fcp;
}

async function asking(page, cdp, query, path) {
  const ids = query === demoQuery ? replies : ["email-venue-headcount"];
  const input = page.getByRole("combobox", { name: /Ask/ });
  assert.equal(await input.getAttribute("aria-expanded"), "false");
  const requests = [];
  page.on("request", r => {
    if (r.url() === `${origin}/api/ask` && r.method() === "POST") requests.push(r);
  });
  const file = page.getByRole("region", { name: projectName, exact: true })
    .getByRole("textbox", { name: /[\\/]|[.]\w+$/ });
  const unavailable = page.getByRole("status").filter({ hasText: /can['\u2019]t answer questions yet|nothing matches/i });
  const item = page.getByTestId("view").getByTestId("item");
  assert(!await file.or(item).count(), "A previous result was already open");
  const data = await trace(cdp, async () => {
    await page.evaluate(observeAsk, { query, ids });
    await page.keyboard.press("Control+k");
    await waitForMark(page, "ask", 1200);
    await page.keyboard.insertText(query);
    await page.keyboard.press("Enter");
    await file.or(unavailable).or(item).first().waitFor();
    if (await item.count()) await waitForMark(page, "answer");
  });
  await saveTrace(path, data);
  const { mark, painted } = presentationTimeline(data, "key");
  const opened = painted("ask");
  assert(mark("key") <= opened && opened <= mark("query") && mark("query") <= mark("submit"),
    "Ask was not presented before typing");
  const askMs = (opened - mark("key")) / 1000;
  if (!requests.length) {
    const editor = await file.first().isVisible();
    assert(editor || await unavailable.first().isVisible(), "No verified answer or explanation");
    return { askMs, firstWordsMs: null, outcome: editor ? "project file" : "unavailable",
      openedFile: editor ? await file.first().getAttribute("aria-label") : null };
  }
  assert.equal(requests.length, 1);
  const [request] = requests;
  assert.equal(request.postDataJSON().ask.request, query);
  const response = await request.response();
  assert(response?.ok(), "The question did not receive a successful response");
  assert.equal(judge({ email: ids }, events(await response.text())), null);
  const firstWordsMs = (painted("answer") - mark("submit")) / 1000;
  assert(firstWordsMs >= 0, "The answer preceded its question");
  return { askMs, firstWordsMs, outcome: "answer" };
}

export function zoomIntervals(data) {
  const { mark, painted, pacing } = presentationTimeline(data, "in");
  const result = {};
  for (const direction of ["in", "out"]) {
    const from = mark(direction);
    const moving = mark(`${direction}-moving`);
    const end = painted(`${direction}-still`);
    assert(from <= moving && moving < mark(`${direction}-still`) && (direction === "out" || end <= mark("out")),
      "Overlapping or incomplete zoom");
    // Unlike the old swarm, a still overview submits no frames during the dwell.
    result[direction] = pacing(from, end);
  }
  return result;
}

async function zoom(page, cdp, path) {
  await page.goto("about:blank");
  await page.goto(`${origin}/#next/fixture`);
  const overview = page.getByRole("heading", { name: "50 projects", exact: true })
    .or(page.getByRole("navigation", { name: "Where you are" }).getByRole("button", { name: /^50 projects\b/ }));
  await overview.waitFor();
  // Newer overviews put the projects with a question in a separate list.
  const projects = page.getByRole("list", { name: /^(Projects|What needs you)$/ }).getByRole("listitem")
    .filter({ hasNot: page.getByRole("button", { name: /^Desk\b/ }) });
  assert.equal(await projects.count(), 50, "Expected 50 sample projects, excluding Desk");
  const harbor = page.getByRole("heading", { name: "Harbor", exact: true });
  await page.evaluate(() => document.fonts.ready);
  const data = await trace(cdp, async () => {
    await page.evaluate(observeZoom);
    await page.keyboard.press("1");
    await waitForMark(page, "in-still");
    assert(await onScreen(harbor), "Did not zoom into Harbor");
    await page.keyboard.press("0");
    await waitForMark(page, "out-still");
    assert(await onScreen(overview) && !await onScreen(harbor), "Did not return to the overview");
  });
  await saveTrace(path, data);
  return zoomIntervals(data);
}

export async function nextTrial(page, cdp, query, prefix) {
  const start = Date.now();
  const firstContentMs = await firstContent(page, cdp);
  const ask = await asking(page, cdp, query, `${prefix}-ask.json`);
  const fixtureZoom = await zoom(page, cdp, `${prefix}-zoom.json`);
  return { start, end: Date.now(), query, firstContentMs, ...ask, fixtureZoom };
}

export function nextSummary(cpuSlowdown, trials) {
  const answered = trials.filter(t => t.outcome === "answer");
  const { worstTrial, ...pacing } = pacingSummary(trials.flatMap(t => [t.fixtureZoom.in, t.fixtureZoom.out]));
  const fixtureZoom = { ...pacing, worstTrial: Math.ceil(worstTrial / 2), direction: worstTrial % 2 ? "in" : "out" };
  return { cpuSlowdown, firstContentMs: summary(trials.map(t => t.firstContentMs)),
    askMs: summary(trials.map(t => t.askMs)), answered: answered.length,
    firstWordsMs: answered.length ? summary(answered.map(t => t.firstWordsMs)) : null, fixtureZoom, trials };
}

async function measure({ boot, servicePids }, dir, check, between) {
  await standing(boot);
  await skipOnboarding(boot);
  check();
  const { gpu, series } = await timingSeries(dir, nextTrial, trial => {
    check();
    trial.minFreeBytes = between(trial.start, trial.end).minFreeBytes;
  });
  const runs = series.map(({ rate, trials }) => nextSummary(rate, trials));
  return { servicePids, gpu, runs, pass: runs.every(r => r.answered === r.trials.length) };
}

export function measureNext(executable, dir) {
  return withProjectCopy(executable, dir, async ({ binary, sandbox, repo, binarySha256 }) => {
    const result = await withBuildMonitor(check => withService(binary, sandbox,
      state => withLoad(dir, between => measure(state, dir, check, between)), { project: repo.path }));
    return { revision: repo.revision, binarySha256, ...result };
  });
}
