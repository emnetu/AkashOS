// Run alone against a fresh sample world. The second window has never seen the original mail.
import assert from "node:assert/strict";
import { test } from "node:test";
import { browser, clean, first, open, ready, still, where } from "./window.mjs";

const question = "Who is waiting for me?";
const subject = "Final headcount for Kura Hall";

function shown(view) {
  return view.evaluate(view => {
    const { left, top } = view.closest("[data-testid=thing]").style;
    return {
      id: view.dataset.viewId,
      at: [left, top],
      kept: view.querySelector("[data-testid=pin]").ariaPressed,
      headline: view.querySelector("h1").innerText,
      rows: Array.from(view.querySelectorAll("tbody tr"), row => row.innerText),
      links: Array.from(view.querySelectorAll("h1 button, tbody tr:first-child button"), b => b.innerText),
    };
  });
}

test("A kept answer loses deleted mail and its links, and a fresh window puts them back from the bin", async t => {
  const chrome = await browser();
  t.after(() => chrome.close());
  let asked = 0;
  let reads = 0;
  async function desk() {
    const page = await open(chrome, { hash: "#next", before: first });
    await ready(page);
    await still(page);
    page.on("request", request => {
      if (request.url().endsWith("/api/ask")) asked++;
      if (request.url().endsWith("/api/canvas") && request.method() === "GET") reads++;
    });
    return page;
  }

  const page = await desk();
  await page.keyboard.press("Control+k");
  await page.keyboard.type(question);
  await page.keyboard.press("Enter");
  const answer = page.getByTestId("view").filter({ hasText: question });
  const pin = answer.getByTestId("pin");
  await pin.waitFor();
  await still(page);
  const saved = page.waitForResponse("**/api/canvas/*");
  await pin.click();
  assert.ok((await saved).ok());
  const original = await shown(answer);
  assert.equal(original.kept, "true");
  assert.ok(original.rows[0].includes(subject));
  assert.deepEqual(original.links, ["Kenji Mori", "Kenji Mori"]);

  await answer.locator("h1 button").click();
  const letter = page.getByTestId("view").filter({ has: page.getByRole("heading", { name: subject }) });
  const remove = letter.getByTestId("delete");
  await remove.waitFor();
  await still(page);
  const requests = asked;
  // Begin a new question while the deletion is on its way.
  const gate = Promise.withResolvers();
  await page.route("**/api/item/*", async route => {
    await gate.promise;
    await route.continue();
  }, { times: 1 });
  await remove.click();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("next draft");
  await page.keyboard.press("ArrowLeft");
  gate.resolve();
  await remove.filter({ hasText: "Put it back" }).waitFor();
  await page.getByTestId("said").filter({ hasText: "Deleted Final headcount" }).waitFor({ state: "attached" });
  await still(page);
  assert.equal(await page.getByTestId("ask").inputValue(), "next draft");
  const { focus, caret, end } = await where(page);
  assert.deepEqual([focus, caret, end], ["ask", 9, 9]);
  const deleted = await shown(answer);
  const afterDelete = reads;
  clean(page);
  await page.context().close();

  const fresh = await desk();
  await fresh.keyboard.press("Control+h");
  await fresh.getByRole("button", { name: /^Bin:/ }).click();
  const restore = fresh.getByRole("button", { name: /Put it back in your mail/ });
  await restore.waitFor();
  await still(fresh);
  const kept = fresh.getByTestId("view").filter({ hasText: question });
  const missing = await shown(kept);
  const bin = await where(fresh);
  await restore.click();
  await fresh.getByTestId("said").filter({ hasText: "Brought back Final headcount" }).waitFor();
  await still(fresh);
  assert.deepEqual(await where(fresh), bin);
  assert.equal(asked, requests, "Refreshing the kept answer never asks again");
  assert.equal(missing.headline, question);
  assert.match(missing.rows[0], /This was deleted/);
  assert.deepEqual(missing.links, []);
  assert.deepEqual(missing.rows.slice(1), original.rows.slice(1));
  assert.deepEqual({ deleted, restored: await shown(kept) }, { deleted: missing, restored: original });
  assert.deepEqual([afterDelete, reads], [1, 2], "One canvas read for each change");

  const forgotten = fresh.waitForResponse("**/api/canvas/*");
  await kept.getByTestId("pin").click();
  assert.ok((await forgotten).ok());
  clean(fresh);
});
