// Whoever writes the next question while an answer is still coming keeps every letter of it,
// and the caret. Needs a service with the sample's mail and a project that has changes.
//
//   node --test e2e/world/draft.test.mjs
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { agent, memory } from "./memory.mjs";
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
  // Release Ctrl before the first letter, or the browser gets Ctrl+T before K.
  if (opens) await page.keyboard.press("Control+k");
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
      if (process.env.SHOTS && after === 5 && !opens) {
        await page.screenshot({ path: `${process.env.SHOTS}/draft.png` });
      }

      // The answer came all the same, and they are in it when they are done.
      assert.equal(await answers(page).count(), 3);
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await inside(page), { at: 2, of: 3, seen: true });
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await inside(page), { at: 1, of: 2, seen: true });
      clean(page);
      await page.context().close();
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
  await page.context().close();
});

async function openFile(kept, prepare) {
  const page = await open(chrome, {
    hash: "#next",
    before: async page => {
      await kept.before(page);
      await prepare?.(page);
    },
  });
  await ready(page);
  await page.keyboard.press("1");
  await still(page);
  const name = await page.locator("[data-testid=place] button.w-work-change code").last().textContent();
  await page.keyboard.press("Control+p");
  await page.keyboard.type(name);
  await page.locator(".w-entry-file", { hasText: name.split("/").pop() }).first().click();
  return page;
}

for (const opens of [false, true]) {
  for (const after of [5, 40, 100]) {
    test(`A letter after a question about a file doesn't end up in the file, ${after} ms after Enter${opens ? " with Ctrl K" : ""}`, async () => {
      const lines = Array.from({ length: 80 }, (_, at) => `let hour_${at} = tide.at(${at});`);
      const page = await openFile(memory({ lines }));
      await page.locator(code).getByText("hour_7 ").first().click();
      await still(page);
      const file = () => page.evaluate(code => {
        const lines = document.querySelector(code);
        return { is: document.activeElement === lines, text: lines.textContent, at: lines.querySelector("[data-here]").textContent };
      }, code);
      const before = await file();
      assert.ok(before.is && before.at.includes("hour_7 "), "Somebody is in a line of the file");

      isWhole(await writeOn(page, "show my notes", after, opens));
      assert.equal((await file()).text, before.text);
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await inside(page), { at: 0, of: 1, seen: true });
      await page.keyboard.press("Escape");
      await still(page);
      assert.deepEqual(await file(), before);
      clean(page);
      await page.context().close();
    });
  }
}

test("A draft begun before the answer's first layout goes back to that answer, then to the file", async () => {
  // Let a key arrive between mounting the answer and knowing where it will stand.
  const page = await openFile(memory(), page => page.addInitScript(() => {
    window.ResizeObserver = class extends ResizeObserver {
      constructor(resize) {
        super((entries, observer) => {
          const frame = entries[0].target.closest("[data-testid=thing][data-loose]:not([data-placed])");
          if (frame && !window.placeAnswer) window.placeAnswer = () => resize(entries, observer);
          else resize(entries, observer);
        });
      }
    };
  }));
  await page.locator(code).click();
  await still(page);
  await page.keyboard.press("Control+Home");
  await page.keyboard.press("Shift+ArrowRight");
  const file = () => page.locator(code).evaluate(lines => [
    document.activeElement === lines, lines.textContent, getSelection().toString(),
  ]);
  const before = await file();
  assert.ok(before[0] && before[2].length);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("show my notes");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => !!window.placeAnswer);
  await selectDraft(page);
  await page.evaluate(() => window.placeAnswer());
  await still(page);
  await selected(page);
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await inside(page), { at: 0, of: 1, seen: true });
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await file(), before);
  clean(page);
  await page.context().close();
});

async function selectDraft(page) {
  await page.keyboard.press("Control+k");
  await page.keyboard.type(draft);
  await page.getByTestId("ask").evaluate(field => field.setSelectionRange(4, 8, "backward"));
}

async function selected(page, focused = true) {
  const now = await page.getByTestId("ask").evaluate(field => [
    document.activeElement === field, field.value, field.selectionStart, field.selectionEnd, field.selectionDirection,
  ]);
  assert.deepEqual(now, [focused, draft, 4, 8, "backward"]);
}

test("The empty prompt is the same at rest and open, and disappears behind a draft", async () => {
  const page = await overview();
  const input = page.getByRole("combobox", { name: "Ask AkashOS", exact: true });
  const empty = async () => {
    assert.equal(await input.getAttribute("placeholder"), "Ask AkashOS or search");
    assert.ok(await input.evaluate(field => field.matches(":placeholder-shown")));
  };
  await empty();
  await page.keyboard.press("Control+k");
  assert.equal(await page.locator(".w-ask[data-open]").count(), 1);
  await empty();
  await selectDraft(page);
  await selected(page);
  assert.ok(!await input.evaluate(field => field.matches(":placeholder-shown")));
  await page.keyboard.press("Escape");
  await empty();
  clean(page);
  await page.context().close();
});

test("Esc enters the latest answer if the draft began after layout but before focus", async () => {
  const page = await overview();
  await ask(page, "show my mail");
  await page.evaluate(() => {
    const focus = HTMLElement.prototype.focus;
    window.releaseFocus = () => { HTMLElement.prototype.focus = focus; };
    HTMLElement.prototype.focus = function (...args) {
      if (!this.closest("[data-loose]")) focus.apply(this, args);
    };
  });
  await ask(page, "show my notes");
  await selectDraft(page);
  await page.evaluate(() => window.releaseFocus());
  await still(page);
  await selected(page);
  await page.keyboard.press("Escape");
  await still(page);
  assert.deepEqual(await inside(page), { at: 1, of: 2, seen: true });
  clean(page);
  await page.context().close();
});

for (const [key, focus] of [["F1", ".w-keys"], ["F8", "[data-testid=offer]"]]) {
  test(`${key} still works in a draft and leaves the words and selection alone`, async () => {
    const page = await open(chrome);
    await ready(page);
    await selectDraft(page);
    await page.keyboard.press(key);
    await still(page);
    assert.equal(await page.locator(`${focus}:focus`).count(), 1);
    await selected(page, false);
    await page.keyboard.press("Escape");
    await still(page);
    await selected(page);
    await page.keyboard.type("last");
    assert.equal(await page.getByTestId("ask").inputValue(), "The last question");
    clean(page);
    await page.context().close();
  });
}

test("A file that arrives late and an agent that finishes leave a selection alone", async () => {
  const kept = memory();
  const read = Promise.withResolvers();
  const release = Promise.withResolvers();
  const page = await openFile(kept, page => page.route("**/api/live/read", async route => {
    read.resolve();
    await release.promise;
    await route.fallback();
  }));
  await read.promise;
  try {
    await selectDraft(page);
  } finally {
    release.resolve();
  }
  await page.locator(`${code}:not([aria-busy])`).waitFor();
  await still(page);
  await selected(page);
  await kept.appear(page, [agent(kept.place, "Juniper", "applied", "The lamp turns on at dusk.")]);
  await page.locator(things).filter({ hasText: "Juniper" }).first().waitFor();
  await still(page);
  await selected(page);
  await page.keyboard.type("first");
  assert.equal(await page.getByTestId("ask").inputValue(), "The first question");
  clean(page);
  await page.context().close();
});

test("Settings cannot refocus itself over a new draft", async () => {
  const page = await overview();
  await page.keyboard.press("Control+,");
  await selectDraft(page);
  await page.locator('[data-testid=thing][data-id=settings]').waitFor();
  await still(page);
  await selected(page);
  clean(page);
  await page.context().close();
});
