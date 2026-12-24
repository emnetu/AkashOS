// Whoever writes the next question while an answer is still coming keeps every letter of it,
// and the caret. Needs a service with the sample's mail and a project that has changes.
//
//   node --test e2e/world/draft.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { memory } from "./memory.mjs";
import { browser, clean, leave, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
afterEach(test => leave(chrome, test));
after(() => chrome?.close());

const draft = "The next question";
const things = "[data-testid=thing]";
const code = ".w-work-lines";
const answers = page => page.locator(`${things} .w-answer-body`);

async function overview(options) {
  const page = await open(chrome, { hash: "#next", ...options });
  await ready(page);
  await page.keyboard.press("0");
  await still(page);
  return page;
}

async function ask(page, words) {
  const before = await answers(page).count();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.keyboard.press("Enter");
  await answers(page).nth(before).waitFor();
  await still(page);
}

/// Asks, and begins the next question so many milliseconds after `Enter`. A key goes out at its
/// time, whether or not the window is done with the one before. Gives the field after every
/// letter, and all that took the focus from it.
async function writeOn(page, words, after, opens) {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(words);
  await page.evaluate(() => {
    const field = document.querySelector("[data-testid=ask]");
    const notes = (window.notes = []);
    field.addEventListener("input", () => {
      const { value, selectionStart: from, selectionEnd: to } = field;
      notes.push(`${value.slice(0, from)}[${value.slice(from, to)}]${value.slice(to)}`);
    });
    field.addEventListener("blur", () => {
      if (notes.length > 0) notes.push("The caret is gone");
    });
  });
  const keys = [page.keyboard.press("Enter")];
  await wait(after);
  if (opens) keys.push(page.keyboard.press("Control+k"));
  for (const letter of draft) {
    keys.push(page.keyboard.press(letter === " " ? "Space" : letter));
    await wait(70);
  }
  await Promise.all(keys);
  await still(page);
  await page.waitForTimeout(400);
  const now = await page.evaluate(() => {
    const field = document.querySelector("[data-testid=ask]");
    return [document.activeElement === field, field.value, field.selectionStart, field.selectionEnd];
  });
  return { notes: await page.evaluate(() => window.notes), now };
}

function isWhole({ notes, now }) {
  assert.deepEqual(notes, [...draft].map((_, at) => `${draft.slice(0, at + 1)}[]`));
  assert.deepEqual(now, [true, draft, draft.length, draft.length]);
}

/// The answer that somebody is in: which one it is, and whether they see where it begins.
function inside(page) {
  return page.evaluate(things => {
    const all = [...document.querySelectorAll(`${things}[data-loose]`)];
    const at = all.findIndex(one => one.contains(document.activeElement));
    const { left, top } = all[at]?.getBoundingClientRect() ?? { left: -1, top: -1 };
    return { at, of: all.length, seen: left >= 0 && top >= 0 && left < innerWidth && top < innerHeight };
  }, things);
}

for (const opens of [false, true]) {
  for (const after of [5, 40, 100]) {
    test(`No answer takes a letter of the next question, ${after} ms after Enter${opens ? " with Ctrl K" : ""}`, async () => {
      const page = await overview();
      await ask(page, "show my mail");
      await ask(page, "what is on my list");
      isWhole(await writeOn(page, "show my notes", after, opens));

      // The answer came all the same, and they are in it when they are done.
      assert.equal(await answers(page).count(), 3);
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await inside(page), { at: 2, of: 3, seen: true });
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await inside(page), { at: 1, of: 2, seen: true });
      clean(page);
    });
  }
}

test("The next question can be asked at once, and Esc leads back through both answers", async () => {
  const page = await overview();
  await ask(page, "show my mail");
  isWhole(await writeOn(page, "show my notes", 5, false));
  await page.keyboard.press("Enter");
  await answers(page).nth(2).waitFor();
  await still(page);
  assert.deepEqual(await inside(page), { at: 2, of: 3, seen: true });
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await inside(page), { at: 1, of: 2, seen: true });
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await inside(page), { at: 0, of: 1, seen: true });
  clean(page);
});

for (const after of [5, 40]) {
  test(`A letter after a question about a file doesn't end up in the file, ${after} ms after Enter`, async () => {
    const lines = Array.from({ length: 80 }, (_, at) => `let hour_${at} = tide.at(${at});`);
    const kept = memory({ lines });
    const page = await open(chrome, { hash: "#next", before: kept.before });
    await ready(page);
    await page.locator(`[data-testid="place-card"][data-id="${kept.project}"] button`).first().click();
    const name = await page.locator("[data-testid=place] button.w-work-change code").last().textContent();
    await page.keyboard.press("Control+p");
    await page.keyboard.type(name);
    await page.locator('[data-testid="entry"][aria-selected="true"]', { hasText: name.split("/").pop() }).waitFor();
    await page.keyboard.press("Enter");
    await page.locator(code).getByText("hour_7 ").first().click();
    await still(page);
    const file = () => page.evaluate(code => {
      const lines = document.querySelector(code);
      return { is: document.activeElement === lines, text: lines.textContent, at: lines.querySelector("[data-here]").textContent };
    }, code);
    const before = await file();
    assert.ok(before.is && before.at.includes("hour_7 "), "Somebody is in a line of the file");

    isWhole(await writeOn(page, "show my notes", after, false));
    assert.equal((await file()).text, before.text);
    await page.keyboard.press("Escape");
    await still(page);
    assert.deepEqual(await inside(page), { at: 0, of: 1, seen: true });
    await page.keyboard.press("Escape");
    await still(page);
    assert.deepEqual(await file(), before);
    clean(page);
  });
}
