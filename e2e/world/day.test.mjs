import assert from "node:assert/strict";
import test from "node:test";
import { withChrome, withPage } from "../browser.mjs";
import { openReview, practiceReceipt, readChanges, reviewChoice, startPractice } from "../day-practice.mjs";
import { file, halfName, projectName, word } from "../day-project.mjs";
import { checkSupportingLine } from "../day-question.mjs";
import { bringBack, openNote, restartWindow, terminal, whySlow } from "../day-system.mjs";
import { crowdedPanels, requireContent, textInSight, use } from "../day-ui.mjs";
import { compare, edits, find, pauseLine, previewTitleInSight } from "../day-work.mjs";
import { checkStep } from "../day.mjs";

function pageSearch(status) {
  return withChrome(browser => withPage(browser, async page => {
    await page.setContent(`
      <button onclick="start(this, 'file ')">Find a file</button>
      <button onclick="start(this, 'find ')">Find in files</button>
      <input role="combobox" aria-label="Ask">
      <article data-testid="world">timetable.rs<textarea aria-label="timetable.rs" hidden></textarea></article>
      <button onclick="list.textContent = ''">Next file F6</button>
      <div role="group" aria-label="Matches in ${projectName}"><div role="status"></div>
        <span id="range"></span>
        <button hidden onclick="next()">Next <kbd>PgDn</kbd></button>
      </div>
      <div role="listbox"></div>
      <script>
        const input = document.querySelector("input");
        const list = document.querySelector("[role=listbox]");
        const count = document.querySelector("[role=status]");
        const range = document.getElementById("range");
        function next() {
          range.textContent = "2-2 of 2";
          list.textContent = "";
          add("b.rs:8:1 ${word}");
        }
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
            count.textContent = "${status === "2 matching lines" ? "1 matching line" : status}";
            add("a.rs:3:1 ${word}");
            setTimeout(() => {
              count.textContent = "${status}";
              range.textContent = "1-1 of 2";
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
  }), { checkGraphics: false });
}

test("Find keeps the mode and waits for the last batch and warning before paging", () =>
  pageSearch(`In ${projectName}`));
test("Find still checks the older status with a line count", () => pageSearch("2 matching lines"));

test("Find checks the actual rows without paging and rejects a wrong range, missing page or repeated line", () =>
  withChrome(browser => withPage(browser, async page => {
    const check = async (range, lines) => {
      await page.setContent(`
        <input role="combobox" aria-label="Find a file" value="file ">
        <button>timetable.rs</button>
        <article data-testid="world">timetable.rs<textarea aria-label="timetable.rs"></textarea></article>
        <input role="combobox" aria-label="Find in files" value="find ">
        <div role="group" aria-label="Matches in another project"><span>1-2 of 2</span><button>Next</button></div>
        <div role="group" aria-label="Matches in ${projectName}">
          <span role="status">In ${projectName}</span><span>${range}</span>
        </div>
        <div role="listbox">${lines.map(path => `<div role="option">${path}:1 ${word}</div>`).join("")}</div>`);
      return find({
        page, repo: { lines: ["a.rs:3", "b.rs:8"] },
        probe: async () => ({ matches: 2, files: 2 }), confirm: read => read(), photo: async () => {},
      });
    };
    const both = ["a.rs:3", "b.rs:8"];
    assert.match(await check("", both), /on all 2 lines/);
    await assert.rejects(check("1-2 of 20", both), /Wrong search range/);
    await assert.rejects(check("1-1 of 2", ["a.rs:3"]), /No visible .*b\.rs:8/);
    await assert.rejects(check("", ["a.rs:3", "a.rs:3"]), /different matching line/);
    await assert.rejects(check("", [...both, "other.rs:4"]), /Wrong number of search rows/);
  }), { checkGraphics: false }));

test("returning to a wrapped editable region must restore the draft, scroll and exact caret", () =>
  withChrome(browser => withPage(browser, async page => {
    const line = "const total = columns.length;";
    const lines = [...Array(30).fill("row"), "", line, "word ".repeat(24), "}"];
    const rows = lines.map(text => `<div>${text || "<br>"}</div>`).join("");
    await page.setContent(`<div role="textbox" aria-label="timetable.rs" contenteditable
      style="height:120px; width:320px; overflow:auto; font:14px monospace; white-space:pre-wrap"><div>${rows}</div></div>`);
    const saved = await pauseLine({ page, probe: async () => ({ text: lines.join("\n") }) });
    assert.equal(saved.location, `timetable.rs:32:${Math.floor(line.length / 2) + 2}`);
    await saved.same();
    await page.keyboard.press("ArrowLeft");
    await assert.rejects(saved.same(), /caret/);
  }), { checkGraphics: false }));

test("comparison in a file checks both numbered changes and scrolls to read the clipped end", () =>
  withChrome(browser => withPage(browser, async page => {
    const repo = { original: "/// The hours are shown in the same order for all of the days of the week." };
    const { incoming, draft } = edits(repo.original);
    await page.setContent(`
      <button>Compare</button>
      <div aria-label="Changes since the last commit"><article>
        <h3>${file}</h3>
        <div style="overflow:auto;width:400px;white-space:pre">
          <button><span title="Before">1</span><b>-</b><code>${repo.original}</code></button>
          <button><span title="After">1</span><b>+</b><code>${incoming.line}</code></button>
        </div>
      </article></div>`);
    const photos = [];
    const check = () => compare({ page, repo, confirm: async () => {}, photo: name => photos.push(name) });
    await check();
    assert.deepEqual(photos, ["changes", "changes-end"]);
    await page.getByRole("code").last().evaluate((el, text) => { el.textContent = text; }, draft.line);
    await assert.rejects(check(), /Wrong lines/);
  }), { checkGraphics: false }));

test("The cited declaration must appear once on the right line among the finding's context", () =>
  withChrome(browser => withPage(browser, async page => {
    const source = "<b>const</b> WORKDAY: (i64, i64) = (9, 17);";
    const line = (number, code, current = false) => `
      <li ${current ? 'aria-current="location"' : ""}>
        <span aria-hidden="true">${number}</span> <code>${code}</code>
      </li>`;
    const cited = line(42, source, true);
    const check = async (excerpt, style = "") => {
      await page.setContent(`
        <style>${style}</style>
        <ul>
          <li><q>Another finding.</q><ol start="42">${cited}</ol></li>
          <li><q>WORKDAY fixes the minimum range.</q><ol start="41">${excerpt}</ol></li>
        </ul>`);
      const row = page.getByRole("listitem").filter({ hasText: "WORKDAY fixes the minimum range." });
      await checkSupportingLine(row, 42);
    };
    const context = line(41, "// Hours") + cited + line(43, "") + line(44, "// Next");
    await check(context);
    await check(cited, "li:only-child > span { display: none }");
    await assert.rejects(check(line(42, source.replace("17", "18"), true)), /one exact WORKDAY/);
    await assert.rejects(check(line(42, `// ${source}`, true)), /one exact WORKDAY/);
    await assert.rejects(check(context + line(45, source)), /one exact WORKDAY/);
    await assert.rejects(check(line(142, source, true)), /Wrong line number/);
    await assert.rejects(check(line(41, "// Hours", true) + line(42, source)), /must be the cited line/);
    await assert.rejects(check(context, "code { display: none }"), /out of sight/);
    await assert.rejects(check(context, "code { position: absolute; left: -3000px }"), /out of sight/);
    await assert.rejects(check(context, "li > span { visibility: hidden }"), /line number is out of sight/);
  }), { checkGraphics: false }));

test("an off-camera key hint is not an advertised alternative to Save", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent('<p style="transform:translateX(-3000px)">Save Ctrl S</p>');
    const save = () => use(page, page.getByRole("button", { name: "Save" }), "Save",
      { key: "Control+s", hint: /save ctrl s/i });
    await assert.rejects(save(), /No visible Save/);
  }), { checkGraphics: false }));

test("the centre of an editor can be visible with the preview source outside the window", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`<div role="textbox" style="width:800px;position:absolute;left:-300px">
      &lt;h1&gt;<span>Morning departures</span>&lt;/h1&gt;</div>`);
    const editor = page.getByRole("textbox");
    const line = "<h1>Morning departures</h1>";
    assert(!await textInSight(editor, line));
    await editor.evaluate(el => { el.style.left = "20px"; });
    assert(await textInSight(editor, line));
  }), { checkGraphics: false }));

test("a refresh during the preview check still requires the exact heading to be in sight", t =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent('<iframe srcdoc="<h1>Evening departures</h1>" width="640"></iframe>');
    const title = page.frameLocator("iframe").getByRole("heading", { name: "Evening departures", exact: true });
    const check = t.mock.method(title, "evaluateAll");
    const refresh = () => {
      throw new Error("locator.evaluateAll: Execution context was destroyed, most likely because of a navigation");
    };
    check.mock.mockImplementationOnce(refresh);
    assert(await previewTitleInSight(title));
    await title.evaluate(el => { el.style.transform = "translateX(-3000px)"; });
    check.mock.mockImplementationOnce(refresh);
    assert(!await previewTitleInSight(title));
    check.mock.mockImplementationOnce(() => { throw new Error("Unexpected driver error"); });
    await assert.rejects(previewTitleInSight(title), /Unexpected driver error/);
  }), { checkGraphics: false }));

test("a mostly empty review only crowds out another panel when its words fall outside the camera", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`<main style="overflow:hidden;height:320px">
      <article aria-label="Review" style="height:300px">Taken out.<div hidden>Hidden</div></article>
      <article aria-label="Note"><h1>Packing</h1></article></main>`);
    const problems = await crowdedPanels(page);
    assert.equal(problems.length, 1);
    assert.match(problems[0], /Review: .* empty; Note cut off/);
    await page.getByRole("main").evaluate(el => { el.style.height = "450px"; });
    assert.deepEqual(await crowdedPanels(page), []);
    await page.getByRole("main").evaluate(el => {
      el.style.height = "320px";
      el.firstElementChild.innerHTML += '<canvas height="235"></canvas>';
    });
    assert.deepEqual(await crowdedPanels(page), []);
  }), { checkGraphics: false }));

test("the standing must be readable, not the empty middle of its wide paragraph", () =>
  withChrome(browser => withPage(browser, async page => {
    const sentence = "Everything is committed on day.";
    await page.setContent(`
      <p style="position:relative;width:1000px;margin:0">${sentence} <time>Since 08:00</time></p>
      <button style="position:absolute;top:0;left:425px;width:150px;height:50px">Find in files</button>`);
    const line = page.getByText(sentence);
    assert(await textInSight(line, sentence));
    await page.getByRole("button").evaluate(button => { button.style.left = "240px"; });
    assert(await textInSight(line, sentence));
    await page.getByRole("button").evaluate(button => { button.style.left = "0"; });
    assert(!await textInSight(line, sentence));
    const changed = "2 files changed on day.";
    await page.setContent(`<p><button>2 files changed on day</button>. <time>Since 08:00</time></p>`);
    const standing = page.getByText(changed);
    assert(await textInSight(standing, changed));
    await page.getByRole("paragraph").evaluate(p => { p.style.transform = "translateX(-3000px)"; });
    assert(!await textInSight(standing, changed));
  }), { checkGraphics: false }));

test("a breadcrumb, a covered answer and a project outside the camera still leave an empty window", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`<nav><button>${projectName}</button></nav><input aria-label="Ask AkashOS">
      <ul aria-label="Projects" style="transform:translateY(-3000px)"><li><button>Desk</button></li></ul>
      <article><p>Packing for Tokyo</p></article><article></article>
      <div id="cover" style="position:fixed;inset:65px 0 0;background:white"></div>`);
    const check = () => requireContent(page, "reload");
    await assert.rejects(check(), /No thing or place.*reload/);
    await page.locator("#cover").evaluate(el => el.remove());
    await check();
    await page.getByRole("article").first().evaluate(el => { el.style.opacity = "0"; });
    await assert.rejects(check(), /No thing or place/);
    await page.getByRole("list").evaluate(el => { el.style.transform = "none"; });
    await check();
  }), { checkGraphics: false }));

test("a visible project breadcrumb, not an off-camera heading or a mention, locates the person before restart", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`
      <nav aria-label="Where you are"><button>${projectName}</button></nav>
      <section aria-label="${projectName}" style="transform:translateY(-3000px)"><h2>${projectName}</h2></section>
      <p>${projectName}</p>`);
    const before = () => restartWindow({
      page, photo: async name => assert.equal(name, "before"),
      probe: () => { throw new Error("Ready for service checks"); },
    }, {});
    await assert.rejects(before(), /Ready for service checks/);
    await page.getByRole("navigation").evaluate(el => { el.style.transform = "translateX(-3000px)"; });
    await assert.rejects(before(), /out of sight before restart/);
  }), { checkGraphics: false }));

test("two ways to restore a note are not ambiguous, and Undo save is not one of them", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`<p hidden>Practice undone</p><p>Brought back a different note.</p>
      <button>Undo save</button><button onclick="notice.hidden=false">Undo Ctrl Z</button>
      <button onclick="notice.hidden=false">Put it back</button><p id="notice" hidden>Brought back Packing.</p>`);
    const putBack = page.getByRole("button", { name: "Put it back" });
    const undo = page.getByRole("button", { name: "Undo Ctrl Z" });
    await bringBack(page, "Packing");
    assert(await putBack.evaluate(el => el === document.activeElement));
    await putBack.evaluate(el => el.remove());
    await bringBack(page, "Packing");
    assert(await undo.evaluate(el => el === document.activeElement));
    await undo.evaluate(el => el.remove());
    await assert.rejects(bringBack(page, "Packing"), /No visible Bring the note back/);
  }), { checkGraphics: false }));

test("a list note is already open, and its Close action is not a search result", () =>
  withChrome(browser => withPage(browser, async page => {
    const note = { title: "Packing", body: { text: "- Printed talk\n- Adapter" } };
    await page.setContent(`
      <input aria-label="Ask" onkeydown="if(event.key==='Enter') document.querySelector('article').hidden=false">
      <article hidden><button onclick="this.parentElement.remove()">Close Open my note “Packing”</button>
        <h1>Packing</h1><ul><li>Printed talk</li><li>Adapter</li></ul>
      </article>`);
    const card = await openNote(page, note);
    assert(await card.getByRole("heading", { name: note.title }).isVisible());
  }), { checkGraphics: false }));

test("practice chooses the named suggestion even when a refusal is selected first", () =>
  withChrome(browser => withPage(browser, async page => {
    await page.setContent(`
      <input aria-label="Ask" oninput="options.hidden = false">
      <div role="listbox" id="options" hidden>
        <div role="option" aria-selected="true">AkashOS can't do that yet</div>
        <div role="option" onclick="options.hidden=true; form.hidden=false">Start a practice agent</div>
      </div>
      <section id="form" hidden>
        <input aria-label="What should the agent do?" oninput="start.disabled = !this.value">
        <button id="start" disabled onclick="this.textContent='Started'">Start practice agent</button>
      </section>`);
    await startPractice(page, async () => {});
    assert(await page.getByRole("button", { name: "Started" }).isVisible());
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

test("Enter reads each practice row without including the extra file or applying changes", () =>
  withChrome(browser => withPage(browser, async page => {
    const changes = [
      { path: "practice-run.md", lines: ["A note."] },
      { path: "practice-run.unmentioned.md", lines: ["Another note."] },
    ];
    await page.setContent(`
      <section aria-label="Review the result">
        <section aria-label="The sentences">
          <button onclick="read(0)">Show the lines for sentence 1</button>
          <button aria-label="Show the lines for change 2" onclick="read(1)">
            Missing from agent report: ${changes[1].path}
          </button>
        </section>
        <section id="lines" aria-label="The lines" tabindex="0"><p></p><code></code></section>
        <label><input id="extra" type="checkbox">Include additional changes: ${changes[1].path}</label>
        <button id="apply">Apply 1 change to AkashOS-day</button>
      </section>
      <script>
        const changes = ${JSON.stringify(changes)};
        function read(i) {
          lines.querySelector("p").textContent = changes[i].path;
          lines.querySelector("code").textContent = changes[i].lines[0];
          lines.focus();
        }
        extra.onchange = () => apply.textContent = extra.checked ?
          "Apply all to AkashOS-day" : "Apply 1 change to AkashOS-day";
      </script>`);
    const pictures = [];
    const read = () => readChanges(page, changes, name => pictures.push(name), () => {});
    await read();
    assert.deepEqual(pictures, ["review", "unrequested"]);
    await reviewChoice(page, true);
    await assert.rejects(read(), /does not default/);
    const consent = page.getByRole("checkbox");
    await consent.uncheck();
    await page.getByRole("button", { name: /change 2/ }).evaluate(row => {
      row.addEventListener("click", () => document.querySelector("input").click());
    });
    await assert.rejects(read(), /does not default/);
  }), { checkGraphics: false }));

test("each visible practice receipt distinguishes what went in, stayed out or was undone", () =>
  withChrome(browser => withPage(browser, async page => {
    const receipt = async (other, style = "") => page.setContent(`
      <p>practice-run.unmentioned.md Taken out.</p>
      <section aria-label="Review the result"><ul aria-label="What changed">
        <li>practice-run.md Taken out.</li>
        <li style="${style}">practice-run.unmentioned.md ${other}.</li>
      </ul></section>`);
    await receipt("Put in");
    await assert.rejects(practiceReceipt(page, "Taken out"), /unmentioned/);
    await receipt("Taken out", "transform:translateX(-3000px)");
    await assert.rejects(practiceReceipt(page, "Taken out"), /unmentioned/);
    await receipt("Taken out");
    await practiceReceipt(page, "Taken out");
    await page.getByRole("listitem").first().evaluate(row => { row.textContent = "practice-run.md Put in."; });
    await assert.rejects(practiceReceipt(page, "Put in", "Left out"), /unmentioned/);
    await page.getByRole("listitem").last().evaluate(row => { row.textContent = "practice-run.unmentioned.md Left out."; });
    await practiceReceipt(page, "Put in", "Left out");
    await receipt("Taken out");
    await assert.rejects(practiceReceipt(page, "Taken out", null), /number of files/);
    await page.getByRole("listitem").last().evaluate(row => row.remove());
    await practiceReceipt(page, "Taken out", null);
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
