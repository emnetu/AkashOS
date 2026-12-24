// What a memory answers. The service's own words are put in, so nothing is remembered.
//
//   node --test e2e/world/recalled.test.mjs
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { browser, clean, first, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
after(() => chrome?.close());

const question = "Which platform do my trains leave from?";
const fact = "my trains leave from platform 4";
const matched = { kind: "matched", ids: ["trains"], confidence: "clear" };
const answer = ".w-answer-body";

/// Asks, and the service says `detail`.
async function asked(detail, memory) {
  const events = [
    { type: "thinking", stage: "gathering" },
    { type: "notice", notice: { reason: "memory", title: "Memory", detail, can_compose_locally: false } },
    { type: "done", timing: { gather_ms: 1, compose_ms: 0, check_ms: 0, total_ms: 1 }, memory },
  ];
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await page.waitForFunction(() => document.body.innerText.length > 40);
      await page.waitForLoadState("networkidle");
      await first(page);
      await page.route("**/api/ask", route => route.fulfill({
        contentType: "application/x-ndjson",
        body: events.map(event => `${JSON.stringify(event)}\n`).join(""),
      }));
    },
  });
  await ready(page);
  await still(page);
  page.from = await where(page);
  await page.keyboard.press("Control+k");
  await page.keyboard.type(question);
  await page.keyboard.press("Enter");
  await page.locator(`${answer} [data-reason=memory]`).waitFor();
  await still(page);
  return page;
}

test("The fact is the answer, in the person's words, and says where it is from", async () => {
  const page = await asked(fact, matched);
  assert.equal(await page.locator(`${answer} h1 q`).innerText(), fact);
  assert.equal(await page.getByTestId("ask").inputValue(), question);
  assert.doesNotMatch(await page.locator(answer).innerText(), /^Memory$|Ask again/m);
  await page.locator(answer).getByRole("button", { name: "From 1 memory" }).waitFor();
  await page.keyboard.press("Escape");
  await still(page);
  assert.equal(await page.locator(answer).count(), 0);
  assert.deepEqual((await where(page)).view, page.from.view);
  clean(page);
  await page.context().close();
});

test("A guess says that it is one, outside the quotation", async () => {
  const page = await asked(`My guess: ${fact}`, { ...matched, confidence: "possible" });
  assert.equal(await page.locator(`${answer} h1 q`).innerText(), fact);
  assert.match(await page.locator(`${answer} h1`).innerText(), /^My guess: /);
  await page.context().close();
});

test("What AkashOS asks back is no quotation, and can be asked again", async () => {
  const back = 'Did you mean "my trains leave from platform 4" or "my trains run on Sundays too"?';
  const page = await asked(back, { kind: "clarify", confidence: "ambiguous" });
  const typeset = "Did you mean \u201cmy trains leave from platform 4\u201d or \u201cmy trains run on Sundays too\u201d?";
  assert.equal(await page.locator(`${answer} h1`).innerText(), typeset);
  assert.equal(await page.locator(`${answer} q`).count(), 0);
  await page.locator(answer).getByRole("button", { name: "Ask again" }).waitFor();
  await page.context().close();
});
