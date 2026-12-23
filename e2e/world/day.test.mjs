import assert from "node:assert/strict";
import test from "node:test";
import { withChrome, withPage } from "../browser.mjs";
import { openReview } from "../day-practice.mjs";
import { halfName, word } from "../day-project.mjs";
import { terminal, whySlow } from "../day-system.mjs";
import { find } from "../day-work.mjs";
import { checkStep } from "../day.mjs";

test("Find keeps the mode and waits for the last batch and warning before paging", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`
      <button onclick="start(this, 'file ')">Find a file</button>
      <button onclick="start(this, 'find ')">Find in files</button>
      <input role="combobox" aria-label="Ask">
      <textarea aria-label="timetable.rs" hidden></textarea>
      <div role="group" aria-label="Matches in project"><div role="status"></div></div>
      <div role="listbox"></div>
      <button hidden onclick="list.textContent = ''; add('b.rs:8:1 ${word}')">Next PgDn</button>
      <script>
        const input = document.querySelector("input");
        const list = document.querySelector("[role=listbox]");
        const count = document.querySelector("[role=status]");
        function start(button, prefix) {
          input.setAttribute("aria-label", button.innerText);
          input.value = prefix;
          input.focus();
        }
        function add(text) {
          const option = document.createElement("div");
          option.role = "option";
          option.textContent = text;
          list.append(option);
          return option;
        }
        input.oninput = () => {
          if (input.value === "file ${halfName}") {
            add("timetable.rs").onclick = () => {
              document.querySelector("textarea").hidden = false;
              list.textContent = "";
            };
          }
          if (input.value === "find ${word}") {
            count.textContent = "1 matching line";
            add("a.rs:3:1 ${word}");
            setTimeout(() => {
              count.textContent = "2 matching lines";
              document.querySelector("button[hidden]").hidden = false;
              setTimeout(() => count.textContent += ". There may be more.", 100);
            }, 150);
          }
        };
      </script>`);
    const pages = [];
    await find({
      page, repo: { lines: ["a.rs:3", "b.rs:8"] },
      probe: async () => ({ matches: 2, files: 2, textPartial: true }), confirm: read => read(),
      photo: async name => {
        if (name.startsWith("word")) {
          assert.match(await page.getByRole("status").innerText(), /There may be more/);
          pages.push(await page.getByRole("option").innerText());
        }
      },
    });
    assert.deepEqual(pages, [`a.rs:3:1 ${word}`, `b.rs:8:1 ${word}`]);
  }), { checkGraphics: false }));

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

test("a file or search hit containing the exact system answer is not an explanation", () =>
  withChrome(browser => withPage(browser, async page => {
    const explanation = "Usage readings are unavailable on Windows.";
    await page.setContent(`<input aria-label="Ask">
      <div role="textbox" aria-readonly="true"><span>The terminal needs Linux.</span></div>
      <div role="listbox"><div role="option">${explanation}</div></div>
      <div role="status">This window can't answer questions yet.</div>`);
    for (const action of [terminal, whySlow]) {
      const row = {};
      await checkStep(row, confirm => action({ page, confirm, photo: async () => {} }), () => explanation);
      assert.equal(row.status, "service only");
    }
  }), { checkGraphics: false }));
