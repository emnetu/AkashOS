// A refresh can enter and leave the sample day while a request is waiting.
// Only boot, reads and the shared stream reach the service. No project or account is needed.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
afterEach(t => leave(chrome, t));
after(() => chrome?.close());

const place = {
  id: "orchard", name: "Orchard", project: "orchard", spot: { x: 4500, y: 600 },
  standing: { line: "One file changed.", pace: "quiet", since_ms: null, needs: [] },
};
const version = {
  id: "earlier", at_ms: 1, note: "Before work",
  covers: { what: "project", files: 1, bytes: 42, not_saved: [], not_saved_count: 0 },
};
const empty = { entries: [], entries_count: 0, files: 0 };
const preview = {
  seen: "now", comes_back: empty, changes_back: empty, goes_away: empty,
  blocked: [], blocked_count: 0, not_covered: [], not_covered_count: 0,
  history_changed: false, other_project: false,
};

async function desk(t) {
  let sample = false;
  const writes = [];
  const streams = [];
  const checkpoints = [];
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await page.route("**/api/**", async route => {
        const request = route.request();
        const path = new URL(request.url()).pathname;
        if (path === "/api/world") {
          return route.fulfill({ json: { places: [place], view: null, sample: sample ? { away: null } : null } });
        }
        if (path === "/api/boot") {
          const response = await route.fetch();
          const boot = await response.json();
          boot.canvas = [];
          boot.settings.text_size = 15;
          boot.settings.code_size = 15;
          boot.settings.provider = "claude";
          boot.providers = [{
            id: "claude", label: "Claude", maker: "Test", methods: ["api_key"],
            state: { state: "connected", model: "Test only", account: null, method: "api_key" },
          }];
          return route.fulfill({ response, json: boot });
        }
        if (path === "/api/stream") {
          streams.push(!!request.postDataJSON().checkpoints);
          return route.continue();
        }
        if (path === "/api/memory/status") {
          return route.fulfill({ json: { enabled: false, message: "Memory is off." } });
        }
        if (path === "/api/live/repository") {
          return route.fulfill({ status: 404, json: { message: "This folder has no Git repository." } });
        }
        if (path === "/api/live/pulls") {
          return route.fulfill({ json: {
            project_id: place.project, version: 1, line: "", looking: false, places: { taken: 0 },
            merges: [], mine: [], to_review: [], left_out: 0,
          } });
        }
        if (path.startsWith("/api/live/checkpoints")) checkpoints.push(path);
        if (path === "/api/live/checkpoints") return route.fulfill({ json: [version] });
        if (path === "/api/live/checkpoints/preview") return route.fulfill({ json: preview });
        if (path === "/api/world/view" || path === "/api/memory/leave") return route.fulfill({ status: 204 });
        if (path.startsWith("/api/providers")) {
          writes.push("unexpected provider request");
          return route.fulfill({ json: [] });
        }
        if (request.method() === "GET") return route.continue();
        if (path === "/api/setting") {
          writes.push(request.postDataJSON().to);
          return route.fulfill({ json: null });
        }
        writes.push(path);
        if (path === "/api/live/checkpoints/save") {
          return route.fulfill({ json: { ...version, id: "saved", by_hand: true } });
        }
        return route.fulfill({ status: 204 });
      });
    },
  });
  await ready(page);
  await still(page);
  async function refresh(next) {
    sample = next;
    const subscribed = page.waitForRequest(r =>
      r.url().endsWith("/api/stream") && !!r.postDataJSON().checkpoints === !next);
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.getByTestId("sample-day").waitFor({ state: next ? "visible" : "detached" });
    await subscribed;
    await still(page);
    assert.equal(streams.at(-1), !next);
  }
  // Hold just this request. Its response still goes through the isolated routes above.
  async function hold(path) {
    const arrived = page.waitForRequest("**" + path);
    const resume = Promise.withResolvers();
    t.after(() => resume.resolve());
    await page.route("**" + path, async route => {
      await resume.promise;
      await route.fallback();
    }, { times: 1 });
    const release = async () => {
      const reply = page.waitForResponse("**" + path);
      resume.resolve();
      assert.ok((await reply).ok());
      await still(page);
    };
    return { arrived, release };
  }
  return { page, writes, refresh, hold, checkpoints };
}

test("A held list cannot save a checkpoint after a trip through the sample day", async t => {
  const { page, writes, refresh, hold, checkpoints } = await desk(t);
  await page.getByRole("button", { name: "Open project", exact: true }).click();
  await still(page);
  await page.keyboard.press("Control+h");
  const keep = page.getByRole("button", { name: "Keep Orchard as it is now" });
  const earlier = page.getByRole("button", { name: "Earlier versions of Orchard" });
  await keep.waitFor();
  await still(page);
  const list = await hold("/api/live/checkpoints");
  await keep.click();
  await list.arrived;
  await refresh(true);
  assert.equal(await keep.count(), 0);
  assert.equal(await earlier.count(), 0);
  await refresh(false);
  const before = checkpoints.length;
  await list.release();
  // The held list itself may finish. It cannot start another request.
  const stale = checkpoints.slice(before + 1);
  await earlier.click();
  const saved = page.waitForResponse("**/api/live/checkpoints/save");
  await keep.click();
  assert.ok((await saved).ok());
  await still(page);
  clean(page);
  assert.deepEqual({ stale, writes }, { stale: [], writes: ["/api/live/checkpoints/save"] });
  await page.context().close();
});

test("A trip through the sample day cancels queued provider choices but keeps local edits", async t => {
  const { page, writes, refresh, hold } = await desk(t);
  await page.keyboard.press("Control+,");
  const row = name => page.locator('[data-setting="' + name + '"]');
  async function larger(name) {
    await row(name).locator("button").first().click();
    await row(name).getByRole("button", { name: "Larger" }).click();
  }
  const chooseLocal = async () => {
    await row("provider").locator("button").first().click();
    await row("provider").getByRole("radio", { name: "AkashOS without a model" }).click();
  };
  const setting = await hold("/api/setting");
  await larger("text_size");
  await setting.arrived;
  await chooseLocal();
  await larger("code_size");
  await refresh(true);
  assert.equal(await row("provider").count(), 0);
  await refresh(false);
  const code = page.waitForResponse(r => r.url().endsWith("/api/setting") &&
    r.request().postDataJSON().to.setting === "code_size");
  await setting.release();
  await code;
  await still(page);
  const stale = writes.filter(to => to.setting === "provider").length;
  assert.deepEqual({ stale, writes }, { stale: 0, writes: [
    { setting: "text_size", value: 16 }, { setting: "code_size", value: 16 },
  ] });
  assert.match(await row("provider").innerText(), /Claude/);
  assert.equal(await row("code_size").getByRole("spinbutton").getAttribute("aria-valuenow"), "16");
  const saved = page.waitForResponse("**/api/setting");
  await chooseLocal();
  await saved;
  await still(page);
  clean(page);
  assert.deepEqual(writes.slice(2), [{ setting: "provider", value: null }]);
  await page.context().close();
});
