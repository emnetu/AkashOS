// Set WORLD_ORIGIN, WORLD_SERVICE, WORLD_DATA and WORLD_KEYS for an isolated sample world.
// Each case changes one task and the library reminder, then undoes both.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { browser, clean, first, open, ready, still } from "./window.mjs";

let chrome;
before(async () => { chrome = await browser(); });
after(() => chrome?.close());

function api(page, path, body) {
  return page.evaluate(async ({ path, body }) => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window") };
    const options = { headers };
    if (body !== undefined) {
      headers["content-type"] = "application/json";
      options.method = "POST";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(path, options);
    if (!response.ok) throw new Error(`${path} returned ${response.status}`);
    return response.json();
  }, { path, body });
}

async function ask(page, question) {
  await ready(page);
  await page.keyboard.press("Control+k");
  await page.getByTestId("ask").fill(question);
  const reply = page.waitForResponse("**/api/ask");
  await page.keyboard.press("Enter");
  const response = await reply;
  const events = (await response.text()).trim().split("\n").map(line => JSON.parse(line));
  const view = events.find(event => event.type === "view")?.view;
  assert.ok(view, `Expected an answer to “${question}”`);
  assert.equal(view.request, question);
  const answer = page.locator(`[data-testid=view][data-view-id="${view.id}"]`);
  await answer.waitFor();
  await still(page);
  assert.equal(await answer.getAttribute("data-provenance"), "local");
  const offset = response.request().postDataJSON().utc_offset_min * 60_000;
  return { answer, items: view.cards.flatMap(card => card.items), now: view.created_ms, offset };
}

async function shown(answer) {
  return {
    words: await answer.locator("h1, .w-answer-says").allInnerTexts(),
    tasks: await answer.getByRole("checkbox").evaluateAll(boxes => boxes.map(box => {
      const row = box.closest("tr");
      return { id: row.dataset.itemId, checked: box.ariaChecked, text: row.innerText };
    })),
  };
}

// The sample uses the window's current offset throughout, even across a clock change.
async function completion(row, words, original, now, offset) {
  const day = new Date(now + offset);
  day.setUTCDate(day.getUTCDate() - 7);
  day.setUTCHours(9, 10, 0, 0);
  assert.equal(original.updated_ms, day.getTime() - offset);
  const month = day.toLocaleString("en-US", { month: "long", timeZone: "UTC" });
  const date = day.getUTCDate();
  assert.equal(await row.locator('[data-name="Done"]').innerText(), `${date} ${month.slice(0, 3)}`);
  assert.deepEqual(words, [
    `“Choose the final six with Ines” was done on ${date} ${month}.`,
    "The last of three finished tasks.",
  ]);
}

const cases = [
  { question: "finished tasks", id: "todo-final-six", done: true },
  { question: "What do I need for Tokyo?", id: "todo-passport-photo", done: false },
];

async function undoTask(page, { question, id, done }, way) {
  const read = async id => (await api(page, `/api/item/${id}`)).item;
  const original = await read(id);
  assert.ok(original.sample);
  assert.equal(original.body.done, done);
  assert.ok(original.body.due_ms);

  const mail = await read("email-library-loans");
  assert.ok(mail.sample && mail.body.unread);
  const earlier = await api(page, `/api/item/${mail.id}/act`, { action: "set_read", read: true });
  let pending;
  try {
    assert.equal(earlier.item.body.unread, false);
    const { answer, items, now, offset } = await ask(page, question);
    assert.deepEqual(items.find(item => item.id === id), original);
    const row = answer.locator(`tr[data-item-id="${id}"]`);
    const box = row.getByRole("checkbox", { name: original.title, exact: true });
    await page.keyboard.press("ArrowDown");
    await box.and(page.locator(":focus")).waitFor();
    await still(page);
    assert.equal(await box.isChecked(), done);
    const before = await shown(answer);
    const position = await row.boundingBox();
    if (done) await completion(row, before.words, original, now, offset);
    else {
      assert.equal(before.tasks.length, 6);
      assert.match(before.words[1], /^Six tasks with (one|two|three) overdue, /);
      assert.equal(await row.locator('[data-name="Due"]').innerText(), "2 days late");
    }

    const saved = page.waitForResponse(`**/api/item/${id}/act`);
    await page.keyboard.press("Space");
    const acted = await (await saved).json();
    pending = acted.change;
    assert.equal(acted.item.body.done, !done);
    assert.equal(acted.item.body.due_ms, original.body.due_ms);
    const said = page.getByTestId("said");
    await said.getByText(`${done ? "Not done" : "Done"}: ${original.title}`, { exact: true }).waitFor();
    assert.equal(await box.isChecked(), !done);
    assert.ok(await box.evaluate(box => box === document.activeElement));
    assert.deepEqual(await read(id), acted.item);
    const changed = await shown(answer);
    if (done) {
      assert.deepEqual(changed.words, [
        "“Choose the final six with Ines” is open again.", "Two of three are done.",
      ]);
      assert.equal(await row.locator('[data-name="Done"]').innerText(), "Open again");
    } else {
      assert.equal(changed.words[0], `“${original.title}” is done.`);
      assert.match(changed.words[1], /^Five tasks(,| with (one|two) overdue,) /);
      assert.equal(await row.locator('[data-name="Due"]').innerText(), "Done");
    }

    const undo = page.waitForResponse("**/api/history/*/undo");
    if (way === "Ctrl Z") await page.keyboard.press("Control+z");
    else await said.getByRole("button", { name: /^Undo\b/ }).click();
    const outcome = await (await undo).json();
    assert.equal(outcome.outcome, "done");
    assert.equal(outcome.undone.seq, acted.change);
    pending = null;
    assert.deepEqual(outcome.now.item, original);
    assert.deepEqual(await read(id), original);
    assert.deepEqual(await read(mail.id), earlier.item);
    await still(page);
    assert.ok(await box.evaluate(box => box === document.activeElement), "Focus returns to the box");
    assert.deepEqual(await shown(answer), before);
    assert.deepEqual(await row.boundingBox(), position);

    await page.reload();
    const fresh = await ask(page, question);
    assert.deepEqual(fresh.items.find(item => item.id === id), original);
    assert.deepEqual(await shown(fresh.answer), before);
    assert.deepEqual(await read(id), original);
    assert.deepEqual(await read(mail.id), earlier.item);
    clean(page);
  } finally {
    // A failed check between Space and Undo must not spoil the next case.
    if (pending) await api(page, `/api/history/${pending}/undo`, null);
    const restored = await api(page, `/api/history/${earlier.change}/undo`, null);
    assert.deepEqual(restored.now.item, mail, "The earlier change is still independently undoable");
  }
}

for (const [width, height, calm] of [[1920, 1080, false], [1440, 900, true]]) {
  for (const task of cases) {
    for (const way of ["Ctrl Z", "Undo button"]) {
      test(`${way} restores one task in “${task.question}” and leaves the earlier change alone at ${width}`, async t => {
        const page = await open(chrome, {
          hash: "#next", width, height, calm,
          async before(page) {
            if (calm) await page.emulateMedia({ colorScheme: "dark" });
            await first(page);
          },
        });
        t.after(() => page.context().close());
        await ready(page);
        if (calm) await page.locator('html[data-mode="dark"][data-calm="true"]').waitFor();
        await undoTask(page, task, way);
      });
    }
  }
}
