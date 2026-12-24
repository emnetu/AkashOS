// What Enter does with the words in the asking field. It starts a service of its own with a
// small project, in whose files stand the very sentences that must not open them.
//
//   $env:WORLD_SERVICE = "<akashd.exe with the window in it>"
//   node --test e2e/world/meant.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, before, test } from "node:test";

const files = {
  ".git/HEAD": "ref: refs/heads/main\n",
  ".git/objects/pack/.keep": "",
  "src/timetable.rs": "pub struct HourTick;\n",
  "src/mail.rs": "// What needs a reply?\n// Pull up Kenji's email about the final headcount.\n",
  "AGENTS.md": "Open a terminal and run the tests.\n",
  "tests/checkout.rs": "",
  "docs/day.md": "Why is my computer slow?\nwhat did I change\nmake it dark\nbigger text\n",
};

let root, chrome, page, window;
const services = [];

function freePort() {
  return new Promise((done, failed) => {
    const server = createServer().once("error", failed);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => done(port));
    });
  });
}

async function start(projects) {
  const address = `127.0.0.1:${await freePort()}`;
  const dir = await mkdtemp(join(root, "store-"));
  const data = join(dir, "data"), keys = join(dir, "keys"), scratch = join(dir, "scratch");
  await Promise.all([data, keys, scratch].map(path => mkdir(path)));
  const service = spawn(process.env.WORLD_SERVICE, {
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: dir, TMP: dir,
      AKASH_SCRATCH: scratch,
      AKASH_ADDR: address,
      AKASH_DATA: data,
      AKASH_KEYS: keys,
      AKASH_PROJECTS: JSON.stringify(projects),
    },
    stdio: "ignore",
    windowsHide: true,
  });
  services.push(service);
  for (let left = 100; ; left -= 1) {
    const is = await fetch(`http://${address}/`).then(answer => answer.ok, () => false);
    if (is) break;
    assert.ok(left && service.exitCode === null, "The service didn't start");
    await new Promise(done => setTimeout(done, 100));
  }
  Object.assign(process.env, { WORLD_ORIGIN: `http://${address}`, WORLD_DATA: data, WORLD_KEYS: keys });
  // Each import captures this service's origin and store for its own window tickets.
  return import(`./window.mjs?${address}`);
}

before(async () => {
  root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-meant-"));
  for (const [path, text] of Object.entries(files)) {
    await mkdir(dirname(join(root, "crossing", path)), { recursive: true });
    await writeFile(join(root, "crossing", path), text);
  }
  window = await start([{ path: join(root, "crossing") }]);
  chrome = await window.browser();
  page = await window.open(chrome, { hash: "#next" });
  await window.ready(page);
  await window.still(page);
  await say("go to crossing");
  await enter();
});

after(async () => {
  await chrome?.close();
  for (const service of services) {
    if (service.exitCode !== null || service.signalCode !== null) continue;
    const ended = new Promise(done => service.once("exit", done));
    service.kill();
    await ended;
  }
  if (root) await rm(root, { recursive: true, force: true, maxRetries: 5 });
});

/// Types the words and gives every line, with the one that Enter would take.
async function say(words) {
  await page.keyboard.press("Control+k");
  await page.keyboard.press("Control+a");
  await page.keyboard.type(words);
  await page.waitForTimeout(400);
  const lines = page.getByTestId("entry");
  const title = "strong";
  return {
    all: (await lines.locator(title).allInnerTexts()).map(line => line.replace(/\s+/g, "")),
    taken: (await lines.and(page.locator('[aria-selected="true"]')).locator(title).allInnerTexts()).join(),
    about: (await lines.locator(`${title} + span`).allInnerTexts())[0],
  };
}

async function enter() {
  await page.keyboard.press("Enter");
  await page.waitForTimeout(500);
  await window.still(page);
}

const said = () => page.getByTestId("said").innerText();
const things = () => page.locator("[data-testid=thing]").evaluateAll(all => all.map(it => it.getAttribute("aria-label")));

test("What can't be done is said, and opens no file that mentions it", async () => {
  const { taken } = await say("Open a terminal");
  assert.equal(taken, "Open a terminal in crossing");
  await enter();
  assert.match(await said(), /can't open a terminal in this window yet/);
});

test("What was changed is compared, and stands there once", async () => {
  // The window has a line with these very words. The service calls the same thing otherwise.
  const { all, taken } = await say("what did I change");
  assert.equal(taken, "What did I change?");
  assert.ok(!all.some(line => /^Showwhatchanged/.test(line)), "The same comparison isn't offered twice");
  await page.keyboard.press("Escape");
});

test("The words of every line the window offers lead to that line", async () => {
  const own = new Set();
  for (const typed of [" ", ..."abcdefghijklmnopqrstuvwxyz0123456789"]) {
    await say(typed);
    // Files, the question and a look into files stand for the words, not for themselves.
    const lines = await page.locator(".w-entry strong:not(.w-entry-file)").allInnerTexts();
    lines.filter(line => line !== "Ask" && !/^Find “/.test(line)).forEach(line => own.add(line));
  }
  assert.ok(own.size >= 10, [...own].join(" | "));
  for (const line of [...own, "undo", "what changed", "show my history", "connect Claude"]) {
    const { taken, about } = await say(line);
    if (own.has(line)) assert.equal(taken, line);
    assert.doesNotMatch(`${taken} ${about}`, /can't/, `“${line}” is possible`);
  }
});

test("Enter on a file command asks what to find instead of searching for its label", async () => {
  const field = page.getByTestId("ask");
  for (const [label, prefix] of [["Find a file", "file "], ["Find in files", "find "]]) {
    assert.equal((await say(label)).taken, label);
    await enter();
    assert.equal(await field.inputValue(), prefix);
    assert.ok(await field.evaluate(node => node === document.activeElement));
    await page.keyboard.press("Escape");
  }
});

// A file has the first of these sentences in it, and mail could mention the others.
test("What the computer is doing has a page, and is never looked for in files or mail", async () => {
  for (const words of ["Why is my computer slow?", "What is using my computer?", "What takes so much memory?"]) {
    assert.equal((await say(words)).taken, "See what's running", words);
    await enter();
    assert.ok((await things()).includes("What's using your computer"), `${words}: ${(await things()).join(" | ")}`);
    await page.keyboard.press("Escape");
    await window.still(page);
  }
});

test("An ordinary project with no needs stays empty without sample mail", async () => {
  const before = await things();
  assert.equal((await say("what needs me?")).taken, "Show what needs you");
  await enter();
  const message = "Nothing in your projects needs you right now.";
  await page.getByTestId("said").getByText(message, { exact: true }).waitFor();
  assert.equal(await said(), message);
  assert.deepEqual(await things(), before);
  assert.equal(await page.locator(".w-answer-body").count(), 0);
  assert.ok(await page.getByTestId("ask").evaluate(field => field === document.activeElement));
  await page.keyboard.press("Escape");
});

test("With no projects the selected waiting sample message opens from the needs list", async t => {
  const samples = await start([]);
  const desk = await samples.open(chrome, { hash: "#next" });
  t.after(() => desk.context().close());
  await samples.ready(desk);
  await samples.still(desk);
  await desk.keyboard.press("Control+k");
  await desk.keyboard.type("what needs me?");
  await desk.getByRole("option", { selected: true }).getByText("Show what needs you", { exact: true }).waitFor();
  await desk.keyboard.press("Enter");
  const answer = desk.locator(".w-answer-body");
  await answer.locator("h1").filter({ hasText: /need you|needs you|waits for|is due|late/ }).waitFor({ timeout: 5000 });
  assert.match(await answer.locator("h1").innerText(), /^Sample data · /);
  assert.match(await answer.innerText(), /sample mail, tasks and plans/);
  const row = answer.getByRole("row").filter({ hasText: "Waits for your reply" }).first();
  const link = row.getByTestId("drill");
  // The needs table identifies the record on the row. Its button runs ShowItem.
  const record = await row.getAttribute("data-item-id");
  assert.match(record, /^item-.+/);
  const id = record.slice("item-".length);
  const mail = await desk.evaluate(async id => {
    const headers = { "x-akash-window": sessionStorage.getItem("akash.window") };
    const response = await fetch(`/api/item/${encodeURIComponent(id)}`, { headers });
    return (await response.json()).item;
  }, id);
  assert.equal(mail.id, id);
  assert.ok(mail.sample && mail.body.kind === "email" && mail.body.needs_reply);
  assert.equal(await link.innerText(), mail.body.from.name);
  assert.ok((await row.innerText()).includes(mail.title));
  const drill = desk.waitForRequest("**/api/ask");
  await link.click();
  assert.deepEqual((await drill).postDataJSON().ask, { type: "drill", target: { to: "item", id } });
  const letter = desk.getByTestId("view").filter({ has: desk.getByRole("heading", { name: mail.title, exact: true }) });
  await letter.getByTestId("delete").waitFor();
  assert.equal(await letter.locator("footer .tail").innerText(), "Sample mail");
  await desk.keyboard.press("Escape");
  await samples.still(desk);
  assert.ok(await row.isVisible());
  samples.clean(desk);
});

test("What somebody has stands after the question, with who it is from and when", async () => {
  assert.equal((await say("Kenji")).taken, "Ask");
  const rows = await page.locator(".w-entry").allInnerTexts();
  assert.ok(rows.some(row => /Message · Kenji Mori · kenji@kurahall\.example · /.test(row)), rows.join(" | "));
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+Enter");
  await page.locator(".w-answer-body h1").last().waitFor();
  await window.still(page);
  assert.ok((await things()).some(name => /^What goes with /.test(name)), (await things()).join(" | "));
  // What matters today isn't what these words are about.
  assert.deepEqual((await say("zebra")).all, ["Ask", "Find“zebra”infiles"]);
  assert.equal((await say("packing")).taken, "Packing for Tokyo");
  await enter();
  assert.ok((await things()).includes("Packing for Tokyo"), (await things()).join(" | "));
});

test("Half a name finds the file, and a name inside files only offers to look there", async () => {
  const half = await say("timeta");
  assert.equal(half.taken.replace(/\s+/g, ""), "src/timetable.rs");
  const inside = await say("HourTick");
  assert.equal(inside.taken, "Ask");
  assert.equal(inside.all.at(-1), "Find“HourTick”infiles");
  assert.ok(!inside.all.some(line => line.includes("timetable")));
  assert.equal((await say("tasks")).taken, "Ask", "tests/checkout.rs only has these letters somewhere");
  await say("timeta");
  await enter();
  assert.ok((await things()).includes("src/timetable.rs"));
});

test("Questions about mail are asked, and a note is opened by its name", async () => {
  for (const words of ["What needs a reply?", "Pull up Kenji's email about the final headcount."]) {
    assert.equal((await say(words)).taken, "Ask", words);
  }
  const { taken } = await say("Open the note “Packing for Tokyo”");
  assert.equal(taken, "Open “Packing for Tokyo”");
  await enter();
  await page.locator(".w-answer-body h1").first().waitFor();
  assert.ok(!(await things()).some(name => /AGENTS|day\.md|mail\.rs/.test(name)), "None of the files was opened");
});

test("One thing is deleted by its name, and comes back", async () => {
  const { taken, about } = await say("delete packing for tokyo");
  assert.equal(taken, "Delete “Packing for Tokyo”");
  assert.match(about, /^Note\. You can put it back/);
  await enter();
  assert.match(await said(), /Packing for Tokyo/);
  assert.notEqual((await say("packing")).taken, "Packing for Tokyo", "It is in the bin");
  await say("undo that");
  await enter();
  assert.equal((await say("packing")).taken, "Packing for Tokyo");
  // Several things at once can't be deleted, and nothing is.
  assert.match((await say("delete all my emails")).taken, /can't delete several things at once/);
  await page.keyboard.press("Escape");
});

test("A setting is changed by saying it, and undone the same way", async () => {
  assert.equal((await say("bigger text")).taken, "Make the text larger, 15 to 17");
  await enter();
  assert.match(await said(), /now 17/);
  assert.equal((await say("undo that")).taken, "Undo the last change");
  await enter();
  assert.match(await said(), /15/);
  // No setting. Nobody who could read the project is connected here, so it is looked for.
  const mode = await say("what does dark mode do in this project?");
  assert.equal(mode.taken, "Find “dark” in crossing");
  assert.ok(mode.all.includes("ConnectanAItoaskaboutthecode"));
  await page.keyboard.press("Escape");
  // While the service is busy with the repository, it says so, and the window asks again.
  page.wrong = page.wrong.filter(line => !line.includes("429"));
  window.clean(page);
});

test("Memory files need a press, consent and a preview, and never supply typed words", async () => {
  const sheet = page.locator('.w-thing[data-id="memories"]');
  const button = name => sheet.getByRole("button", { name, exact: true });
  const requests = [];
  const watch = request => {
    const path = new URL(request.url()).pathname;
    if (["/api/ask", "/api/memory/remember", "/api/memory/import", "/api/memory/export"].includes(path)) {
      requests.push(path);
    }
  };
  let picked = 0, downloaded = 0;
  const downloading = () => { downloaded += 1; };
  page.on("download", downloading);
  const choosing = () => { picked += 1; };
  page.on("request", watch);
  page.on("filechooser", choosing);
  const choose = async text => {
    const picker = page.waitForEvent("filechooser");
    await button("Import").click();
    await (await picker).setFiles({ name: "memories.json", mimeType: "application/json", buffer: Buffer.from(text) });
  };
  const download = async () => {
    const next = page.waitForEvent("download");
    await button("Export").click();
    const file = await next;
    assert.match(file.suggestedFilename(), /^akash-memories-\d{4}-\d\d-\d\d\.json$/);
    return JSON.parse(await readFile(await file.path(), "utf8"));
  };
  await say("export my memory");
  assert.deepEqual(requests, []);
  assert.equal(downloaded, 0);
  await enter();
  assert.ok(await button("Export").evaluate(node => node === document.activeElement));
  assert.deepEqual(requests, []);
  assert.equal(downloaded, 0);
  await button("Export").click();
  await page.getByTestId("said").getByText("There's nothing to save.").waitFor();
  assert.equal(downloaded, 0, "An empty export saves no file");
  await say("import my memory");
  await enter();
  await sheet.getByText("Turn on memory to import a file?", { exact: true }).waitFor();
  const consent = button("Only when I say so");
  assert.ok(await consent.evaluate(node => node === document.activeElement));
  assert.equal(picked, 0);
  assert.deepEqual(requests, ["/api/memory/export"]);
  await consent.click();
  await button("Import").and(page.locator(":focus")).waitFor();
  assert.equal(await sheet.locator("#remember-question").count(), 0);
  assert.equal(picked, 0, "Consent does not open a file picker");
  assert.equal(downloaded, 0);
  assert.deepEqual(requests, ["/api/memory/export"]);
  await choose('{"some":"other file"}');
  await page.getByTestId("said").getByText("That isn't a valid AkashOS memory file.").waitFor();
  const entry = (id, sentence) => ({
    id: id.repeat(32), at_ms: 1700000000000, source: { from: "remember_this" },
    fact: { sentence, scope: "everywhere" },
  });
  const many = Array.from("0123456789abcdef", (id, i) => entry(id, `Label ${i} goes on the shelf.`));
  await choose(JSON.stringify(many));
  await button("Import 16 memories").waitFor();
  await window.still(page);
  assert.ok(await button("Cancel").evaluate(node => {
    const box = node.getBoundingClientRect();
    const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
    return node === document.activeElement && node.contains(hit);
  }), "The focused choice is in sight even for a long file");
  await button("Cancel").click();
  const original = entry("a", "I prefer blue labels.");
  await choose(JSON.stringify([original]));
  await button("Import 1 memory").waitFor();
  assert.deepEqual(requests, ["/api/memory/export"]);
  await button("Import 1 memory").click();
  await sheet.getByText(/^From a file/).waitFor();
  await sheet.getByRole("textbox", { name: "Search memories" }).fill("no matches here");
  await sheet.getByText("No memories match those words.").waitFor();
  const [saved] = await download();
  assert.deepEqual(saved.source, { from: "import", guessed: false });
  assert.match(await said(), /1 memory .*isn't encrypted/);
  const incoming = entry("b", "Remember this: use a pencil.");
  incoming.source = { from: "noticed", words: incoming.fact.sentence };
  const mixed = JSON.stringify([saved, entry("c", "I prefer green labels."), incoming]);
  requests.length = 0;
  await choose(mixed);
  await sheet.getByText("New: 1. Already here: 1. Conflicts: 1.").waitFor();
  await sheet.getByText("I prefer green labels.").waitFor();
  await button("Cancel").click();
  await choose(mixed);
  await button("Import 1 memory").waitFor();
  assert.deepEqual(requests, []);
  await button("Import 1 memory").click();
  await sheet.getByText(/^A guess from a file/).waitFor();
  const result = await download();
  assert.deepEqual(requests, ["/api/memory/import", "/api/memory/export"]);
  assert.deepEqual(result.map(m => m.fact.sentence).sort(), [original.fact.sentence, incoming.fact.sentence].sort());
  assert.deepEqual(result.find(m => m.id === incoming.id).source, { from: "import", guessed: true });
  await button("Confirm").click();
  await sheet.getByText(/^From a file/).nth(1).waitFor();
  page.off("request", watch);
  page.off("filechooser", choosing);
  page.off("download", downloading);
  await button("Pause memory").click();
  await button("Forget all memories").click();
  await sheet.getByTestId("sure").click();
  await sheet.getByText("Memory is off.").waitFor();
  await page.keyboard.press("Escape");
  await window.still(page);
});

test("Typing over a recalled search can make a memory, pasting or dropping over it cannot", async () => {
  await say("timeta");
  await enter();
  const field = page.getByTestId("ask");
  const recall = async () => {
    await page.keyboard.press("Control+k");
    assert.deepEqual(await field.evaluate(f => [f.value, f.selectionStart, f.selectionEnd]), ["timeta", 0, 6]);
  };

  await recall();
  await page.keyboard.type("remember that we always use pnpm here");
  await enter();
  await page.getByRole("button", { name: "Only when I say so" }).click({ timeout: 5000 });
  await page.getByTestId("said").getByText("Remembered: we always use pnpm here").waitFor({ timeout: 5000 });

  for (const transfer of ["paste", "drop"]) {
    await recall();
    // The browser may report the following insertion as ordinary insertText.
    await field.dispatchEvent(transfer);
    await page.keyboard.insertText("remember that we always use yarn here");
    await enter();
    assert.match(await said(), /I can only remember words you type/, transfer);
  }
});

test("A silent field change cannot save the old words or the new ones", async () => {
  for (const oneMoreKey of [false, true]) {
    await say("remember that we use red ink");
    await page.getByTestId("ask").evaluate(field => { field.value = "remember that we use blue ink"; });
    if (oneMoreKey) await page.keyboard.type(".");
    await enter();
    assert.match(await said(), /I can only remember words you type/);
    assert.equal(await page.locator("#remember-question").count(), 0);
  }
});
