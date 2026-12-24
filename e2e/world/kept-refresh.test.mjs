// Run alone against a fresh sample world. The second window has never seen the original mail.
import assert from "node:assert/strict";
import { test } from "node:test";
import { browser, clean, first, open, ready, still, where } from "./window.mjs";

const question = "Who is waiting for me?";

function shown(view) {
  return view.evaluate(view => {
    const { left, top } = view.closest("[data-testid=thing]").style;
    return {
      id: view.dataset.viewId,
      at: [left, top],
      kept: view.querySelector("[data-testid=pin]").ariaPressed,
      headline: view.querySelector("h1").innerText,
      source: view.querySelector("footer .tail").innerText,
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
  const response = await saved;
  assert.ok(response.ok());
  // Which mail comes first depends on the local hour the sample store was seeded.
  const { title, evidence } = response.request().postDataJSON().view;
  const lead = evidence.records.find(record => record.id === evidence.parts[0].rows[0]);
  assert.equal(lead.opens.do, "show_item");
  const { id } = lead.opens;
  const mail = await page.evaluate(async id => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window") };
    const response = await fetch(`/api/item/${encodeURIComponent(id)}`, { headers });
    return (await response.json()).item;
  }, id);
  assert.equal(mail.id, id);
  assert.equal(mail.sample, true);
  assert.equal(mail.body.kind, "email");
  const subject = mail.title;
  const sender = mail.body.from.name;
  assert.deepEqual(evidence.mentions[0], { words: sender, record: lead.id });
  const original = await shown(answer);
  assert.equal(original.kept, "true");
  assert.equal(original.headline, title);
  assert.ok(original.headline.startsWith(`Sample data · ${sender} waits for your reply`));
  assert.match(original.source, / from sample mail$/);
  assert.ok(original.rows[0].includes(subject));
  assert.deepEqual(original.links, [sender, sender]);

  const letter = page.getByTestId("view").filter({ has: page.getByRole("heading", { name: subject }) });
  const remove = letter.getByTestId("delete");
  async function follow(link) {
    const opened = page.waitForRequest("**/api/ask");
    await link.click();
    assert.deepEqual((await opened).postDataJSON().ask, { type: "drill", target: { to: "item", id } });
    await remove.waitFor();
    await still(page);
    assert.equal(await letter.locator("footer .tail").innerText(), "Sample mail");
  }
  await follow(answer.locator("tbody tr:first-child button"));
  await page.keyboard.press("Escape");
  await remove.waitFor({ state: "detached" });
  await still(page);
  await follow(answer.locator("h1 button"));
  const requests = asked;
  // Begin a new question while the deletion is on its way.
  const gate = Promise.withResolvers();
  await page.route(`**/api/item/${encodeURIComponent(id)}`, async route => {
    await gate.promise;
    await route.continue();
  }, { times: 1 });
  await remove.click();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("next draft");
  await page.keyboard.press("ArrowLeft");
  gate.resolve();
  await remove.filter({ hasText: "Put it back" }).waitFor();
  await page.getByTestId("said").filter({ hasText: `Deleted ${subject}` }).waitFor({ state: "attached" });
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
  await fresh.getByTestId("said").filter({ hasText: `Brought back ${subject}` }).waitFor();
  await still(fresh);
  assert.deepEqual(await where(fresh), bin);
  assert.equal(asked, requests, "Refreshing the kept answer never asks again");
  assert.equal(missing.headline, question);
  assert.equal(missing.source, original.source);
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
