// What a model adds to an answer that is already there. The answer is the service's own. The
// model is simulated in the page and speaks when the test says so, so no question goes anywhere.
//
//   node --test e2e/world/words.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, noted, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const answer = ".w-answer-body";
const words = `${answer} [data-testid=words]`;

const sentences = [
  "The first of them comes first, because somebody waits for it.",
  "The others can wait until tomorrow without harm.",
];
const notice = {
  reason: "provider_unreachable", title: "Claude couldn't be reached",
  detail: "Claude couldn't be reached.", can_compose_locally: true,
};

/// Runs in the page. Each question gets the service's own answer at once, and then its turn.
function model(turns) {
  const real = window.fetch;
  window.turns = [];
  window.fetch = async (input, init) => {
    const address = new URL(typeof input === "string" ? input : input.url, location.href);
    if (address.pathname !== "/api/ask") return real(input, init);
    const told = await (await real(input, init)).text();
    const events = told.split("\n").filter(line => line.trim()).map(line => JSON.parse(line));
    const at = events.findIndex(event => event.type === "view");
    events[at].coming = { provider: "claude", room: "short" };
    const { sentences = [], notice } = turns[window.turns.length];
    const later = [
      ...sentences.map(text => ({ type: "said", model: "Test only", sentence: { text } })),
      ...(notice ? [{ type: "notice", notice }] : []),
      ...events.slice(at + 1),
    ];
    const turn = {};
    window.turns.push(turn);
    const body = new ReadableStream({
      start(out) {
        const send = events => events.forEach(event => out.enqueue(new TextEncoder().encode(`${JSON.stringify(event)}\n`)));
        (init?.signal ?? input.signal)?.addEventListener("abort", () => {
          turn.stopped = true;
          out.error(new DOMException("Stopped", "AbortError"));
        });
        turn.speak = () => {
          send(later);
          out.close();
        };
        send(events.slice(0, at + 1));
      },
    });
    return new Response(body, { headers: { "content-type": "application/x-ndjson" } });
  };
}

/// The desk with an answer to which Claude is about to add something.
async function asked(t, ...turns) {
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await first(page);
      await page.addInitScript(model, turns);
    },
  });
  t.after(() => page.context().close());
  await ready(page);
  await still(page);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("what needs a reply?");
  await page.keyboard.press("Enter");
  await page.locator(`${words}[data-state=coming]`).waitFor();
  await still(page);
  return page;
}

function speak(page) {
  return page.evaluate(() => window.turns.at(-1).speak());
}

/// Where everything in the answer stands, except the words themselves.
function stands(page) {
  return page.locator(answer).evaluate(body => {
    const words = body.querySelector("[data-testid=words]");
    const all = [...body.querySelectorAll("*")].filter(one => one === words || !words.contains(one));
    return all.map(one => {
      const { x, y, width, height } = one.getBoundingClientRect();
      return `${one.className || one.tagName} ${[x, y, width, height].map(it => it.toFixed(1)).join(" ")}`;
    });
  });
}

const endings = {
  "come": [{ sentences }, "said", /Claude[^]*waits for it\. The others can wait/],
  "are few": [{ sentences: sentences.slice(1) }, "said", /Claude[^]*The others can wait/],
  "never come": [{ notice }, "stopped", /Claude couldn\u2019t be reached\.[^]*Try again/],
  "aren't needed": [{}, "silent", /Claude/],
};
for (const [how, [turn, state, says]] of Object.entries(endings)) {
  test(`Nothing in an answer moves when a model's words ${how}`, async t => {
    const page = await asked(t, turn);
    const place = page.locator(words);
    assert.match(await place.innerText(), /^Claude is reading these three messages/);
    assert.equal(await page.locator(`${answer} [data-testid=item]`).count(), 3);
    const before = await stands(page);
    await speak(page);
    await page.locator(`${words}[data-state=${state}]`).waitFor();
    assert.match(await place.innerText(), says);
    assert.deepEqual(await stands(page), before);
    clean(page);
  });
}

test("Trying again asks for the words once more, and the answer stays", async t => {
  const page = await asked(t, { notice }, { sentences });
  await speak(page);
  const rows = page.locator(`${answer} [data-testid=item]`);
  const [before, row] = [await stands(page), await rows.first().elementHandle()];
  await page.locator(words).getByRole("button", { name: "Try again" }).click();
  await page.waitForFunction(() => window.turns.length === 2);
  assert.ok(await row.evaluate(row => row.isConnected), "What was found is still the same");
  await speak(page);
  await page.locator(`${words}[data-state=said]`).waitFor();
  assert.deepEqual(await stands(page), before);
  assert.equal(await page.locator(answer).count(), 1);
  clean(page);
});

test("Nobody goes on writing for an answer that was closed", async t => {
  const page = await asked(t, { sentences });
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => window.turns[0].stopped);
  await still(page);
  assert.equal(await page.locator(answer).count(), 0);
  clean(page);
});

test("What was added is kept with its answer", async t => {
  const page = await asked(t, { sentences });
  await speak(page);
  await page.locator(`${words}[data-state=said]`).waitFor();
  const said = await page.locator(words).innerText();
  const pin = async () => {
    const saved = page.waitForResponse(response => /\/api\/canvas\//.test(response.url()));
    await page.locator(`${answer} [data-testid=pin]`).click();
    assert.ok((await saved).ok());
  };
  await pin();
  await noted(page);
  await page.reload();
  await ready(page);
  await page.locator(words).waitFor();
  assert.equal(await page.locator(words).innerText(), said);
  await pin();
  clean(page);
});
