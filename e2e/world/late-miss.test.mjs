// A local reply that arrives after the next draft. Run against a disposable project with
// src/board.rs, a long file whose line 27 is "let crossing_number = 27;".
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { browser, clean, first, leave, open, ready, still, where } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
afterEach(t => leave(chrome, t));
after(() => chrome?.close());

const editor = ".w-work-lines";
const selected = "let crossing_number = 27;";
const field = page => page.getByTestId("ask");
const answers = page => page.locator(".w-answer-body");
const said = page => page.getByTestId("said");
const cancel = page => said(page).getByRole("button", { name: "Cancel" });

async function working() {
  const page = await open(chrome, { hash: "#next", width: 1920, height: 1080, before: first });
  page.setDefaultTimeout(7000);
  await ready(page);
  await still(page);
  await page.keyboard.press("Control+p");
  await page.keyboard.type("board.rs");
  await page.getByRole("option", { selected: true }).filter({ hasText: "board.rs" }).waitFor();
  await page.keyboard.press("Enter");
  await page.locator(".w-work-lines:focus:not([aria-busy])").waitFor();
  await still(page);
  await page.keyboard.press("Control+g");
  await page.keyboard.type("27");
  await page.keyboard.press("Enter");
  await page.locator(".w-work-lines [data-here]").filter({ hasText: selected }).waitFor();
  await still(page);
  await page.keyboard.press("Home");
  await page.keyboard.press("Shift+End");
  await still(page);
  const before = await work(page);
  assert.equal(before.file, "src/board.rs");
  assert.equal(before.line, selected);
  assert.deepEqual(before.selection, [0, selected.length, selected]);
  assert.ok(before.focus);
  return { page, before };
}

function work(page) {
  return page.locator(editor).evaluate(code => {
    const row = code.querySelector("[data-here]");
    const selection = getSelection();
    const offset = (node, index) => {
      if (!row.contains(node)) return null;
      const range = document.createRange();
      range.setStart(row, 0);
      range.setEnd(node, index);
      return range.toString().length;
    };
    const { x, y } = row.getBoundingClientRect();
    return {
      file: code.getAttribute("aria-label"), line: row.textContent, text: code.textContent,
      position: [x, y, code.scrollTop, code.scrollLeft, code.clientWidth],
      focus: document.activeElement === code,
      selection: [offset(selection.anchorNode, selection.anchorOffset),
        offset(selection.focusNode, selection.focusOffset), selection.toString()],
    };
  });
}

async function unchanged(page, before, back = false) {
  const now = await work(page);
  assert.equal(now.file, before.file);
  assert.equal(now.line, before.line);
  assert.equal(now.text, before.text);
  for (const [i, coord] of now.position.entries()) {
    assert.ok(Math.abs(coord - before.position[i]) <= 1, JSON.stringify([before.position, now.position]));
  }
  if (back) {
    assert.equal(now.focus, true);
    assert.deepEqual(now.selection, before.selection);
  }
}

async function draft(page, value, caret = value.length) {
  const actual = await field(page).evaluate(el => [
    document.activeElement === el, el.value, el.selectionStart, el.selectionEnd,
  ]);
  assert.deepEqual(actual, [true, value, caret, caret]);
}

// Keep the real local response until released. Hold just the two submission timers so that
// SOON and GIVES_UP can run on either side of a keystroke, independently of machine load.
async function hold(page, question, fail = false) {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(question);
  await page.getByRole("option", { selected: true }).waitFor();
  const turn = await page.evaluate(fail => {
    const send = window.fetch;
    const schedule = window.setTimeout;
    const release = Promise.withResolvers();
    const timers = { release: release.resolve };
    const index = (window.submissions ??= []).push(timers) - 1;
    window.fetch = async (input, init) => {
      if (new URL(input.url ?? input, location.href).pathname !== "/api/ask") return send(input, init);
      window.fetch = send;
      const response = await send(input, init);
      timers.body = await response.clone().text();
      await release.promise;
      if (fail) throw new TypeError("Failed to fetch");
      return response;
    };
    window.setTimeout = (callback, delay, ...args) => {
      if ((delay === 100 || delay === 2000) && !timers[delay]) {
        timers[delay] = () => callback(...args);
        if (timers[100] && timers[2000]) window.setTimeout = schedule;
        return -delay;
      }
      return schedule(callback, delay, ...args);
    };
    return index;
  }, fail);
  await page.keyboard.press("Enter");
  await page.waitForFunction(turn => window.submissions[turn].body, turn);
  const body = await page.evaluate(turn => window.submissions[turn].body, turn);
  const fire = ms => page.evaluate(([turn, ms]) => window.submissions[turn][ms](), [turn, ms]);
  return {
    body, soon: () => fire(100), timeout: () => fire(2000),
    async deliver() {
      await page.evaluate(turn => window.submissions[turn].release(), turn);
      await still(page);
    },
  };
}

for (const order of ["reply before SOON", "draft before SOON", "draft after SOON"]) {
  test(`A late local miss leaves line 27, the next draft and one Esc intact (${order})`, async () => {
    const { page, before } = await working();
    const pending = await hold(page, "zebra crossing");
    assert.match(pending.body, /"reason":"nothing_found"/);
    if (order === "draft after SOON") {
      await pending.soon();
      await still(page);
    }
    await page.keyboard.type("t");
    await draft(page, "t");
    if (order === "draft before SOON") await pending.soon();
    await pending.deliver();
    if (order === "reply before SOON") await pending.soon();
    await still(page);
    await draft(page, "t");
    await page.keyboard.type("he next question");
    await draft(page, "the next question");
    const during = await work(page);
    const count = await answers(page).count();
    await page.keyboard.press("Escape");
    await still(page);
    const back = await work(page);
    console.log({ order, before: before.position, during: during.position, count,
      back: back.position, file: back.file, focus: back.focus, selection: back.selection });
    assert.equal(count, 0);
    assert.deepEqual(during.position, before.position);
    assert.equal(during.text, before.text);
    assert.equal(await said(page).textContent(), "");
    assert.equal(await field(page).inputValue(), "");
    await unchanged(page, before, true);
    clean(page);
    await page.context().close();
  });
}

test("An empty needs answer behind a new draft cannot move the camera or add a Back step", async () => {
  const { page, before } = await working();
  const camera = (await where(page)).view;
  const pending = await hold(page, "What needs me?");
  assert.match(pending.body, /Nothing in your projects needs you right now/);
  await page.keyboard.type("the next question");
  await field(page).evaluate(el => el.setSelectionRange(4, 8, "backward"));
  await pending.soon();
  await pending.deliver();
  const current = await where(page);
  assert.deepEqual([current.focus, current.caret, current.end], ["ask", 4, 8]);
  assert.equal(await field(page).evaluate(el => el.selectionDirection), "backward");
  assert.equal(current.view, camera);
  assert.equal(await answers(page).count(), 0);
  assert.equal(await said(page).textContent(), "");
  await unchanged(page, before);
  await page.keyboard.type("last");
  await draft(page, "the last question", 8);
  await page.keyboard.press("Escape");
  await still(page);
  await unchanged(page, before, true);
  assert.equal((await where(page)).view, camera);
  clean(page);
  await page.context().close();
});

test("A miss for the current question still returns directly to the selected file line", async () => {
  const { page, before } = await working();
  const pending = await hold(page, "zebra crossing");
  await pending.soon();
  await pending.deliver();
  await said(page).getByText(/^Nothing/).waitFor();
  assert.equal(await answers(page).count(), 0);
  await draft(page, "zebra crossing");
  await unchanged(page, before);
  await page.keyboard.press("Escape");
  await still(page);
  await unchanged(page, before, true);
  clean(page);
  await page.context().close();
});

for (const method of ["keyboard", "pointer"]) {
  test(`Cancel by ${method} still works after GIVES_UP and a late success stays dismissed`, async () => {
    const { page, before } = await working();
    const pending = await hold(page, "show my mail");
    assert.match(pending.body, /"type":"view"/);
    await pending.soon();
    await pending.timeout();
    await cancel(page).waitFor();
    await unchanged(page, before);
    if (method === "keyboard") {
      await page.keyboard.press("Tab");
      assert.ok(await cancel(page).evaluate(button => button === document.activeElement));
      await page.keyboard.press("Enter");
    } else {
      await cancel(page).click();
    }
    await pending.deliver();
    assert.equal(await answers(page).count(), 0);
    assert.equal(await said(page).textContent(), "");
    assert.equal(await field(page).inputValue(), "");
    await unchanged(page, before, true);
    clean(page);
    await page.context().close();
  });
}

test("Neither an old Cancel nor a superseded answer can take over a new submission", async () => {
  const { page } = await working();
  const old = await hold(page, "show my mail");
  await old.soon();
  const stale = await cancel(page).elementHandle();
  const next = await hold(page, "show my notes");
  await next.soon();
  await cancel(page).waitFor();
  await stale.evaluate(button => button.click());
  await old.timeout();
  await old.deliver();
  assert.equal(await answers(page).count(), 0);
  await draft(page, "show my notes");
  await cancel(page).waitFor();
  await next.deliver();
  await answers(page).getByTestId("view").waitFor();
  assert.equal(await answers(page).count(), 1);
  assert.equal(await field(page).inputValue(), "show my notes");
  clean(page);
  await page.context().close();
});

for (const fail of [true, false]) {
  test(`A late ${fail ? "failure keeps a retry" : "success opens"} without taking the draft`, async () => {
    const { page } = await working();
    const pending = await hold(page, "show my mail", fail);
    await page.keyboard.type("the next question");
    await pending.soon();
    await pending.deliver();
    const result = answers(page).getByTestId(fail ? "notice" : "view");
    await result.waitFor();
    if (fail) {
      await result.getByRole("button", { name: "Ask again" }).waitFor();
    }
    await draft(page, "the next question");
    assert.equal(await answers(page).count(), 1);
    clean(page);
    await page.context().close();
  });
}
