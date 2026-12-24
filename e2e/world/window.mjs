// A window onto the new surface, for tests with real clicks and keys. Every window has a
// fresh browser profile and comes in with a ticket of its own, like a person does.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdir, readFile, rmdir, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { promisify } from "node:util";
import { chromium } from "playwright-core";

const run = promisify(execFile);
export const origin = process.env.WORLD_ORIGIN ?? "http://127.0.0.1:7813";
const service = process.env.WORLD_SERVICE ?? String.raw`D:\akash-build\target-surface\debug\akashd.exe`;
const data = process.env.WORLD_DATA ?? String.raw`D:\akash-build\data-surface`;
const keys = process.env.WORLD_KEYS ?? String.raw`D:\akash-build\keys-surface`;

async function ticket() {
  const { stdout } = await run(service, ["window-ticket"], {
    env: { ...process.env, AKASH_ADDR: new URL(origin).host, AKASH_DATA: data, AKASH_KEYS: keys },
    windowsHide: true,
  }).catch(() => {
    // The error of execFile carries what was printed.
    throw new Error("The service gave no ticket");
  });
  return stdout.trim();
}

/// There is one ticket at a time and it works once, but test files run side by side. So each
/// waits for its turn.
async function inTurn(work) {
  const turn = join(tmpdir(), `akash-enter-${new URL(origin).port}`);
  while (!await mkdir(turn).then(() => true, () => false)) {
    // One that was stopped halfway can't give its turn back.
    const since = await stat(turn).then(({ mtimeMs }) => Date.now() - mtimeMs, () => 0);
    if (since > 60_000) await rmdir(turn).catch(() => {});
    await wait(50);
  }
  try {
    return await work();
  } finally {
    await rmdir(turn).catch(() => {});
  }
}

/// Something else may still have been faster with the ticket.
async function enter(page) {
  for (let left = 8; left > 0; left -= 1) {
    const answer = page.waitForResponse(response => new URL(response.url()).pathname === "/api/enter");
    await page.goto(`${origin}/#enter=${await ticket()}`);
    if ((await answer).ok()) {
      await page.waitForFunction(() => !location.hash.includes("enter"));
      page.wrong.length = 0;
      return;
    }
    await page.goto("about:blank");
  }
  assert.fail("The service let nobody in");
}

/// With STYLES=1 the styles come from this checkout, so a change shows without a build.
/// Two files are called `tokens.css`: those stay as the service has them.
async function ownStyles(page) {
  await page.route(url => url.pathname === "/", async route => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, body: (await answer.text()).replace(/ integrity="[^"]*"/g, "") });
  });
  await page.route(/\/[\w-]+-[0-9a-f]{16}\.css$/, async route => {
    const name = /\/([\w-]+)-[0-9a-f]{16}\.css$/.exec(route.request().url())[1];
    const own = new URL(`../../crates/akash-surface/style/world/${name}.css`, import.meta.url);
    const body = name === "tokens" ? null : await readFile(own, "utf8").catch(() => null);
    await (body === null ? route.fallback() : route.fulfill({ contentType: "text/css", body }));
  });
}

export async function browser() {
  return chromium.launch({
    executablePath: String.raw`C:\Program Files\Google\Chrome\Application\chrome.exe`,
    headless: true,
    args: ["--enable-gpu", "--use-angle=d3d11", "--force-high-performance-gpu"],
  });
}

/// The service is busy, or another window searches the same project. The window asks again by
/// itself, so only what it does after that counts. A folder without a repository has none to
/// show.
function isExpected(message) {
  const status = /status of (\d+)/.exec(message.text())?.[1];
  const { url } = message.location();
  return (
    status === "429" ||
    (status === "409" && url.includes("/api/live/search")) ||
    (status === "404" && url.includes("/api/live/repository"))
  );
}

/// Opens the new surface. `cpu` is how many times slower the processor is.
export async function open(chrome, { hash = "#next/fixture", search = "", width = 1440, height = 900, cpu = 1, calm = false, before } = {}) {
  const context = await chrome.newContext({
    viewport: { width, height },
    reducedMotion: calm ? "reduce" : "no-preference",
  });
  const page = await context.newPage();
  page.wrong = [];
  page.on("pageerror", error => page.wrong.push(error.message));
  page.on("console", message => {
    if (message.type() === "error" && !isExpected(message)) page.wrong.push(message.text());
  });
  await inTurn(() => enter(page));
  const cdp = await context.newCDPSession(page);
  if (process.env.STYLES) await ownStyles(page);
  if (before) await before(page, cdp);
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: cpu });
  page.cdp = cdp;
  page.on("response", async response => {
    if (response.request().method() !== "PUT" || !response.url().endsWith("/api/world/view")) return;
    page.noted = (await where(page).catch(() => null))?.view;
  });
  await page.goto("about:blank");
  await page.goto(`${origin}/${search}${hash}`);
  return page;
}

/// Someone who has been nowhere yet stands at the desk, wherever the window before this one was.
/// For `before`. A reload leads to where they are by then.
export async function first(page) {
  await page.route("**/api/world", async route => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), view: null } });
  }, { times: 1 });
}

export async function ready(page) {
  await page.locator('[data-testid="world"][data-ready]').waitFor();
}

/// Waits until nothing moves any more.
export async function still(page) {
  await page.waitForTimeout(60);
  // The view may stand still while a question is on its way from the field to its answer.
  await page.locator('[data-testid="world"]:not([data-moving]):not(:has(.w-ask-sent))').waitFor();
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
}

/// Waits until the service has noted where someone is now, so a reload leads back here.
export async function noted(page) {
  for (let tries = 0; tries < 40; tries++) {
    if (page.noted === (await where(page)).view) return;
    await page.waitForTimeout(100);
  }
  assert.fail("The service never heard where someone is");
}

/// Where the person is: the element with the focus, its caret and scroll position, and the view.
export async function where(page) {
  return page.evaluate(() => {
    const at = document.activeElement;
    // Far away the person sees the sheet. Where it hangs in the world says nothing.
    const near = document.querySelector("[data-testid=world][data-near]");
    const sheet = document.querySelector(".w-far")?.getBoundingClientRect();
    const layer = document.querySelector(".w-world");
    return {
      focus: at?.id || at?.dataset?.testid || at?.tagName,
      inside: at?.closest("[data-testid=thing]")?.dataset.id ?? at?.closest("[data-testid=place]")?.dataset.id ?? null,
      caret: at?.selectionStart ?? null,
      end: at?.selectionEnd ?? null,
      scroll: at?.scrollTop ?? null,
      view: near ? layer.style.transform : [sheet?.left, sheet?.top, sheet?.width].map(Math.round).join(" "),
    };
  });
}

/// For `afterEach`: closes what a failed test has left open. With SHOTS=<folder> there is a
/// picture of it.
export async function leave(chrome, test) {
  for (const [at, page] of chrome.contexts().flatMap(context => context.pages()).entries()) {
    const name = `failed-${test.name.replace(/[^\w]+/g, "-")}-${at}.png`;
    if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, name) }).catch(() => {});
    await page.context().close();
  }
}

export function clean(page) {
  assert.deepEqual(page.wrong, [], "Nothing may go wrong in the page");
}
