// The projects, files and search replies belong to this window alone.
import assert from "node:assert/strict";
import test from "node:test";
import { browser, clean, open, ready, still, where } from "./window.mjs";

const place = (name, project, hint = null) => ({
  id: project ?? "closed", project, name, hint, spot: null,
  standing: { line: "", since_ms: null, pace: "quiet", needs: [] },
});
const places = [
  place("foldmouth", "fold"), place("Paper Boats", "boats"), place("Island", null),
  place("Pier", "east", "east"), place("Pier", "west", "west"),
];

test("Find where an identifier is defined keeps its project through Enter and Esc", async t => {
  const chrome = await browser();
  t.after(() => chrome.close());
  const sent = [], read = [], asked = [];
  const held = Promise.withResolvers();
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await page.route("**/api/world", route => route.fulfill({ json: { places, view: null } }));
      await page.route("**/api/world/**", route => route.fulfill({ status: 204 }));
      await page.route("**/api/live/repository", route => route.fulfill({
        status: 404, json: { message: "This folder has no Git repository." },
      }));
      await page.route("**/api/live/search", async route => {
        const { project_id, query } = route.request().postDataJSON();
        if (project_id === "boats") await held.promise;
        const matches = ["shore_light", "HarborBell"].includes(query) ? [{
          kind: "text", path: `${project_id}.rs`, line: 1, column: 1, length: query.length,
          snippet: `${query}();`, highlight: { start: 0, end: query.length },
        }] : [];
        await route.fulfill({ json: { matches, cursor: null, partial: false } });
      });
      await page.route("**/api/live/read", route => {
        const { project_id, path } = route.request().postDataJSON();
        read.push([project_id, path]);
        return route.fulfill({ json: { text: "shore_light();\n", revision: "" } });
      });
      page.on("request", request => {
        if (request.url().endsWith("/api/live/search")) {
          const { project_id, kind, query } = request.postDataJSON();
          sent.push([project_id, kind, query]);
        }
        if (request.url().endsWith("/api/ask")) asked.push(request.postDataJSON().ask);
      });
    },
  });
  await ready(page);
  await page.keyboard.press("1");
  await still(page);
  const before = await where(page);
  const field = page.getByTestId("ask");
  const status = page.locator(".w-found [role=status]");
  const chosen = page.getByRole("option", { selected: true }).locator("strong");
  const query = "Find where shore_light is defined in Paper Boats";
  await page.keyboard.press("Control+k");
  const first = page.waitForRequest("**/api/live/search");
  await field.fill("Find where shore_light is defined in foldmouth");
  await first;
  assert.deepEqual(sent, [["fold", "text", "shore_light"]]);
  await chosen.filter({ hasText: "fold.rs:1:1" }).waitFor();
  assert.equal(await status.innerText(), "In foldmouth");

  // The same identifier has a hit here too. The first project's hit must be gone.
  const pending = page.waitForRequest("**/api/live/search");
  try {
    await field.fill(query);
    await pending;
    await page.keyboard.press("Enter");
    await still(page);
    assert.equal(await status.innerText(), "Looking in Paper Boats");
    assert.equal(await page.getByRole("option").count(), 0);
    assert.deepEqual(sent.at(-1), ["boats", "text", "shore_light"]);
    assert.deepEqual(read, []);
  } finally {
    held.resolve();
  }
  await page.locator(".w-work-lines:focus:not([aria-busy])").waitFor();
  await still(page);
  assert.deepEqual(read, [["boats", "boats.rs"]]);
  assert.equal(await page.evaluate(() => getSelection().toString()), "shore_light");
  await page.keyboard.press("Escape");
  await chosen.filter({ hasText: "boats.rs:1:1" }).waitFor();
  assert.equal(await field.inputValue(), query);
  assert.equal(await status.innerText(), "In Paper Boats");
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await where(page), before);

  await page.keyboard.press("Control+k");
  const glance = page.waitForRequest("**/api/glance");
  await field.fill("Find where HarborBell is defined in Pier in east");
  await chosen.filter({ hasText: "east.rs:1:1" }).waitFor();
  assert.deepEqual(sent.at(-1), ["east", "text", "HarborBell"]);
  assert.equal((await glance).postDataJSON().query, "HarborBell");
  const count = sent.length;
  for (const [name, message] of [
    ["Boats", "No project named Boats is open."],
    ["Island", "Island isn't open in this window."],
    ["Pier", "More than one project is named Pier."],
    ["", "Name the project to search."],
  ]) {
    await field.fill(`Find where HarborBell is defined in ${name}`);
    await page.keyboard.press("Enter");
    await still(page);
    assert.equal(await status.innerText(), message);
    assert.equal(await page.getByRole("option").count(), 0);
    assert.equal(await page.getByRole("button", { name: "Look in your mail, notes and plans" }).count(), 0);
    assert.equal((await where(page)).focus, "ask");
    assert.equal(sent.length, count);
  }
  assert.deepEqual(asked, []);
  clean(page);
});
