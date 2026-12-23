import assert from "node:assert/strict";
import test from "node:test";
import { withChrome, withPage } from "../browser.mjs";
import { openReview } from "../day-practice.mjs";
import { terminal } from "../day-system.mjs";
import { checkStep } from "../day.mjs";

test("review uses the answer receipt, then the flag, never an off-camera project heading", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`
      <section aria-label="AkashOS-day" style="transform: translateX(-3000px)">
        <button>Review it</button>
      </section>
      <button>1 needs you F8</button>
      <section aria-label="What became of your answer">
        <button>Review the result</button>
      </section>`);
    const receipt = page.getByRole("button", { name: "Review the result" });
    const flag = page.getByRole("button", { name: /F8/ });
    await openReview(page);
    assert(await receipt.evaluate(button => button === document.activeElement));
    await receipt.evaluate(button => button.remove());
    await openReview(page);
    assert(await flag.evaluate(button => button === document.activeElement));
    await flag.evaluate(button => button.remove());
    await assert.rejects(openReview(page), /in sight/);
  }), { checkGraphics: false }));

test("a general refusal or unrelated terminal label is not the Windows explanation", () =>
  withChrome(browser => withPage(browser, async page => {
    for (const [text, status] of [
      ["The terminal needs Linux.", "works"],
      ["No terminal selected.", "service only"],
      ["Use the Linux terminal.", "service only"],
    ]) {
      await page.setContent(`<input aria-label="Ask"><p>${text}</p>
        <div role="status">This window can't answer questions yet.</div>`);
      const row = {};
      await checkStep(row, confirm => terminal({ page, confirm, photo: async () => {} }), () => "No worker.");
      assert.equal(row.status, status, text);
    }
  }), { checkGraphics: false }));
