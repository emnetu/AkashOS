// A question, its answer, and the way back. Needs a service with the sample world, with or
// without a project. What is kept there is let go.
//
//   node --test e2e/world/answers.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, noted, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const answer = ".w-answer-body";
const kept = `${answer} [data-testid=pin][aria-pressed=true]`;

/// The real desk, once the ticket has been exchanged.
async function desk(options) {
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await page.waitForFunction(() => document.body.innerText.length > 40);
      await page.waitForLoadState("networkidle");
      await page.evaluate(async () => {
        const headers = { "x-akash-window": sessionStorage.getItem("akash.window") };
        for (const { id } of await (await fetch("/api/canvas", { headers })).json()) {
          await fetch(`/api/canvas/${encodeURIComponent(id)}`, { method: "DELETE", headers });
        }
      });
      await first(page);
    },
    ...options,
  });
  await ready(page);
  await still(page);
  return page;
}

/// Nothing went wrong. A project may still be busy with the window before this one, and is
/// asked again.
function fine(page) {
  const wrong = page.wrong.filter(words => !/status of 429/.test(words));
  clean({ wrong });
}

/// What the service says, asked from inside the window.
function told(page, address) {
  return page.evaluate(async address => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window") };
    return (await fetch(address, { headers })).json();
  }, address);
}

/// Presses the pin, and waits until the service has heard of it.
async function pin(page) {
  const saved = page.waitForResponse(response => /\/api\/canvas\//.test(response.url()));
  await page.locator(`${answer} [data-testid=pin]`).click();
  assert.ok((await saved).ok());
}

async function ask(page, words, empty) {
  const answers = page.locator(`${answer} [data-testid=view]`);
  const before = await answers.count();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.keyboard.press("Enter");
  const opened = answers.nth(before);
  const line = page.getByTestId("said").locator("span").first();
  await (empty ? opened.or(line).first() : opened).waitFor();
  await still(page);
  if (empty && await line.isVisible()) {
    assert.equal(await answers.count(), before);
    const text = await line.innerText();
    assert.match(text, empty, words);
    return text;
  }
}

/// How large text is drawn from where someone stands. From far away there are only names, and
/// going to a place shows it whole.
function size(page) {
  return page.evaluate(() => {
    const head = document.querySelector(".w-head");
    return head ? head.getBoundingClientRect().width / head.offsetWidth : 0.86;
  });
}

/// Where everything in sight stands on the screen. How tall a project's card is, and with it
/// how high it hangs, depends on what happens there: test files run side by side.
function stands(page) {
  return page.evaluate(() => {
    const all = document.querySelectorAll(".w-head, [data-testid=place-card], [data-testid=thing]");
    const seen = [...all].filter(one => one.checkVisibility({ opacityProperty: true, visibilityProperty: true }));
    return seen.map(one => {
      const { x, y, width } = one.getBoundingClientRect();
      const card = one.dataset.testid === "place-card";
      return `${one.dataset.testid ?? one.className} ${[x, width, ...(card ? [] : [y])].map(Math.round).join(" ")}`;
    });
  });
}

/// Whether the answer covers anything, and how large its text is drawn.
function look(page) {
  return page.evaluate(() => {
    const shown = document.querySelector(".w-answer-body").closest("[data-testid=thing]");
    const a = shown.getBoundingClientRect();
    const others = document.querySelectorAll(".w-head, .w-need, [data-testid=thing]");
    const covered = [...others].filter(other => {
      const b = other.getBoundingClientRect();
      if (other.contains(shown) || shown.contains(other)) return false;
      return Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5;
    });
    const heading = shown.querySelector("h1");
    const top = heading.getBoundingClientRect().top;
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    return {
      covered: covered.map(other => other.className),
      scale: a.width / shown.offsetWidth,
      headed: top >= sky.top && top < sky.bottom,
    };
  });
}

for (const [width, height] of [[1440, 900], [1280, 800]]) {
  test(`A question is answered beside where someone is, and Esc leads back, at ${width}x${height}`, async () => {
    const page = await desk({ width, height });
    const from = await stands(page);
    const large = await size(page);
    await ask(page, "show my mail");
    const seen = await look(page);
    assert.deepEqual(seen.covered, []);
    assert.ok(seen.scale > large - 0.01, `Nothing gets smaller for it: ${large} before, ${seen.scale} now`);
    assert.ok(seen.headed, "The sentence that answers the question is in sight");
    const rows = page.locator(`${answer} tbody tr`);
    assert.ok((await rows.count()) >= 5);
    assert.match(await page.locator(answer).innerText(), /Sample mail/);
    // The caret stands in a word when the next question comes to mind.
    await page.locator(`${answer} input`).fill("the");
    await page.keyboard.press("ArrowLeft");
    await still(page);
    const line = await where(page);
    await ask(page, "tasks");
    assert.equal(await page.locator(answer).count(), 2);
    await page.keyboard.press("Escape");
    await still(page);
    assert.deepEqual(await where(page), line);
    await page.keyboard.press("Escape");
    await still(page);
    assert.deepEqual(await stands(page), from);
    assert.equal(await page.locator(answer).count(), 0);
    fine(page);
    await page.context().close();
  });
}

test("A slow question offers Cancel at the field until its answer opens", async () => {
  const page = await desk();
  const large = await size(page);
  await page.route("**/api/ask", async route => {
    await new Promise(done => setTimeout(done, 1200));
    await route.continue();
  });
  await page.keyboard.press("Control+k");
  await page.keyboard.type("show my mail");
  await page.keyboard.press("Enter");
  const cancel = page.getByTestId("said").getByRole("button", { name: "Cancel" });
  await cancel.waitFor();
  assert.equal(await page.locator(answer).count(), 0);
  assert.equal(await page.getByTestId("ask").inputValue(), "show my mail");
  await page.locator(`${answer} [data-testid=view]`).waitFor({ timeout: 5000 });
  await still(page);
  assert.equal(await cancel.count(), 0);
  const seen = await look(page);
  assert.deepEqual(seen.covered, []);
  assert.ok(seen.scale > large - 0.01 && seen.headed, JSON.stringify({ large, ...seen }));
  fine(page);
  await page.context().close();
});

test("Whoever goes on typing asks the next question", async () => {
  const page = await desk();
  await ask(page, "show my mail");
  await page.keyboard.type("tasks");
  assert.equal(await page.evaluate(() => document.activeElement.value), "tasks");
  await page.context().close();
});

/// The lines above the field for some words, and which of them Enter takes.
async function lines(page, words) {
  await page.keyboard.press("Control+k");
  await page.keyboard.press("Control+a");
  await page.keyboard.type(words);
  // What is looked for in a project takes a moment, and says so.
  await page.waitForTimeout(100);
  await page.waitForFunction(() => !/^Looking in/.test(document.querySelector(".w-found:not([hidden]) span")?.textContent ?? ""));
  const all = page.getByTestId("entry");
  return {
    all: await all.locator("strong").allInnerTexts(),
    taken: await all.and(page.locator('[aria-selected="true"]')).locator("strong").allInnerTexts(),
  };
}

// Only the connection status is simulated. Local answers come from the service; a request
// for a model never leaves the test, even if the window gets the choice wrong.
async function providers(t, { chosen = null, connected = null } = {}) {
  const sent = [];
  const page = await desk({
    before: async page => {
      await first(page);
      await page.route(/\/api\/boot\b/, async route => {
        const response = await route.fetch();
        const boot = await response.json();
        boot.canvas = [];
        boot.settings.provider = chosen;
        for (const provider of boot.providers) {
          const method = provider.id === "copilot" ? "sign_in" : "api_key";
          provider.state = provider.id === connected
            ? { state: "connected", model: "Test only", account: null, method }
            : { state: "disconnected" };
        }
        await route.fulfill({ response, json: boot });
      });
      await page.route("**/api/setting", route => route.fulfill({ contentType: "application/json", body: "null" }));
      await page.route("**/api/ask", async route => {
        const { compose_locally } = route.request().postDataJSON();
        sent.push(compose_locally);
        if (compose_locally) return route.continue();
        const found = await route.fetch({ postData: { ...route.request().postDataJSON(), compose_locally: true } });
        const told = (await found.text()).trim().split("\n").map(line => JSON.parse(line));
        const notice = {
          reason: "provider_rejected", title: "The provider declined the request",
          detail: "The test provider refused.", can_compose_locally: true,
        };
        const events = told.flatMap(event => event.type !== "view" ? [event] : [
          { ...event, coming: { provider: connected, room: "short" } }, { type: "notice", notice },
        ]);
        return route.fulfill({ contentType: "application/x-ndjson", body: events.map(e => JSON.stringify(e)).join("\n") + "\n" });
      });
    },
  });
  t.after(() => page.context().close());
  return { page, sent };
}

async function submit(page, expected) {
  const { taken } = await lines(page, "what needs a reply?");
  assert.deepEqual(taken, ["Ask"]);
  const line = page.locator('[data-testid=entry][aria-selected="true"] span');
  assert.match(await line.innerText(), expected);
  await page.keyboard.press("Enter");
  await page.locator(`${answer} :is([data-testid=view], [data-testid=notice])`).waitFor();
  await still(page);
}

async function localAnswer({ page, sent }, missing) {
  const local = "Answered on this computer, without a model";
  await submit(page, new RegExp(missing ? `${missing} isn't connected\\. ${local}` : `^${local}$`));
  assert.deepEqual(sent, [true]);
  const view = page.locator(`${answer} [data-testid=view]`);
  assert.equal(await view.getAttribute("data-provenance"), "local");
  const connect = view.locator("footer").getByRole("button", { name: /^Connect / });
  if (missing) {
    assert.equal(await connect.innerText(), `Connect ${missing}`);
    await connect.click();
    await page.locator(`[data-id="connect/${missing}"] .w-system-connect`).waitFor();
    assert.ok(await view.isVisible());
  } else {
    assert.equal(await connect.count(), 0);
  }
  fine(page);
}

test("With nobody connected, Ask stays local", async t => {
  await localAnswer(await providers(t));
});

test("A previously chosen, disconnected Claude never sends a question to another provider", async t => {
  const desk = await providers(t, { chosen: "claude", connected: "copilot" });
  const { page } = desk;
  await page.keyboard.press("Control+,");
  const row = page.locator('[data-setting="provider"]');
  await row.getByText(/Connect Claude first\. Until then, AkashOS answers on this computer/).waitFor();
  await localAnswer(desk, "Claude");
});

test("Signing out keeps the way back to the provider that was chosen", async t => {
  const desk = await providers(t, { chosen: "gpt", connected: "gpt" });
  const { page } = desk;
  await page.route("**/api/providers/gpt", route => route.fulfill({
    json: { id: "gpt", label: "GPT", maker: "OpenAI", methods: ["sign_in"], state: { state: "disconnected" } },
  }));
  await lines(page, "Disconnect GPT");
  await page.keyboard.press("Enter");
  await page.locator("[data-testid=entry][data-sure]").waitFor();
  const cleared = page.waitForRequest("**/api/setting");
  await page.keyboard.press("Enter");
  assert.deepEqual((await cleared).postDataJSON().to, { setting: "provider", value: null });
  await localAnswer(desk, "GPT");
});

test("A connected provider's refusal is said in the answer, and takes nothing away", async t => {
  const { page, sent } = await providers(t, { chosen: "claude", connected: "claude" });
  await submit(page, /Claude gets the question and short extracts/);
  assert.deepEqual(sent, [false]);
  const local = page.locator(`${answer} [data-provenance=local]`);
  const words = local.getByTestId("words");
  assert.match(await words.innerText(), /The test provider refused\./);
  assert.equal(await local.locator("[data-testid=item]").count(), 3);
  assert.equal(await local.locator("footer").getByRole("button", { name: /^Connect / }).count(), 0);
  await words.getByRole("button", { name: "Try again" }).click();
  await page.waitForFunction(words => /refused/.test(document.querySelector(words)?.innerText), "[data-testid=words]");
  assert.deepEqual(sent, [false, false]);
  assert.equal(await local.count(), 1);
  fine(page);
});

test("What can be done comes before the question, and the question before what was found", async () => {
  const page = await desk();
  for (const words of ["make it darker", "can you make it darker?"]) {
    const { all, taken } = await lines(page, words);
    assert.deepEqual(taken, ["Make it dark"], words);
    assert.ok(all.includes("Ask"), `“${words}” can be asked too`);
  }
  for (const words of ["zebra", "zebra?", "show my mail"]) {
    assert.deepEqual((await lines(page, words)).taken, ["Ask"], words);
  }
  const searched = (await told(page, "/api/world")).places.some(place => place.project);
  const asks = (await lines(page, "find zebra")).all.includes("Ask");
  assert.equal(asks, !searched, "Whoever says find isn't asking, unless there is nothing to search");
  fine(page);
  await page.context().close();
});

test("What is kept is still there after a reload, until it isn't kept any more", async () => {
  const page = await desk();
  await ask(page, "what needs a reply?");
  const said = await page.locator(`${answer} h1`).innerText();
  await pin(page);
  await page.locator(kept).waitFor();
  await noted(page);
  await page.reload();
  await ready(page);
  await page.locator(kept).waitFor();
  assert.equal(await page.locator(`${answer} h1`).innerText(), said);
  await pin(page);
  await page.locator(kept).waitFor({ state: "detached" });
  await page.reload();
  await ready(page);
  await still(page);
  assert.equal(await page.locator(answer).count(), 0);
  fine(page);
  await page.context().close();
});

/// Return by keyboard, without assuming where the restored answer was placed.
async function returnToKept(page) {
  await pin(page);
  await page.locator(kept).waitFor();
  await noted(page);
  await page.reload();
  await ready(page);
  await page.locator(kept).waitFor();
  await still(page);
  const inside = page.locator(`${answer}:focus-within`);
  for (let step = 0; step < 40 && !await inside.count(); step++) await page.keyboard.press("Tab");
  assert.equal(await inside.count(), 1, "Tab reaches the restored answer");
  await still(page);
}

test("A restored question is visible once, and returns above the answer during another draft", async () => {
  const page = await desk();
  const question = "What needs a reply?";
  await ask(page, question);
  await returnToKept(page);
  const field = page.getByTestId("ask");
  const heading = page.locator(`${answer} .w-answer-asked`);
  assert.equal(await field.inputValue(), question);
  assert.equal(await heading.textContent(), question);
  assert.equal(await heading.isVisible(), false);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("A different question");
  assert.equal(await field.inputValue(), "A different question");
  assert.ok(await heading.isVisible());
  await page.keyboard.press("Escape");
  await still(page);
  assert.equal(await field.inputValue(), question);
  assert.equal(await heading.isVisible(), false);
  await pin(page);
  fine(page);
  await page.context().close();
});

test("A restored opened item keeps its title and has no question to put in the field", async () => {
  const page = await desk();
  const title = "Moth launch at Kura Hall";
  await ask(page, `Open ${title}`);
  await returnToKept(page);
  const heading = page.locator(`${answer} h1`);
  assert.equal(await heading.innerText(), title);
  assert.ok(await heading.isVisible());
  assert.equal(await page.getByTestId("ask").inputValue(), "");
  assert.equal(await page.locator(`${answer} [data-asked]`).count(), 0);
  await pin(page);
  fine(page);
  await page.context().close();
});

test("A question about the work is never answered from the mail", async () => {
  const page = await desk();
  for (const words of ["What did the agents do last night?", "Where did I stop yesterday?"]) {
    const line = await ask(page, words, words.includes("agents") ? /agent/i : /project|edit|commit/i);
    if (line) {
      assert.doesNotMatch(line, /@|mail/i, words);
      continue;
    }
    const last = page.locator(answer).last();
    assert.doesNotMatch(await last.innerText(), /@|mail/i, words);
    assert.equal(await last.getByTestId("view").getAttribute("data-provenance"), "local", words);
  }
  fine(page);
  await page.context().close();
});

test("The desk gets its name once something is kept there, and nothing moves for it", async () => {
  const page = await desk();
  const name = page.locator(".w-head[data-desk] .w-name");
  await ask(page, "what needs a reply?");
  const before = await page.locator(`${answer} h1`).boundingBox();
  assert.ok(!(await name.isVisible()));
  await pin(page);
  await name.waitFor();
  await still(page);
  assert.deepEqual(await page.locator(`${answer} h1`).boundingBox(), before);
  const { x } = await name.boundingBox();
  assert.ok(Math.abs(x - before.x) < 2, `The answer begins where its place does: ${before.x} and ${x}`);
  await pin(page);
  await name.waitFor({ state: "hidden" });

  // What somebody has in front of them isn't counted among what lies there.
  await pin(page);
  const lies = page.locator(".w-head[data-desk]", { hasText: "One answer you kept" });
  assert.equal(await lies.count(), 0);
  await ask(page, "tasks");
  await lies.waitFor();
  fine(page);
  await page.context().close();
});

test("Pictures keep their place while they come, and one of them can be seen large", async () => {
  const page = await desk();
  await page.route("**/media/**", async route => {
    await new Promise(done => setTimeout(done, 400));
    await route.continue();
  });
  await ask(page, "show my photos");
  const shots = page.locator(`${answer} [data-testid=item]`);
  const places = () => shots.evaluateAll(all => all.map(one => {
    const { x, y, width, height } = one.getBoundingClientRect();
    return [x, y, width, height].map(Math.round).join(" ");
  }));
  const before = await places();
  assert.ok(before.length > 2);
  const come = `${answer} img`;
  await page.waitForFunction(come => [...document.querySelectorAll(come)].every(one => one.naturalWidth > 0), come);
  assert.deepEqual(await places(), before);

  const large = page.locator(`${answer} figure img`);
  const names = await shots.locator("img").evaluateAll(all => all.map(one => one.alt));
  await shots.nth(1).press("Enter");
  for (const at of [1, 2]) {
    assert.ok(names[at].startsWith(await large.getAttribute("alt")), names[at]);
    if (at === 1) await page.keyboard.press("ArrowRight");
  }
  await page.waitForFunction(large => document.querySelector(large)?.naturalWidth > 0, `${answer} figure img`);
  await page.keyboard.press("Escape");
  assert.equal(await large.count(), 0);
  assert.ok(await shots.nth(2).evaluate(one => one === document.activeElement), "Esc leads back to where one was");
  await page.keyboard.press("Escape");
  await still(page);
  assert.equal(await page.locator(answer).count(), 0);
  fine(page);
  await page.context().close();
});

test("A task is ticked off and taken back with the keys, and nothing moves for it", async () => {
  const page = await desk();
  await ask(page, "What do I need for Tokyo?");
  const words = () => page.locator(`${answer} :is(h1, .w-answer-says)`).allInnerTexts();
  const cells = page.locator(`${answer} .part :is(th, td)`);
  const places = () => cells.evaluateAll(all => all.map(one => {
    const { x, y } = one.getBoundingClientRect();
    return `${Math.round(x)} ${Math.round(y)}`;
  }));
  const [said, stood] = [await words(), await places()];
  // One more is due at five in the afternoon, and another at six.
  assert.match(said[1], /^Six tasks with (one|two|three) overdue, /);

  const boxes = page.locator(`${answer} [role=checkbox]`);
  const now = checked => page.waitForFunction(([boxes, checked]) => {
    const box = document.querySelector(boxes);
    return box === document.activeElement && box.ariaChecked === checked;
  }, [`${answer} [role=checkbox]`, checked]);
  await page.keyboard.press("ArrowDown");
  await now("false");
  const name = await boxes.first().getAttribute("aria-label");
  const id = await boxes.first().evaluate(box => box.closest("[data-item-id]").dataset.itemId);
  const kept = async () => (await told(page, `/api/item/${encodeURIComponent(id)}`)).item;
  for (const back of ["Space", "Control+z"]) {
    const before = await kept();
    await page.keyboard.press("Space");
    await now("true");
    const after = await words();
    assert.equal(after[0], `\u201c${name}\u201d is done.`);
    assert.match(after[1], /^Five tasks(,| with (one|two) overdue,) /);
    assert.deepEqual(await places(), stood);
    await page.keyboard.press(back);
    await now("false");
    if (back === "Control+z") assert.deepEqual(await kept(), before, "with its old date");
    assert.deepEqual(await words(), said);
    assert.deepEqual(await places(), stood);
  }

  // Its name leads to the task itself, and Esc back to its box.
  await page.keyboard.press("ArrowDown");
  const second = await boxes.nth(1).getAttribute("aria-label");
  await page.keyboard.press("Enter");
  await page.waitForFunction(([title, second]) => {
    return [...document.querySelectorAll(title)].at(-1)?.innerText === second;
  }, [`${answer} h1`, second]);
  await still(page);
  await page.keyboard.press("Escape");
  await still(page);
  assert.ok(await boxes.nth(1).evaluate(box => box === document.activeElement), "Esc leads back to its box");
  fine(page);
  await page.context().close();
});

test("An opened appointment shows everything written in it, and its date in full", async () => {
  const page = await desk({ width: 1280, height: 800 });
  await ask(page, "Open Moth launch at Kura Hall");
  const body = page.locator(answer).last();
  const id = await body.locator("[data-testid=item]").first().getAttribute("data-item-id");
  const { title, body: event } = (await told(page, `/api/item/${encodeURIComponent(id)}`)).item;
  assert.equal(await body.locator("h1").innerText(), title);
  const plain = words => words.replaceAll("\u2019", "'").replaceAll("\u00a0", " ");
  const shown = plain(await body.innerText());
  assert.match(shown, /(Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day \d+ [A-Z][a-z]+, \d\d:\d\d to \d\d:\d\d/);
  assert.ok(event.people.length > 1);
  const written = [event.place, event.detail, ...event.people.flatMap(({ name, role, address }) => [name, role, address])];
  for (const words of written.filter(Boolean)) assert.ok(shown.includes(plain(words)), words);
  assert.ok(await body.evaluate(body => {
    const sky = document.querySelector(".w-sky").getBoundingClientRect();
    return body.getBoundingClientRect().bottom <= sky.bottom;
  }), "All of it is in sight");
  fine(page);
  await page.context().close();
});

test("A week stands in the order of its hours, and the keys go along it", async () => {
  const page = await desk({ width: 1280, height: 800 });
  await ask(page, "What is on this week?");
  const rows = page.locator(`${answer} .day-of [data-testid=item]`);
  const events = [];
  for (const id of await rows.evaluateAll(all => all.map(one => one.dataset.itemId))) {
    events.push((await told(page, `/api/item/${encodeURIComponent(id)}`)).item);
  }
  assert.ok(events.length > 3);
  const starts = events.map(one => one.body.start_ms);
  assert.deepEqual(starts, [...starts].sort((a, b) => a - b));

  // Each stroke begins where the hour of its day is, and no words lie outside the lines.
  const drawn = await rows.evaluateAll(all => all.map(one => {
    const box = one.getBoundingClientRect();
    const words = one.querySelector(".words").getBoundingClientRect();
    const from = one.querySelector(".stretch").getBoundingClientRect().left - box.left;
    return { from: from / box.width, inside: words.left >= box.left - 1 && words.right <= box.right + 1 };
  }));
  assert.ok(drawn.every(one => one.inside), JSON.stringify(drawn));
  // The schedule uses the window's local offset, even when UTC has already changed days.
  const offset = await page.evaluate(() => new Date().getTimezoneOffset());
  const minute = ms => (Math.floor(ms / 60_000) - offset) % 1440;
  const [early, late] = [0, events.length - 1].map(at => [minute(starts[at]), drawn[at].from]);
  assert.equal(Math.sign(early[0] - late[0]), Math.sign(early[1] - late[1]));

  await page.keyboard.press("ArrowDown");
  const first = await page.evaluate(() => document.activeElement.innerText);
  await page.keyboard.press("ArrowDown");
  const second = page.locator(`${answer} .day-of button:focus`);
  const name = await second.innerText();
  assert.notEqual(name, first);
  await page.keyboard.press("Enter");
  await page.waitForFunction(([title, name]) => {
    return [...document.querySelectorAll(title)].at(-1)?.innerText === name;
  }, [`${answer} h1`, name]);
  await still(page);
  await page.keyboard.press("Escape");
  await still(page);
  assert.equal(await second.innerText(), name, "Esc leads back to where one was");
  fine(page);
  await page.context().close();
});

for (const width of [480, 1280, 1440]) {
  test(`No part of an answer is wider than its place at ${width}`, async () => {
    const page = await desk({ width, height: 900 });
    for (const words of ["What needs me today?", "What do I need for Tokyo?", "What is on this week?"]) {
      const empty = words === "What needs me today?" ? /your projects/i : undefined;
      const line = await ask(page, words, empty);
      if (line) {
        assert.doesNotMatch(line, /sample|your task/i);
        const fits = await page.getByTestId("said").evaluate(one => one.scrollWidth <= one.clientWidth + 1);
        assert.ok(fits, line);
        continue;
      }
      const wide = await page.locator(answer).last().evaluate(body => {
        const parts = [...body.querySelectorAll(".part")];
        return parts.filter(one => one.scrollWidth > one.clientWidth + 1).map(one => one.innerText.slice(0, 80));
      });
      assert.deepEqual(wide, [], words);
    }
    fine(page);
    await page.context().close();
  });
}
