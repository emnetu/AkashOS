// Project searches in the asking field. Needs a service with a project and the sample mail.
// Only the project's two files are invented here. The usual suggestions come from the service.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { memory } from "./memory.mjs";
import { browser, clean, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const field = page => page.getByTestId("ask");
const chosen = page => page.getByRole("option", { selected: true }).locator("strong");
const elsewhere = page => page.getByRole("button", { name: "Look in your mail, notes and plans" });
const editor = page => page.locator(".w-work-lines:focus:not([aria-busy])");
const status = page => page.locator(".w-found [role=status]");

async function opened(page) {
  await editor(page).waitFor();
  await still(page);
}

async function project() {
  const files = {
    "README.md": ["Keep the paper flat.", "Keep the paper folded until dry."],
    "paper.md": [
      ...Array.from({ length: 10 }, (_, i) => `Keep paper number ${i + 1} in a separate rack.`),
      ...Array(90).fill("Unsorted."),
    ],
  };
  const kept = memory({ change(place) { place.name = "foldmouth"; } });
  const page = await open(chrome, { hash: "#next", before: kept.before });
  await ready(page);
  await page.keyboard.press("1");
  await still(page);
  await page.route("**/api/live/read", route => {
    const { path } = route.request().postDataJSON();
    return route.fulfill({ json: { text: files[path].join("\n"), revision: "" } });
  });
  await page.route("**/api/live/search", route => {
    const { kind, query, project_id } = route.request().postDataJSON();
    assert.equal(project_id, kept.place.project);
    const matches = [];
    for (const [path, lines] of Object.entries(files)) {
      if (kind === "name" && path === query) {
        matches.push({ kind, path, private: false, positions: [], score: 100 });
      }
      if (kind !== "text") continue;
      for (const [at, snippet] of lines.entries()) {
        const start = snippet.toLowerCase().indexOf(query.toLowerCase());
        if (start < 0) continue;
        matches.push({ kind, path, line: at + 1, column: start + 1, length: query.length,
          snippet, highlight: { start, end: start + query.length } });
      }
    }
    return route.fulfill({ json: { matches, cursor: null, partial: query === "folded" } });
  });
  return { page, files };
}

async function type(page, words, key = "Control+k") {
  await page.keyboard.press(key);
  await page.keyboard.type(words);
}

// The last letter has reached this route. Release it only after the next action.
async function hold(page, path, query) {
  const url = `**/api/${path}`;
  const waiting = page.waitForRequest(request =>
    new URL(request.url()).pathname === `/api/${path}` && request.postDataJSON().query === query
  );
  const release = Promise.withResolvers();
  await page.route(url, async route => {
    if (route.request().postDataJSON().query === query) await release.promise;
    await route.fallback();
  });
  return { waiting, release: release.resolve };
}

for (const [words, key] of [["find parcel"], ["file parcel"], ["parcel", "Control+p"]]) {
  test(`${key ? "Ctrl P" : "Ctrl K"} ${words} cannot open mail, even with Enter already waiting`, async () => {
    const { page } = await project();
    // The desk may already have kept answers.
    const things = () => page.getByTestId("thing").evaluateAll(all => all.map(thing => thing.dataset.id));
    const before = await things();
    const search = await hold(page, "live/search", "parcel");
    const glance = await hold(page, "glance", "parcel");
    try {
      await type(page, words, key);
      await search.waiting;
      await page.keyboard.press("Enter");
      search.release();
      await page.getByText("Nothing in foldmouth.", { exact: true }).waitFor();
      assert.equal(await elsewhere(page).count(), 0);
      await glance.waiting;
      glance.release();
      await elsewhere(page).waitFor();
      await page.keyboard.press("Enter");
      await still(page);
      assert.equal(await page.getByRole("option").count(), 0);
      assert.deepEqual(await things(), before);
      assert.equal((await where(page)).focus, "ask");
      assert.equal(await field(page).inputValue(), key ? "file parcel" : words);
      await elsewhere(page).click();
      assert.equal(await field(page).inputValue(), "parcel");
      await page.getByRole("option").filter({ hasText: "Your parcel has left the mill" }).waitFor();
      clean(page);
    } finally {
      search.release();
      glance.release();
    }
    await page.context().close();
  });
}

test("Ctrl P README.md Enter opens the project file before a late glance", async () => {
  const { page } = await project();
  const search = await hold(page, "live/search", "README.md");
  const glance = await hold(page, "glance", "README.md");
  try {
    await type(page, "README.md", "Control+p");
    await Promise.all([search.waiting, glance.waiting]);
    await page.keyboard.press("Enter");
    search.release();
    await opened(page);
    assert.equal(await editor(page).getAttribute("aria-label"), "README.md");
    assert.match(await editor(page).textContent(), /Keep the paper flat/);
  } finally {
    search.release();
    glance.release();
  }
  await still(page);
  assert.equal(await editor(page).count(), 1);
  clean(page);
  await page.context().close();
});

for (const query of ["parcel", "README.md"]) {
  test(`Enter waits for the project when suggestions arrive first for ${query}`, async () => {
    const { page } = await project();
    const file = query === "README.md";
    const words = file ? query : `find ${query}`;
    const other = () => page.locator(".w-keys, .w-answer-body").count();
    const before = await other();
    // Keep the service's mail, and offer an action that would be unmistakable if taken.
    await page.route("**/api/glance", async route => {
      if (route.request().postDataJSON().query !== query) return route.fallback();
      const response = await route.fetch();
      const json = await response.json();
      json.offers = [{ label: "Help with keys", effect: "What every key does", way_back: true, deed: { do: "help" } }];
      await route.fulfill({ response, json });
    });
    const search = await hold(page, "live/search", query);
    const glance = await hold(page, "glance", query);
    try {
      await type(page, words, file ? "Control+p" : "Control+k");
      const [, request] = await Promise.all([search.waiting, glance.waiting]);
      await page.keyboard.press("Enter");
      glance.release();
      const reply = await (await request.response()).json();
      assert.equal(reply.offers[0].deed.do, "help");
      if (!file) assert.ok(reply.hits.some(hit => hit.score > 0 && hit.item.title.includes("parcel")));
      await still(page);
      assert.equal(await page.getByRole("option").count(), 0);
      assert.equal(await elsewhere(page).count(), 0);
      assert.equal(await other(), before);
      assert.equal(await page.locator(".w-work-lines").count(), 0);
      assert.equal((await where(page)).focus, "ask");
      assert.equal(await field(page).inputValue(), file ? "file README.md" : words);
      search.release();
      if (file) {
        await opened(page);
        assert.equal(await editor(page).getAttribute("aria-label"), "README.md");
      } else {
        await page.getByText("Nothing in foldmouth.", { exact: true }).waitFor();
        await elsewhere(page).waitFor();
        await still(page);
        assert.equal((await where(page)).focus, "ask");
        assert.equal(await field(page).inputValue(), words);
      }
      assert.equal(await other(), before);
      clean(page);
    } finally {
      search.release();
      glance.release();
    }
    await page.context().close();
  });
}

test("An empty glance offers no way out and a cancelled search never opens a late result", async () => {
  const { page } = await project();
  await page.route("**/api/glance", route => route.fulfill({ json: {
    seq: route.request().postDataJSON().seq, offers: [], headline: null, detail: null,
    hits: [], suggestions: [], took_us: 0,
  } }));
  await type(page, "file kettle");
  await page.getByText("Nothing in foldmouth.", { exact: true }).waitFor();
  await page.keyboard.press("Enter");
  await still(page);
  assert.equal(await elsewhere(page).count(), 0);
  assert.equal(await field(page).inputValue(), "file kettle");
  const search = await hold(page, "live/search", "README.md");
  try {
    await field(page).fill("file README.md");
    await search.waiting;
    await page.keyboard.press("Enter");
    await page.keyboard.press("Escape");
  } finally {
    search.release();
  }
  await still(page);
  assert.equal(await page.locator(".w-work-lines").count(), 0);
  assert.equal(await field(page).inputValue(), "");
  clean(page);
  await page.context().close();
});

test("Find shows the project, keeps partial results and selects a line even when Help matches", async () => {
  const { page } = await project();
  await page.keyboard.press("Control+Shift+f");
  assert.equal(await status(page).innerText(), "Type what to find in foldmouth.");
  await page.keyboard.type("folded");
  await chosen(page).filter({ hasText: "README.md:2" }).waitFor();
  assert.equal(await status(page).innerText(), "In foldmouth. There may be more.");
  await field(page).fill("find ke");
  await page.getByText("1-5 of 12").waitFor();
  assert.equal(await status(page).innerText(), "In foldmouth");
  assert.equal(await chosen(page).innerText(), "README.md:1:1");
  assert.equal(await page.locator(".w-entry-file span").count(), 0);
  await page.keyboard.press("Enter");
  await opened(page);
  assert.equal(await page.evaluate(() => getSelection().toString()), "Ke");
  clean(page);
  await page.context().close();
});

test("Esc remembers the path and line after inspection, but keeps an edit in the project", async () => {
  const { page, files } = await project();
  const before = await where(page);
  await type(page, "find paper");
  await page.getByText("1-5 of 12").waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.equal(await chosen(page).innerText(), "paper.md:1:6");
  await page.keyboard.press("Enter");
  await opened(page);
  assert.equal(await page.evaluate(() => getSelection().toString()), "paper");
  await page.keyboard.press("Shift+ArrowRight");
  assert.notEqual(await page.evaluate(() => getSelection().toString()), "paper");
  const scrolled = await editor(page).evaluate(file => {
    file.scrollTop = 240;
    return file.scrollTop;
  });
  assert.ok(scrolled > 0);
  // A different file loses a match. The same line is no longer third.
  files["README.md"].shift();
  await page.keyboard.press("Escape");
  await page.getByText("1-5 of 11").waitFor();
  await still(page);
  assert.equal(await field(page).inputValue(), "find paper");
  assert.equal(await chosen(page).innerText(), "paper.md:1:6");
  assert.equal((await where(page)).focus, "ask");
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/restored-search.png` });
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await where(page), before);

  await type(page, "find paper");
  await page.getByText("1-5 of 11").waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await opened(page);
  await page.keyboard.type("linen");
  assert.match(await editor(page).textContent(), /Keep linen number 1/);
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await where(page), before);
  await type(page, "find linen");
  await chosen(page).filter({ hasText: "paper.md:1:6" }).waitFor();
  await page.keyboard.press("Enter");
  await opened(page);
  assert.equal(await page.evaluate(() => getSelection().toString()), "linen");
  clean(page);
  await page.context().close();
});

test("Typing past a pending search never asks it as a question, and an ordinary question still works", async () => {
  const { page } = await project();
  const search = await hold(page, "live/search", "parcel");
  const requests = [];
  page.on("request", request => {
    if (request.url().endsWith("/api/ask")) requests.push(request.postDataJSON().ask);
  });
  try {
    await type(page, "find parcel");
    await search.waiting;
    await page.keyboard.press("Enter");
    await page.keyboard.type("s");
  } finally {
    search.release();
  }
  await page.getByText("Nothing in foldmouth.", { exact: true }).waitFor();
  assert.equal(await field(page).inputValue(), "find parcels");
  assert.deepEqual(requests, []);
  await field(page).fill("show my mail");
  await page.keyboard.press("Enter");
  await page.locator(".w-answer-body").waitFor();
  assert.deepEqual(requests, [{ type: "request", request: "show my mail" }]);
  clean(page);
  await page.context().close();
});
