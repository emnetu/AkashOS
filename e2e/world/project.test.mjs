// A question about a project, and the answer that stands where it was asked. What a model would
// read and say follows a script, so nothing leaves this computer. Needs a service with a
// project that has a few lines of text.
//
//   node --test e2e/world/project.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const answer = ".w-answer-body";
const quotes = `${answer} [data-testid=quote]`;
const reading = `${answer} [data-reading=on]`;

const wait = ms => ({ do: "wait", ms });
const use = (tool, input) => ({ do: "use", tool, input });
const says = (report, found = []) => use("finish", { report, found, not_done: [] });
const usual = ({ path, line }) => [
  wait(300),
  use("read_file", { path }),
  wait(1500),
  says("It puts the earliest first.\nWhoever draws it hands in the time.", [
    { says: "Here it sorts them.", path, line },
    { says: "One without a name would probably still be shown.", path: "", line: 0 },
  ]),
  // What it says to a second question.
  wait(300),
  says("The latest comes last."),
];

function told(page, address, body) {
  return page.evaluate(async ([address, body]) => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window"), "content-type": "application/json" };
    const sent = body && { method: "POST", body: JSON.stringify(body) };
    const response = await fetch(address, { headers, ...sent });
    return response.status === 204 ? null : response.json();
  }, [address, body]);
}

/// The desk of someone who has these models. `script` is handed a line of the project.
async function desk(script, { models = ["copilot"], chosen = models[0] ?? null, history = false, ...options } = {}) {
  let place, project, previous;
  const sent = [];
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await page.waitForFunction(() => document.body.innerText.length > 40);
      await page.waitForLoadState("networkidle");
      const { places } = await told(page, "/api/world");
      const projects = places.map(({ project }) => project).filter(Boolean);
      assert.ok(projects.length, "These tests need a project");
      const lines = { kind: "regex", query: "^\\w.{10,60}$" };
      // It may be busy with another test, and not every project has lines of text.
      for (let tries = 0; !place && tries < 40; tries += 1) {
        project = projects[tries % projects.length];
        const { matches } = await told(page, "/api/live/search", { ...lines, project_id: project });
        place = matches?.find(({ line }) => line > 1) ?? matches?.[0];
        if (!place) await page.waitForTimeout(100);
      }
      assert.ok(place, "These tests need a project with a few lines of text");
      page.wrong.length = 0;
      if (history) previous = await stoppedRun(page, project);
      await first(page);
      await page.route(/\/api\/boot/, async route => {
        const response = await route.fetch();
        const boot = await response.json();
        for (const one of boot.providers) {
          one.state = models.includes(one.id)
            ? { state: "connected", model: "A script", account: null, method: "sign_in" }
            : { state: "disconnected" };
        }
        boot.settings.provider = chosen;
        await route.fulfill({ response, json: boot });
      });
      await page.route("**/api/glance", async route => {
        const response = await route.fetch();
        const glance = await response.json();
        const question = route.request().postDataJSON().query;
        const deed = { do: "ask_project", project, question };
        const effect = "Copilot reads the project's files. It changes nothing.";
        if (question.endsWith("?")) glance.offers = [{ label: "Ask about it", effect, way_back: true, deed }];
        await route.fulfill({ response, json: glance });
      });
      await page.route(/\/api\/run\/(start|resume)/, async route => {
        const body = route.request().postDataJSON();
        sent.push(structuredClone(body));
        if (body.with) body.with = { agent: "practice", script: script(place) };
        await route.continue({ postData: JSON.stringify(body) });
      });
    },
    ...options,
  });
  await ready(page);
  await still(page);
  return Object.assign(page, { place, project, previous, sent });
}

// One stopped practice run adds a row below the code, outside the project's frame.
async function stoppedRun(page, project_id) {
  const question = use("ask_person", {
    doing: "Naming a page.", sentence: "The first page is called ___.", waiting: "Writing the heading.",
  });
  const run = await told(page, "/api/run/start", {
    project_id, task: "Name the first page.", with: { agent: "practice", script: [question] },
  });
  const ref = { run_id: run.run_id };
  const stopped = await told(page, "/api/run/stop", ref);
  assert.equal(stopped.state, "stopped");
  assert.equal(stopped.changed, 0);
  return ref;
}

async function ask(page, words) {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.getByText("Ask about it").first().waitFor();
  await page.keyboard.press("Enter");
}

/// The answer with this sentence, once nothing moves any more.
async function heading(page, words) {
  const heading = page.locator(`${answer} h1`).filter({ hasText: words });
  await heading.waitFor();
  await still(page);
  const { x, y } = await heading.boundingBox();
  return [x, y].map(Math.round);
}

/// The lines beside the first finding, each with its number, and which of them is marked.
function shown(page) {
  return page.locator(quotes).first().locator("ol").evaluate(list => {
    const rows = [...list.children].map((row, at) => [list.start + at, row.querySelector("code").textContent, row.hasAttribute("data-here")]);
    return rows.map(([at, text, here]) => `${here ? ">" : " "}${at} ${text}`);
  });
}

/// What the file says there: two lines before and after, without what all of them are indented
/// by and without empty ones at the ends.
async function around(page) {
  const { place: { path, line }, project: project_id } = page;
  const { text } = await told(page, "/api/live/read", { project_id, path });
  const from = Math.max(line - 2, 1);
  let rows = text.split(/\r?\n/).slice(from - 1, line + 2).map((text, at) => ({ at: from + at, text }));
  while (!rows[0].text.trim()) rows.shift();
  while (!rows.at(-1).text.trim()) rows.pop();
  const aside = Math.min(...rows.filter(({ text }) => text.trim()).map(({ text }) => text.search(/\S/)));
  return rows.map(({ at, text }) => `${at === line ? ">" : " "}${at} ${text.slice(aside)}`);
}

async function done(page) {
  clean(page);
  await page.context().close();
}

for (const [width, height] of [[1440, 900], [1280, 800]]) {
  test(`A shorter answer stays where it was read below a stopped run, at ${width}x${height}`, async () => {
    const page = await desk(usual, { width, height, history: true });
    try {
      await ask(page, "What comes first?");
      const read = await heading(page, `Reading ${page.place.path}`);
      const before = await where(page);
      const row = page.locator(`[data-id="agents/run/${page.previous.run_id}"]`);
      assert.equal(await row.count(), 1);
      const first = await heading(page, "It puts the earliest first.");
      const after = await where(page);
      assert.deepEqual(first, read, "The sentence comes where the reading stood");
      assert.equal(after.view, before.view);
      assert.equal(after.inside, before.inside);
      clean(page);
    } finally {
      assert.equal(await told(page, "/api/run/remove", page.previous), null);
      await page.context().close();
    }
  });

  test(`A question about a project is answered where it was asked, at ${width}x${height}`, async () => {
    const page = await desk(usual, { width, height });
    const from = (await where(page)).view;
    const { path, line, snippet } = page.place;
    await ask(page, "What comes first?");
    const read = await heading(page, `Reading ${path}`);
    const first = await heading(page, "It puts the earliest first.");
    assert.deepEqual(first, read, "The sentence comes where the reading stood");
    assert.deepEqual(page.sent.map(body => body.may_change), [{ is: "nothing" }]);
    const [found, guess] = await page.locator(quotes).allInnerTexts();
    assert.ok(found.includes(`${path}, line ${line}`), found);
    assert.match(guess, /A guess/);
    assert.deepEqual(await shown(page), await around(page), "The lines stand there as in the file");
    const there = await where(page);
    await page.locator(quotes).getByText(`line ${line}`).click();
    await page.locator(".source [data-here]").filter({ hasText: snippet.trim() }).waitFor();
    await still(page);
    await page.keyboard.press("Escape");
    await still(page);
    assert.equal((await where(page)).inside, there.inside, "Esc leads back to the answer");
    await page.keyboard.press("Escape");
    await still(page);
    assert.equal((await where(page)).view, from);
    await done(page);
  });
}

test("An answer taller than the window is read along with keys and wheel, and stays as large", async () => {
  const many = Array.from({ length: 16 }, (_, at) => `This is number ${at + 1}.`);
  const page = await desk(({ path, line }) => [says("There are many.", many.map(says => ({ says, path, line })))]);
  const from = (await where(page)).view;
  await ask(page, "What is there?");
  const top = await heading(page, "There are many.");
  const box = part => page.locator(`${answer} ${part}`).first().boundingBox();
  const high = async () => Math.round((await box("h1")).height);
  const size = await high();
  const press = async key => {
    await page.keyboard.press(key);
    await still(page);
  };
  const seen = async (part, what) => {
    const { y, height } = await box(part);
    assert.ok(y > 0 && y + height < page.viewportSize().height, `${what}: ${y}, ${height}`);
    assert.equal(await high(), size, `${what}: it is as large as before`);
  };
  await press("PageDown");
  assert.ok((await box("h1")).y < top[1] - 300, "PageDown goes on");
  await press("End");
  await seen("footer", "End");
  await press("Home");
  assert.deepEqual(await heading(page, "There are many."), top, "Home leads back to the sentence");

  await page.mouse.move(top[0] + 200, top[1] + 300);
  await page.mouse.wheel(0, 240);
  await still(page);
  assert.equal(Math.round((await box("h1")).y), top[1] - 240, "The wheel moves along it");
  assert.equal(await high(), size);
  await page.mouse.wheel(0, 9000);
  await still(page);
  await seen("footer", "The wheel at the end");

  await press("Home");
  for (let count = 0; count < 12; count += 1) await page.keyboard.press("Tab");
  await still(page);
  await seen(":focus", "Tab");
  await press("Escape");
  assert.equal((await where(page)).view, from, "Esc leads back to where they were");
  await done(page);
});

test("The next question goes on from there, and the answer before it stays", async () => {
  const page = await desk(usual);
  await ask(page, "What comes first?");
  await heading(page, "It puts the earliest first.");
  await ask(page, "And what comes last?");
  await heading(page, "The latest comes last.");
  assert.equal(page.sent.length, 2);
  assert.equal(page.sent[1].words, "And what comes last?");
  await heading(page, "It puts the earliest first.");
  await done(page);
});

test("Whoever goes back in the meantime finds the answer at the top", async () => {
  const page = await desk(usual);
  const flag = page.locator("[data-testid=flag]");
  const count = async () => ((await flag.count()) ? Number(await flag.getAttribute("data-count")) : 0);
  const before = await count();
  await ask(page, "What comes first?");
  await page.locator(reading).waitFor();
  await page.keyboard.press("Escape");
  const said = page.locator("[data-testid=said]").filter({ hasText: "The reading goes on." });
  await said.waitFor();
  await said.waitFor({ state: "detached" });
  await page.locator(`[data-testid=flag][data-count="${before + 1}"]`).waitFor();
  await flag.click();
  await heading(page, "It puts the earliest first.");
  await page.waitForTimeout(600);
  assert.equal(await count(), before, "What was read needs nobody any more");
  await done(page);
});

test("F9 stops the reading, and F9 goes on with it", async () => {
  const page = await desk(usual);
  await ask(page, "What comes first?");
  await page.locator(reading).waitFor();
  await page.keyboard.press("F9");
  await heading(page, "You stopped it.");
  await page.keyboard.press("F9");
  await heading(page, "It puts the earliest first.");
  await done(page);
});

for (const [chosen, why] of [
  [null, "You work without one."],
  ["claude", "Claude isn\u2019t connected."],
]) {
  test(`Copilot waits for permission to read the project: ${why}`, async () => {
    const page = await desk(usual, { chosen });
    await ask(page, "What comes first?");
    await page.getByTestId("notice").filter({ hasText: why }).waitFor();
    assert.deepEqual(page.sent, []);
    await page.getByRole("button", { name: "Ask Copilot" }).click();
    await heading(page, "It puts the earliest first.");
    assert.deepEqual(page.sent.map(body => body.with), [{ agent: "model", provider: "copilot" }]);
    await done(page);
  });
}

test("It may ask back first, and answers once it knows", async () => {
  const back = { doing: "Finding out what is meant.", sentence: "It's about the one ___.", waiting: "I read nothing until I know." };
  const page = await desk(() => [wait(300), use("ask_person", back), wait(2500), says("The one on the left comes first.")]);
  // What had the focus goes twice, and the keys go to the answer all the same.
  const held = () => page.waitForFunction(() => document.activeElement?.closest(".w-answer-body"), null, { timeout: 3000 });
  await ask(page, "What comes first?");
  await page.locator(answer).getByRole("button", { name: "See the question" }).click();
  await still(page);
  await page.keyboard.type("on the left");
  await page.keyboard.press("Enter");
  await still(page);
  await page.keyboard.press("Escape");
  await held();
  const stop = page.locator(answer).getByRole("button", { name: "Stop" });
  await stop.waitFor();
  await stop.focus();
  await heading(page, "The one on the left comes first.");
  await held();
  await done(page);
});
