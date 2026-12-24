// Use a fresh sample world. The last entry in each daily series is today.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { browser, clean, first, open, ready, still } from "./window.mjs";

test("Preorder revenue this month starts on the first, and the last 30 days include today", async t => {
  const file = new URL("../../crates/akash-fs/seed/world/metrics.json", import.meta.url);
  const metrics = JSON.parse(await readFile(file, "utf8"));
  const { daily } = metrics.find(item => item.id === "metric-revenue").body;
  const chrome = await browser();
  t.after(() => chrome.close());
  let boot;
  const page = await open(chrome, {
    hash: "#next",
    before(page) {
      boot = page.waitForResponse("**/api/boot?*").then(response => response.json());
      return first(page);
    },
  });
  await ready(page);
  const today = new Date((await boot).now_ms);
  const month = today.toLocaleString("en-US", { month: "long" });

  // On the 30th the totals really are equal. Check the period as well as the dollars.
  for (const [question, days, period] of [
    ["What's our total preorder revenue this month?", today.getDate(), month],
    ["Preorder revenue in the last 30 days", 30, "the last 30 days"],
  ]) {
    const total = daily.slice(-days).reduce((sum, amount) => sum + amount, 0);
    const views = page.getByTestId("view");
    const next = views.nth(await views.count());
    await page.keyboard.press("Control+k");
    await page.getByTestId("ask").fill(question);
    await page.keyboard.press("Enter");
    await next.waitFor();
    await still(page);
    assert.equal(await next.getAttribute("data-provenance"), "local");
    const headline = (await next.locator("h1").innerText()).replaceAll("\u00a0", " ");
    const amount = `$${total.toLocaleString("en-US")}`;
    const ending = days === 1 ? ", and that’s only today." : ".";
    assert.equal(headline, `${amount} of preorder revenue in ${period} so far${ending}`, question);
  }
  clean(page);
});
