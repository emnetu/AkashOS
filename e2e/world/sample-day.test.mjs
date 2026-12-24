// This window has a service project and a real stream, but its day and offers are controlled.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { agent, memory } from "./memory.mjs";
import { browser, clean, first, leave, noted, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

async function done(page) {
  clean(page);
  await page.context().close();
}

const project = "orchard";
const refused = "You can’t start an agent in the sample day.";
const offer = (label, deed) => ({ label, deed, effect: "", way_back: true });
const start = offer("Prepare the task", { do: "prepare_run", project, task: "Update the index", practice: true });
const question = {
  id: "order", asks: "Keep the old order?", since_ms: 1, by_ms: null,
  from: { from: "akash_os" }, holds_up: [], offers: [offer("Show keys", { do: "help" })],
};
const place = {
  id: "green", name: "Orchard", project, spot: { x: 4500, y: 600 },
  standing: { line: "One file changed on main.", pace: "quiet", since_ms: null, needs: [question] },
};
const mark = page => page.getByTestId("sample-day");
const newAgent = page => page.locator(".w-preview-actions button").filter({ hasText: "New agent" });
const comparison = page => page.locator(".w-line button").filter({ hasText: "One file changed" });
const entries = page => page.getByTestId("entry").locator("strong");

async function windowFor({ sample = true, places = [place], runs = [], width = 1280 } = {}) {
  let view = null;
  const streams = [];
  const kept = memory({ runs: () => runs });
  const page = await open(chrome, {
    hash: "#next", width, height: 720,
    before: async page => {
      await kept.before(page);
      if (places.length) await page.addInitScript(() => {
        function firstProject() {
          const shown = el => el?.checkVisibility({ visibilityProperty: true, opacityProperty: true });
          if (![...document.querySelectorAll(".w-card[data-id=green], .w-place[data-id=green]")].some(shown)) {
            return requestAnimationFrame(firstProject);
          }
          const label = document.querySelector(".w-rail [data-testid=sample-day]");
          window.firstProject = shown(label) ? label.innerText : "";
        }
        requestAnimationFrame(firstProject);
      });
      page.on("request", request => {
        if (request.url().endsWith("/api/stream")) streams.push(request.postDataJSON());
      });
      await page.route("**/api/world", route => route.fulfill({
        json: { view, places, sample: sample ? { away: null } : null },
      }));
      await page.route("**/api/world/view", route => {
        view = route.request().postDataJSON();
        return route.fulfill({ status: 204 });
      });
      await page.route("**/api/live/repository", route => route.fulfill({
        status: 404, json: { message: "This folder has no Git repository." },
      }));
      // Only this window has a sample day. The ordinary service has no pull requests for it.
      await page.route("**/api/live/pulls", route => route.fulfill({ json: {
        project_id: project, version: 1, line: "", looking: false, places: { taken: 0 },
        merges: [], mine: [], to_review: [], left_out: 0,
      } }));
      await page.route("**/api/live/search", route => route.fulfill({
        json: { matches: [], cursor: null, partial: false },
      }));
    },
  });
  const refresh = async next => {
    sample = next;
    const reply = page.waitForResponse("**/api/world");
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await reply;
    await mark(page).waitFor({ state: next ? "visible" : "detached" });
  };
  await ready(page);
  await still(page);
  return { page, streams, refresh, appear: kept.appear };
}

async function firstFrame(page, sample) {
  await page.waitForFunction(() => typeof window.firstProject === "string");
  assert.equal(await page.evaluate(() => window.firstProject),
    sample ? "Sample day\nClose this window to leave." : "");
}

test("The first project frame and the restored project say Sample day, even without agents", async () => {
  const { page, streams, refresh } = await windowFor();
  await firstFrame(page, true);
  assert(streams.some(sub => sub.world && sub.runs));
  assert.equal(await page.getByText("Leave samples").count(), 0);
  assert.equal(await newAgent(page).count(), 0);
  assert(await page.getByRole("button", { name: "Open project" }).isVisible());
  assert.equal(await page.getByTestId("flag").getAttribute("data-count"), "1");
  await page.keyboard.press("F8");
  await page.locator('[data-testid="need"][data-id="order"] button:focus').waitFor();
  await still(page);
  assert.equal((await where(page)).inside, place.id);
  assert(await mark(page).isVisible());
  assert(await page.locator(".w-line").filter({ hasText: place.standing.line }).isVisible());
  assert.equal(await comparison(page).count(), 0);
  await noted(page);
  await page.reload();
  await ready(page);
  await still(page);
  await firstFrame(page, true);
  assert(await page.locator(".w[data-near]").count());
  assert.equal(await comparison(page).count(), 0);
  await refresh(false);
  assert(await comparison(page).isVisible());
  await refresh(true);
  assert.equal(await comparison(page).count(), 0);
  await done(page);
});

test("A streamed agent belongs to its project by ID and does not decide the day", async () => {
  const run = agent(place, "Seed", "working", "Checking the order.");
  run.by = { agent: "sample" };
  run.project = "Earlier name";
  const { page, refresh, appear } = await windowFor({ runs: [run] });
  await page.getByRole("button", { name: "Open project" }).click();
  const orchard = page.locator('[data-testid="place"][data-id="green"]');
  await orchard.getByRole("button", { name: "See the agents" }).click();
  const seed = page.getByTestId("agent-tree").locator('[data-message-run="run-Seed"]');
  await seed.getByText("2 files changed").waitFor();
  assert(await mark(page).isVisible());
  // The window must decode the next run on the shared stream too.
  await appear(page, [{ ...run, changed: 3 }]);
  await seed.getByText("3 files changed").waitFor();
  await refresh(false);
  assert(await seed.isVisible());
  assert.equal(await mark(page).count(), 0);
  await done(page);
});

for (const key of ["Ctrl Z", "Alt Z", "Ctrl Z in History"]) {
  test(`${key} checks the agent order once after a sample message receipt closes`, async () => {
    const run = agent(place, "Seed", "working", "Checking the order.");
    run.by = { agent: "sample" };
    const { page } = await windowFor({ runs: [run] });
    const text = "Keep the old order.";
    const message = { message_id: "order", from: null, at_ms: Date.now(), text, state: { is: "queued" } };
    const to = { are: "runs", runs: [run.run_id] };
    const withdrawn = [];
    let checks = 0;
    await page.route("**/api/history/next", route => {
      checks++;
      return route.fulfill({ contentType: "application/json", body: "null" });
    });
    await page.route("**/api/glance", route => route.fulfill({ json: {
      seq: route.request().postDataJSON().seq, hits: [], suggestions: [], took_us: 0,
      offers: [offer("Tell Seed", { do: "say_to_runs", to, text })],
    } }));
    await page.route("**/api/run/say", route => route.fulfill({ json: {
      message_id: message.message_id, runs: [{ ...run, messages: [message] }], missed: [],
    } }));
    await page.route("**/api/run/unsay", route => {
      withdrawn.push(route.request().postDataJSON().message_id);
      return route.fulfill({ json: { message_id: message.message_id, runs: [run], missed: [] } });
    });
    await page.keyboard.press("Control+k");
    await page.getByTestId("ask").fill("Tell Seed to keep the old order");
    await entries(page).filter({ hasText: "Tell Seed" }).waitFor();
    await page.keyboard.press("Enter");
    await page.getByTestId("agent-message").locator("button.primary").click();
    const receipt = page.getByTestId("agent-receipt");
    await receipt.getByRole("button", { name: "Close" }).click();
    await receipt.waitFor({ state: "hidden" });
    if (key === "Ctrl Z in History") {
      // An empty History list focuses the rows instead of its editable filter.
      // Leave the separate /api/history/next ordering check intact.
      await page.route(url => url.pathname === "/api/history" && url.searchParams.has("without_undos"),
        route => route.fulfill({ json: { entries: [], next: null, complete_after_ms: null } }));
      await page.keyboard.press("Control+h");
      await page.locator("#changes-lines:focus").waitFor();
    }
    await still(page);
    checks = 0;
    await page.keyboard.press(key === "Alt Z" ? "Alt+z" : "Control+z");
    await receipt.waitFor();
    assert.deepEqual(withdrawn, [message.message_id]);
    assert.equal(checks, 1);
    await done(page);
  });
}

test("Refresh filters the open field and late replies without losing the selection", async () => {
  const { page, refresh } = await windowFor({ sample: false });
  await firstFrame(page, false);
  assert(await newAgent(page).isVisible());
  const held = Promise.withResolvers();
  const attempts = [];
  page.on("request", request => {
    if (/\/api\/(ask|run\/|item\/)/.test(request.url())) attempts.push(new URL(request.url()).pathname);
  });
  await page.route("**/api/glance", async route => {
    const { query, seq } = route.request().postDataJSON();
    if (query === "later") await held.promise;
    const offers = [start, offer("Unrelated message", { do: "show_item", id: "mail" })];
    await route.fulfill({ json: { seq, offers, hits: [], suggestions: [], took_us: 0 } });
  });
  const field = page.getByTestId("ask");
  await page.keyboard.press("Control+k");
  await field.fill("update the index");
  await entries(page).filter({ hasText: start.label }).waitFor();
  await field.evaluate(input => input.setSelectionRange(2, 8));
  await refresh(true);
  assert.equal(await newAgent(page).count(), 0);
  assert.deepEqual(await entries(page).allTextContents(), [refused]);
  assert.equal(await field.inputValue(), "update the index");
  const { focus, caret, end } = await where(page);
  assert.deepEqual([focus, caret, end], ["ask", 2, 8]);
  await refresh(false);
  assert(await newAgent(page).isVisible());
  assert.equal(await entries(page).first().innerText(), start.label);
  const pending = page.waitForRequest("**/api/glance");
  try {
    await field.fill("later");
    await pending;
    await refresh(true);
    await page.keyboard.press("Enter");
  } finally {
    held.resolve();
  }
  await page.getByTestId("said").filter({ hasText: refused }).waitFor();
  assert.deepEqual(attempts, []);
  assert.equal(await field.inputValue(), "later");
  await done(page);
});

test("The day explains unavailable service actions and keeps reviews and messages", async () => {
  const { page } = await windowFor();
  const files = "The sample day has no project files.";
  const versions = "Earlier versions aren’t available in the sample day.";
  const connections = "Connections are off in the sample day.";
  const provider = value => ({ setting: "provider", value });
  const blocked = [
    [start.deed, refused],
    [{ do: "ask_project", project, question: "How does it work?" }, files],
    [{ do: "open_file", project, path: "README.md" }, files],
    [{ do: "find", project, words: "branch" }, files],
    [{ do: "compare", project }, files],
    [{ do: "open_server", port: 4173 }, "You can’t open a local server in the sample day."],
    [{ do: "show_versions", project }, versions],
    [{ do: "go_back", project, to: "then", scope: "files", seen: "now" }, versions],
    [{ do: "keep_version", project }, versions],
    [{ do: "connect", provider: "gpt" }, connections],
    [{ do: "disconnect", provider: "gpt" }, connections],
    [{ do: "show_settings", about: "provider" }, connections],
    [{ do: "set", was: provider(null), to: provider("gpt") }, connections],
    [{ do: "set", was: provider("gpt"), to: provider(null) }, connections],
  ];
  const review = offer("Review the result", { do: "review_run", run: "pear" });
  const message = offer("Tell the team", { do: "say_to_runs", to: { are: "everyone" }, text: "Thank you" });
  const attempts = [];
  await page.route(/\/api\/(providers\/|settings?$|live\/checkpoints)/, route => {
    attempts.push(new URL(route.request().url()).pathname);
    return route.abort();
  });
  let offers;
  await page.route("**/api/glance", route => route.fulfill({
    json: { seq: route.request().postDataJSON().seq, offers, hits: [], suggestions: [], took_us: 0 },
  }));
  await page.keyboard.press("Control+k");
  const field = page.getByTestId("ask");
  for (const [at, [deed, reason]] of blocked.entries()) {
    offers = [offer("Unavailable", deed), offer("Unrelated message", { do: "show_item", id: "mail" })];
    await field.fill(`request number ${at}`);
    await entries(page).filter({ hasText: reason }).waitFor();
    assert.deepEqual(await entries(page).allTextContents(), [reason], deed.do);
    await page.keyboard.press("Enter");
    await page.getByTestId("said").filter({ hasText: reason }).waitFor();
    assert.equal(await field.inputValue(), `request number ${at}`);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+k");
  }
  offers = [review, start, message];
  await field.fill("review and tell");
  await entries(page).filter({ hasText: message.label }).waitFor();
  assert.deepEqual((await entries(page).allTextContents()).slice(0, 2), [review.label, message.label]);
  assert.deepEqual(attempts, []);
  await done(page);
});

test("Keys follow the service day while the page is open", async () => {
  const { page, refresh } = await windowFor();
  await page.keyboard.press("F1");
  const keys = page.locator("dl.w-keys");
  await keys.waitFor();
  const hidden = /Find a file|Find in files|Have an agent do something|Leave a terminal/;
  assert.doesNotMatch(await keys.innerText(), hidden);
  assert.match(await keys.innerText(), /Go through what needs you/);
  await refresh(false);
  assert.match(await keys.innerText(), /Find a file/);
  assert.match(await keys.innerText(), /Have an agent do something/);
  await done(page);
});

test("An empty sample day does not invite a first connection", async () => {
  const { page, refresh } = await windowFor({ places: [] });
  assert(await mark(page).isVisible());
  const start = page.getByRole("button", { name: "Try the sample projects" });
  assert.equal(await start.count(), 0);
  await refresh(false);
  assert(await start.isVisible());
  await done(page);
});

test("Only an ordinary empty project explains that its folder is closed", async () => {
  // Leave the project empty, as it is before its first agent update.
  const empty = { ...place, project: null, standing: { ...place.standing, line: "", needs: [] } };
  const { page, refresh } = await windowFor({ places: [empty] });
  await page.keyboard.press("1");
  const ground = page.getByTestId("place").filter({ hasText: place.name });
  await ground.waitFor();
  await still(page);
  assert.equal(await ground.getByTestId("thing").count(), 0);
  const notice = ground.getByText("Its folder isn't open in this window");
  assert.equal(await notice.count(), 0);
  await refresh(false);
  assert(await notice.isVisible());
  await refresh(true);
  assert.equal(await notice.count(), 0);
  await done(page);
});

test("The static fixture keeps its own way out", async () => {
  const page = await open(chrome, { hash: "#next/fixture" });
  await ready(page);
  assert.equal(await mark(page).count(), 0);
  assert(await page.getByText("Sample projects", { exact: true }).isVisible());
  assert.equal(await page.getByRole("link", { name: "Leave samples" }).getAttribute("href"), "#next");
  await done(page);
});

async function wholeQuestion(page) {
  await still(page);
  const need = page.locator('[data-testid="need"][data-id="order"]');
  const box = await need.evaluate(node => {
    const { left, right, top, bottom } = node.getBoundingClientRect();
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    const margin = parseFloat(node.closest(".w").style.getPropertyValue("--beside"));
    return { left, right: sky.right - right, top: top - sky.top, bottom: sky.bottom - bottom, margin };
  });
  assert(box.left >= box.margin - 1 && box.right >= box.margin - 1, JSON.stringify(box));
  assert(box.top >= 0 && box.bottom >= 0, JSON.stringify(box));
  await need.getByRole("button", { name: "Show keys" }).click({ trial: true });
}

for (const width of [720, 840, 1024, 1280]) {
  test(`The whole question fits on entry and F8 at ${width} pixels`, async () => {
    const { page } = await windowFor({ width });
    await page.keyboard.press("1");
    await page.getByTestId("need").waitFor();
    await wholeQuestion(page);
    await page.keyboard.press("0");
    await page.locator(".w:not([data-near])").waitFor();
    await page.keyboard.press("F8");
    await page.locator('[data-testid="need"] button:focus').waitFor();
    await wholeQuestion(page);
    await page.getByTestId("need").getByRole("button", { name: "Show keys" }).click();
    await page.locator("dl.w-keys").waitFor();
    await done(page);
  });
}

test("A focused question in an ordinary project fits as the window shrinks and grows", async () => {
  const { page } = await windowFor({ sample: false });
  await page.keyboard.press("F8");
  await page.locator('[data-testid="need"] button:focus').waitFor();
  for (const width of [1280, 1024, 840, 720, 840, 1024, 1280]) {
    await page.setViewportSize({ width, height: 720 });
    await wholeQuestion(page);
    assert(await page.locator('[data-testid="need"] button:focus').count());
  }
  await done(page);
});

// Run against a disposable service started with AKASH_SAMPLE_DAY=15:20.
if (process.env.AKASH_SAMPLE_DAY === "15:20") {
  const order = ["larch", "madder", "pull-1169", "pull-31", "pull-1183"];
  for (const size of [15, 22]) {
    test(`F8 visits all five needs in both directions and returns to a draft at size ${size}`, async () => {
      const actions = [];
      const page = await open(chrome, {
        hash: "#next", width: 1280, height: 720,
        before: async page => {
          await first(page);
          await page.route("**/api/boot?*", async route => {
            const response = await route.fetch();
            const boot = await response.json();
            boot.settings.text_size = size;
            await route.fulfill({ response, json: boot });
          });
          await page.route(/\/api\/(run\/answer|live\/pulls\/do)$/, route => {
            actions.push(new URL(route.request().url()).pathname);
            return route.abort();
          });
        },
      });
      await ready(page);
      await page.locator('[data-testid="flag"][data-count="5"]').waitFor();
      await still(page);
      const input = page.getByTestId("ask");
      const draft = "The next question";
      for (const key of ["F8", "Shift+F8"]) {
        await page.keyboard.press("Control+k");
        await input.fill(draft);
        await input.evaluate(node => node.setSelectionRange(4, 8, "backward"));
        const stops = key === "F8" ? order : order.toReversed();
        for (const stop of [...stops, stops[0]]) {
          await page.keyboard.press(key);
          await still(page);
          const current = await page.evaluate(() => {
            const focus = document.activeElement;
            const run = focus.closest("[data-message-run]");
            if (run) return run.dataset.messageRun;
            if (focus.getAttribute("aria-current") === "true") return focus.dataset.field;
            return null;
          });
          assert.equal(current, stop, `${key} should focus ${stop}`);
          assert.equal(await page.getByTestId("flag").getAttribute("data-count"), "5");
        }
        await page.keyboard.press("Escape");
        await still(page);
        assert.deepEqual(await input.evaluate(node => [
          node === document.activeElement, node.value, node.selectionStart, node.selectionEnd, node.selectionDirection,
        ]), [true, draft, 4, 8, "backward"]);
        await page.keyboard.press("Escape");
      }
      assert.deepEqual(actions, []);
      await done(page);
    });
  }

  test("Tinwave questions stay within the margins while reading review 1183", async () => {
    const page = await open(chrome, { hash: "#next", width: 720, height: 900, before: first });
    await ready(page);
    await page.locator('[data-testid="flag"][data-count="5"]').waitFor();
    await still(page);
    const start = await where(page);
    const row = page.locator('[data-field="pull-1183"][aria-current="true"]:focus');
    const back = page.locator('[data-field="pull-back"]');
    const questions = page.locator('[data-id="tinwave"] .w-need');
    const fits = async () => {
      await still(page);
      const bounds = await questions.evaluateAll(nodes => {
        const margin = parseFloat(document.querySelector(".w").style.getPropertyValue("--beside"));
        return nodes.flatMap(node => [node, ...node.querySelectorAll("button")]).map(el => {
          const { left, right } = el.getBoundingClientRect();
          return [left - margin, innerWidth - right - margin];
        });
      });
      assert(bounds.length >= 4 && bounds.flat().every(gap => gap >= -1), JSON.stringify(bounds));
    };
    await page.keyboard.press("Shift+F8");
    await row.waitFor();
    await fits();
    await page.keyboard.press("Enter");
    await page.locator('[data-field="pull-back"]:focus').waitFor();
    await page.locator('.w-work-one[aria-label="Pull request 1183"]').waitFor();
    await fits();
    for (const width of [840, 1024, 1280, 840, 720]) {
      await page.setViewportSize({ width, height: 900 });
      await fits();
    }
    await back.click();
    await row.waitFor();
    await fits();
    await page.keyboard.press("Escape");
    await still(page);
    assert.equal((await where(page)).view, start.view);
    await done(page);
  });

  test("Picture digits still inspect the current choice when focus falls back to the page", async () => {
    const page = await open(chrome, { hash: "#next", width: 1280, height: 720, before: first });
    await ready(page);
    await page.locator('[data-testid="flag"][data-count="5"]').waitFor();
    await page.keyboard.press("F8");
    const record = page.getByTestId("agent-record");
    await record.waitFor();
    await still(page);
    for (const digit of [2, 1]) {
      const preview = record.locator(`[data-inspect="${digit - 1}"]`);
      await preview.waitFor();
      const label = await preview.getAttribute("aria-label");
      await page.evaluate(() => document.activeElement.blur());
      assert(await page.evaluate(() => document.activeElement === document.body));
      await page.keyboard.press(String(digit));
      const dialog = page.getByRole("dialog");
      await dialog.waitFor();
      assert.equal(await dialog.locator("h2").innerText(), label.slice(`Inspect ${digit}, `.length));
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "hidden" });
      assert(await preview.evaluate(el => document.activeElement === el));
    }
    assert.equal(await page.getByTestId("flag").getAttribute("data-count"), "5");
    await page.keyboard.press("Escape");
    await still(page);
    await page.keyboard.press("2");
    await still(page);
    assert.equal((await where(page)).inside, "jam-labels");
    await done(page);
  });

  test("Undo takes the later text change, then Larch’s answer, then the earlier text change", async () => {
    const page = await open(chrome, { hash: "#next", width: 1280, height: 720, before: first });
    await ready(page);
    const flag = page.getByTestId("flag");
    const count = n => page.locator(`[data-testid="flag"][data-count="${n}"]`).waitFor();
    const undo = page.getByTestId("said").getByRole("button", { name: /Undo/ });
    const font = size => page.waitForFunction(n =>
      document.querySelector(".w").style.getPropertyValue("--w-size") === String(n), size);
    const size = async n => {
      await page.keyboard.press("Control+,");
      const row = page.locator('[data-setting="text_size"]');
      await row.click();
      await row.locator('[role="spinbutton"]:focus').waitFor();
      const saved = page.waitForResponse("**/api/setting");
      await page.keyboard.type(String(n));
      const change = await (await saved).json();
      await font(n);
      await undo.waitFor();
      await page.keyboard.press("Escape");
      await still(page);
      return change.seq;
    };
    const taken = [];
    page.on("request", request => {
      const path = new URL(request.url()).pathname;
      if (path.endsWith("/undo") && request.method() === "POST") taken.push(path);
    });
    await count(5);
    await font(15);
    const firstChange = await size(22);
    await page.keyboard.press("F8");
    await page.getByTestId("agent-record").locator('[data-run="larch"][data-choice="1"]').click();
    await count(4);
    await undo.waitFor();
    const secondChange = await size(21);
    assert.notEqual(firstChange, secondChange);
    await page.keyboard.press("Control+z");
    await font(22);
    await undo.waitFor();
    assert.equal(await flag.getAttribute("data-count"), "4");
    assert.deepEqual(taken, [`/api/history/${secondChange}/undo`]);
    await page.keyboard.press("Control+z");
    await count(5);
    await font(22);
    assert.deepEqual(taken, [`/api/history/${secondChange}/undo`, "/api/run/answer/undo"]);
    await page.keyboard.press("Control+z");
    await font(15);
    assert.equal(taken[2], `/api/history/${firstChange}/undo`);
    await done(page);
  });
}
