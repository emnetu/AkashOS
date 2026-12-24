// Needs a service with a project. Only this window sees the folder and its file.
import assert from "node:assert/strict";
import test from "node:test";
import { memory } from "./memory.mjs";
import { browser, clean, open, ready, still } from "./window.mjs";

const explanation = "This folder has no Git repository.";

test("The Code stop explains a folder without Git until a file opens and again on return", async t => {
  const chrome = await browser();
  t.after(() => chrome.close());
  const kept = memory();
  const page = await open(chrome, {
    hash: "#next", width: 1600, height: 1000,
    before: async page => {
      await kept.before(page);
      await page.route("**/api/live/repository", route => route.fulfill({
        status: 404, json: { message: explanation },
      }));
      await page.route("**/api/live/search", route => route.fulfill({ json: {
        matches: [{ kind: "name", path: "README.md", score: 100, positions: [], private: false }],
        cursor: null, partial: false,
      } }));
      await page.route("**/api/live/read", route => route.fulfill({ json: {
        text: "Meet at the copper gate.\n", revision: "",
      } }));
    },
  });
  await ready(page);
  await page.getByTestId("place-card").getByText(explanation, { exact: true }).waitFor();
  const code = page.locator('[data-testid=thing][data-id="code"]');
  async function checkStop() {
    await still(page);
    await page.keyboard.press("ArrowDown");
    await page.locator('[data-id="code"]:focus').waitFor();
    await still(page);
    const brief = code.getByRole("region", { name: "What changed" });
    assert.equal(await brief.innerText(), explanation);
    assert.ok(await brief.getByText(explanation, { exact: true }).isVisible());
  }

  await page.keyboard.press("1");
  await checkStop();
  await page.keyboard.press("Control+p");
  await page.getByTestId("ask").fill("file README.md");
  await page.keyboard.press("Enter");
  await code.locator(".w-work-lines:focus").getByText("Meet at the copper gate.").waitFor();
  assert.equal(await code.getByText(explanation).count(), 0);

  await code.getByRole("button", { name: "Close README.md" }).click();
  await page.keyboard.press("0");
  await still(page);
  await page.keyboard.press("Enter");
  await checkStop();
  clean(page);
});
