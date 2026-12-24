// Run alone with one disposable project. A practice question reaches the original
// window over the live stream while another window starts and stops the agent.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
afterEach(t => leave(chrome, t));
after(() => chrome?.close());

const status = page => page.getByTestId("said");
const flag = page => page.getByTestId("flag");
const field = page => page.getByTestId("ask");
const allClear = "Nothing in your projects needs you right now.";

async function overview() {
  const page = await open(chrome, { hash: "#next", width: 1600, height: 1000, before: first });
  page.setDefaultTimeout(7000);
  await ready(page);
  await page.keyboard.press("0");
  await still(page);
  return page;
}

async function ask(page, question = "What needs me?") {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(question);
  await page.getByRole("option", { selected: true }).waitFor();
  await page.keyboard.press("Enter");
}

async function writing(page) {
  return field(page).evaluate(el => [
    document.activeElement === el, el.value, el.selectionStart, el.selectionEnd, el.selectionDirection,
  ]);
}

async function practice(page) {
  const other = await overview();
  await other.getByRole("button", { name: "New agent" }).click();
  await other.route("**/api/run/start", route => {
    const body = route.request().postDataJSON();
    assert.equal(body.with.agent, "practice");
    body.with.script = [{ do: "use", tool: "ask_person", input: {
      doing: "Naming a page.", sentence: "The first page is called ___.",
      waiting: "Writing the heading.", choices: [],
    } }];
    return route.continue({ postData: body });
  });
  await other.getByRole("textbox", { name: "What should the agent do?" }).fill("Tidy the first page");
  await other.getByRole("button", { name: "Start practice agent" }).click();
  await flag(page).waitFor();
  await still(page);
  assert.equal(await flag(page).getAttribute("data-count"), "1");
  return async () => {
    await flag(other).click();
    await other.getByRole("textbox", { name: "Your answer" }).waitFor();
    const stopped = other.waitForResponse("**/api/run/stop");
    await other.keyboard.press("F9");
    assert.ok((await stopped).ok());
    await flag(page).waitFor({ state: "hidden" });
    await still(page);
    await other.context().close();
  };
}

for (const source of ["Ask", "F8", "pending Ask"]) {
  test(`${source} retires an empty status when a practice question arrives`, async () => {
    const page = await overview();
    const held = Promise.withResolvers();
    const release = Promise.withResolvers();
    let requests = 0;
    page.on("request", req => { if (req.url().endsWith("/api/ask")) requests++; });
    if (source === "pending Ask") {
      await page.route("**/api/ask", async route => {
        const response = await route.fetch();
        held.resolve(await response.text());
        await release.promise;
        await route.fulfill({ response });
      }, { times: 1 });
    }
    if (source === "F8") await page.keyboard.press("F8");
    else await ask(page);
    if (source === "pending Ask") assert.ok((await held.promise).includes(allClear));
    else await status(page).getByText(allClear).waitFor();
    const before = await writing(page);
    const stop = await practice(page);
    try {
      if (source === "pending Ask") {
        const received = page.waitForResponse("**/api/ask");
        release.resolve();
        await (await received).finished();
        await still(page);
      }
      console.log({ source, flag: await flag(page).innerText(), status: await status(page).textContent(),
        focus: await writing(page), answers: await page.locator(".w-answer-body").count() });
      assert.equal(await status(page).textContent(), "");
      assert.equal(await page.locator(".w-answer-body").count(), 0);
      assert.deepEqual(await writing(page), before);
    } finally {
      await stop();
    }
    assert.equal(await status(page).textContent(), "", "an old all-clear cannot come back");
    assert.equal(requests, source === "F8" ? 0 : 1);
    clean(page);
    await page.context().close();
  });
}

test("A live need leaves a newer draft, its focus and backward selection alone", async () => {
  const page = await overview();
  await page.keyboard.press("F8");
  await status(page).getByText(allClear).waitFor();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("The next question");
  await field(page).evaluate(el => el.setSelectionRange(4, 8, "backward"));
  const stop = await practice(page);
  try {
    assert.deepEqual(await writing(page), [true, "The next question", 4, 8, "backward"]);
    await page.keyboard.type("last");
    assert.equal(await field(page).inputValue(), "The last question");
    await page.keyboard.press("Escape");
    assert.equal(await status(page).textContent(), "");
  } finally {
    await stop();
  }
  clean(page);
  await page.context().close();
});

test("Retiring a needs answer reveals the same Undo, which still works", async () => {
  const page = await overview();
  await ask(page, "make it darker");
  const undo = status(page).getByRole("button", { name: /^Undo/ });
  await undo.waitFor();
  const text = await status(page).innerText();
  await page.keyboard.press("F8");
  await still(page);
  assert.equal(await status(page).innerText(), text);
  await ask(page);
  await status(page).getByText(allClear).waitFor();
  const stop = await practice(page);
  try {
    assert.equal(await status(page).innerText(), text);
    assert.ok(await undo.isVisible());
  } finally {
    await stop();
  }
  await undo.click();
  await undo.waitFor({ state: "hidden" });
  clean(page);
  await page.context().close();
});

test("A real error keeps its retry as the flag changes", async () => {
  const page = await overview();
  await page.evaluate(() => {
    const send = window.fetch;
    window.fetch = (input, init) => {
      if (new URL(input.url ?? input, location.href).pathname !== "/api/ask") return send(input, init);
      window.fetch = send;
      return Promise.reject(new TypeError("Failed to fetch"));
    };
  });
  await ask(page);
  const retry = status(page).getByRole("button", { name: "Ask again" });
  await retry.waitFor();
  const before = await status(page).innerText();
  const stop = await practice(page);
  try {
    assert.equal(await status(page).innerText(), before);
    assert.ok(await retry.isVisible());
  } finally {
    await stop();
  }
  assert.equal(await status(page).innerText(), before);
  clean(page);
  await page.context().close();
});
