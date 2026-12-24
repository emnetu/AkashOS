// What was asked stays where it was written: in the field, for as long as somebody is at its
// answer. Whatever they write next comes first. Needs a service with the sample's mail and
// a project, called lighthouse unless AKASH_PROJECT is its folder.
//
//   node --test e2e/world/asked.test.mjs
import assert from "node:assert/strict";
import { basename } from "node:path";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const words = "show my mail";
const project = basename(process.env.AKASH_PROJECT ?? "lighthouse");
const card = (page, name) => page.getByTestId("place-card").filter({ hasText: name });

async function overview(options) {
  const page = await open(chrome, { hash: "#next", ...options });
  await ready(page);
  await page.keyboard.press("0");
  await still(page);
  return page;
}

/// From now on, notes after every frame where the words can be read, but for older answers,
/// and where the field stands.
function watch(page, words) {
  return page.evaluate(words => {
    const plain = text => text.replace(/\s+/g, " ").trim();
    const frames = (window.frames_seen = []);
    const older = new Set(document.querySelectorAll("[data-asked]"));
    const { port1, port2 } = new MessageChannel();
    const next = () => requestAnimationFrame(() => port2.postMessage(0));
    const readable = one => {
      const { x, y } = one.getBoundingClientRect();
      const shown = one.checkVisibility({ opacityProperty: true, visibilityProperty: true });
      return shown && x >= 0 && y >= 0 && x < innerWidth && y < innerHeight;
    };
    port1.onmessage = () => {
      const field = document.querySelector("[data-testid=ask]");
      const { x, y } = field.getBoundingClientRect();
      const seen = field.value === words ? [`${x} ${y}`] : [];
      // Whatever carries the words counts, so a copy under way would be found too. Only the
      // list above the field may offer them again.
      for (const one of document.querySelectorAll("body *")) {
        if (one.closest(".w-ask-more")) continue;
        const says = [...one.childNodes].some(node => node.nodeType === 3 && plain(node.data) === words);
        if (says && !older.has(one) && readable(one)) seen.push(one.matches("[data-asked]") ? "answer" : "copy");
      }
      frames.push(seen);
      if (window.frames_seen === frames) next();
    };
    next();
  }, words);
}

const seen = page => page.evaluate(() => {
  const frames = window.frames_seen;
  window.frames_seen = null;
  return frames;
});

/// Types a question, and gives every frame from `Enter` until the answer rests.
async function ask(page, words) {
  const answers = page.locator("[data-asked]");
  const before = await answers.count();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await watch(page, words);
  await page.waitForFunction(() => window.frames_seen.length > 1);
  await page.keyboard.press("Enter");
  await answers.nth(before).waitFor({ state: "attached" });
  await still(page);
  await page.waitForTimeout(300);
  return seen(page);
}

/// The words are there once in every frame, and always in the same spot.
function staysOnce(frames) {
  const told = new Set(frames.map(seen => seen.join(" and ") || "nowhere"));
  assert.equal(told.size, 1, [...told].join(", then "));
  assert.match([...told][0], /^[\d.]+ [\d.]+$/);
}

const field = page => page.getByTestId("ask");
/// The question as each answer says it, and only where it can be read there.
const said = page => page.locator("[data-asked]").evaluateAll(all => {
  const shown = one => one.checkVisibility({ visibilityProperty: true });
  return all.map(one => (shown(one) ? one.textContent.trim() : null));
});

for (const [width, height] of [[1280, 720], [1920, 1080], [3440, 1440]]) {
  test(`What was asked stays in the field while its answer opens, from everywhere: ${width} by ${height}`, async () => {
    const page = await overview({ width, height });
    staysOnce(await ask(page, words));
    staysOnce(await ask(page, words));
    await page.keyboard.press("0");
    await still(page);
    await card(page, project).first().locator("button").first().click();
    await page.locator('[data-testid="world"][data-near]').waitFor();
    await still(page);
    staysOnce(await ask(page, words));
    clean(page);
  });
}

test("Who writes on isn't kept waiting by what they asked, and Esc brings the question back", async () => {
  const page = await overview();
  await ask(page, words);
  assert.equal(await field(page).inputValue(), words);
  assert.deepEqual(await said(page), [null]);

  await page.keyboard.type("tasks");
  assert.equal(await field(page).inputValue(), "tasks");
  assert.deepEqual(await said(page), [words], "The answer says its question while the field has a new one");

  await page.keyboard.press("Escape");
  assert.equal(await field(page).inputValue(), words);
  assert.deepEqual(await said(page), [null]);
  clean(page);
});

test("The question can be changed where it stands", async () => {
  const page = await overview();
  await ask(page, words);
  const line = await field(page).boundingBox();
  await page.mouse.click(line.x + line.width - 4, line.y + line.height / 2);
  await page.keyboard.type(" from Kenji");
  assert.equal(await field(page).inputValue(), `${words} from Kenji`);
  await page.keyboard.press("Escape");
  assert.equal(await field(page).inputValue(), words);

  await page.keyboard.press("Control+k");
  await page.keyboard.type("tasks");
  assert.equal(await field(page).inputValue(), "tasks", "Ctrl K marks what stands there");
  clean(page);
});

test("Every answer brings its own question back to the field", async () => {
  const page = await overview({ width: 1920, height: 1080 });
  await ask(page, words);
  await ask(page, "tasks");
  assert.equal(await field(page).inputValue(), "tasks");
  assert.deepEqual(await said(page), [words, null]);

  await page.locator("[data-asked]").first().locator("xpath=ancestor::*[@data-testid='thing']").locator("h1").click();
  await still(page);
  assert.equal(await field(page).inputValue(), words);
  assert.deepEqual(await said(page), [null, "tasks"]);
  clean(page);
});

/// The service takes its time with this.
function holds(page, path) {
  return page.route(`**/api/${path}`, async route => {
    await page.waitForTimeout(500);
    await route.continue();
  });
}

/// From now on, notes what stands in the field in every frame.
function reads(page) {
  return page.evaluate(() => {
    const stood = (window.stood = []);
    const look = () => {
      const { value } = document.querySelector("[data-testid=ask]");
      if (stood.at(-1) !== value) stood.push(value);
      if (window.stood === stood) requestAnimationFrame(look);
    };
    look();
  });
}

for (const [way, key] of [["at once", null], ["after Ctrl K", "Control+k"]]) {
  test(`Enter counts whatever comes next, and what is written ${way} is the next question`, async () => {
    const page = await overview({ width: 3440, height: 1440 });
    const next = "The next question";
    const answers = page.locator(".w-answer-view [data-asked]");
    for (const request of ["tasks", "orders", "photos of the lamps"]) await ask(page, request);
    // The service still looks at the last letter, or the answer comes late, or neither.
    for (const late of ["glance", "ask", null]) {
      const before = await answers.count();
      await page.keyboard.press("Control+k");
      await page.keyboard.type(words);
      await page.getByRole("option", { selected: true }).waitFor();
      if (late === "glance") {
        await holds(page, late);
        await page.keyboard.press("Backspace");
        await page.keyboard.type(words.at(-1));
      } else if (late) {
        await holds(page, late);
      }
      await reads(page);
      await page.keyboard.press("Enter");
      if (key) await page.keyboard.press(key);
      await page.keyboard.type(next, { delay: 15 });
      await answers.nth(before).waitFor({ state: "attached" });
      await still(page);
      const stood = await page.evaluate(() => window.stood);
      const wrong = stood.filter(text => text !== words && !next.startsWith(text));
      assert.deepEqual(wrong, [], `With a late ${late}`);
      assert.equal(stood.at(-1), next, `With a late ${late}`);
      assert.equal(await answers.nth(before).textContent(), words);
      await page.unrouteAll({ behavior: "wait" });
      await page.keyboard.press("Escape");
      assert.equal(await field(page).inputValue(), words, "Esc leads to the answer that has come");
    }
    clean(page);
  });
}

test("A late answer takes neither a draft nor the caret", async () => {
  const page = await overview();
  await holds(page, "ask");
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.getByRole("option", { selected: true }).waitFor();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+k");
  await page.locator(".w-answer-view").waitFor();
  await still(page);
  assert.deepEqual(await said(page), [null], "Marked again, it is still the question of its answer");
  await page.keyboard.type("budget");
  assert.equal(await field(page).inputValue(), "budget");
  assert.deepEqual(await said(page), [words]);
  clean(page);
});

test("What opens late leaves the caret where somebody writes", async () => {
  const page = await overview();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("headcount");
  const line = page.getByRole("option").filter({ hasText: "Final headcount for Kura Hall" });
  await line.waitFor();
  await holds(page, "ask");
  await line.click();
  await page.keyboard.type("tas");
  await page.locator(".w-answer-view").waitFor();
  await still(page);
  await page.keyboard.type("ks");
  assert.equal(await field(page).inputValue(), "tasks");
  clean(page);
});

/// The line above the field, and where everything stands in the world.
const line = page => page.getByTestId("said");
const stands = page => page.getByTestId("thing").evaluateAll(all => all.map(one => {
  const { x, y, width, height } = one.getBoundingClientRect();
  return [x, y, width, height].map(Math.round).join(" ");
}));

test("Nothing found is one line above the field, and the world stays as it was", async () => {
  const page = await overview({ width: 1920, height: 1080 });
  await ask(page, words);
  const before = await stands(page);
  for (const [key, left] of [["Escape", words], ["t", "t"]]) {
    await page.keyboard.press("Control+k");
    await page.keyboard.type("zebra crossing");
    await page.keyboard.press("Enter");
    await line(page).getByText(/^Nothing/).waitFor();
    await still(page);
    assert.equal(await field(page).inputValue(), "zebra crossing");
    assert.deepEqual(await stands(page), before);
    assert.deepEqual(await said(page), [words]);

    await page.keyboard.press(key);
    assert.equal(await line(page).textContent(), "");
    assert.equal(await field(page).inputValue(), left);
    assert.deepEqual(await stands(page), before);
  }
  clean(page);
});

test("What went wrong is said there too, and can be asked again", async () => {
  const page = await overview();
  const before = await stands(page);
  await page.route("**/api/ask", route => route.abort(), { times: 1 });
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.keyboard.press("Enter");
  const again = line(page).getByRole("button", { name: "Ask again" });
  await again.waitFor();
  assert.deepEqual(await stands(page), before);
  assert.equal(await field(page).inputValue(), words);
  page.wrong.length = 0;
  await again.click();
  await page.locator(".w-answer-view").waitFor();
  await still(page);
  assert.equal(await line(page).textContent(), "");
  assert.equal(await field(page).inputValue(), words);
  assert.deepEqual(await said(page), [null]);
  clean(page);
});

/// A suggestion from the service is available only when somebody presses it.
async function suggest(page, deed) {
  const before = await stands(page);
  const requests = [];
  await page.route("**/api/ask", route => {
    requests.push(route.request().postDataJSON().ask.request);
    if (requests.length !== 1) return route.continue();
    const notice = {
      reason: "nothing_found", title: "Nothing found in your mail, notes or plans",
      detail: "Try another subject.", can_compose_locally: false,
      next: { label: "Look elsewhere", effect: "", way_back: true, deed },
    };
    const timing = { gather_ms: 1, compose_ms: 0, check_ms: 0, total_ms: 1 };
    const events = [{ type: "notice", notice }, { type: "done", timing }];
    return route.fulfill({
      contentType: "application/x-ndjson",
      body: events.map(event => JSON.stringify(event) + "\n").join(""),
    });
  });
  await page.keyboard.press("Control+k");
  await page.keyboard.type("zebra crossing");
  await page.keyboard.press("Enter");
  await line(page).getByText("Nothing found in your mail, notes or plans.", { exact: true }).waitFor();
  await page.keyboard.press("Enter");
  await still(page);
  assert.deepEqual(requests, ["zebra crossing"]);
  assert.equal(await field(page).inputValue(), "zebra crossing");
  assert.equal(await line(page).locator("button:focus").count(), 0);
  assert.deepEqual(await stands(page), before);
  return requests;
}

test("Only pressing a different question asks it", async () => {
  const page = await overview();
  // Pressing the suggestion may give focus back to an earlier answer first.
  await ask(page, "tasks");
  const requests = await suggest(page, { do: "ask", request: words });
  await line(page).getByRole("button", { name: "Look elsewhere" }).click();
  await page.locator(".w-answer-view").nth(1).waitFor();
  await still(page);
  assert.deepEqual(requests, ["zebra crossing", words]);
  assert.equal(await field(page).inputValue(), words);
  assert.equal(await line(page).textContent(), "");
  clean(page);
});

test("A search offered after a miss names the open project and waits for a press", async () => {
  const page = await overview();
  const requests = await suggest(page, { do: "find", words: "zebra crossing" });
  await line(page).getByRole("button", { name: `Look in ${project} too` }).click();
  assert.equal(await field(page).inputValue(), "find zebra crossing");
  assert.deepEqual(requests, ["zebra crossing"]);
  assert.equal(await line(page).textContent(), "");
  clean(page);
});

test("A miss after the first new letter leaves the draft and opens nothing", async () => {
  const page = await overview();
  await page.route("**/api/ask", async route => {
    await page.keyboard.type("n");
    await route.continue();
  });
  await page.keyboard.press("Control+k");
  await page.keyboard.type("zebra crossing");
  const reply = page.waitForResponse("**/api/ask");
  await page.keyboard.press("Enter");
  assert.match(await (await reply).text(), /"reason":"nothing_found"/);
  await still(page);
  await page.keyboard.type("ext");
  assert.equal(await field(page).inputValue(), "next");
  assert.equal(await line(page).textContent(), "");
  assert.deepEqual(await said(page), []);
  clean(page);
});

test("Without movement the words are there at once", async () => {
  const page = await overview({ calm: true });
  staysOnce(await ask(page, words));
  clean(page);
});
