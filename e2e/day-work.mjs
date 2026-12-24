import assert from "node:assert/strict";
import { readFile } from "node:fs";
import { writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { origin, send } from "./contract.mjs";
import { file, findInProject, grant, halfName, NotBuilt, projectName, route, word } from "./day-project.mjs";
import { action, answer, ask, escapeWorld, named, onScreen, readLines, show, textInSight, type, use } from "./day-ui.mjs";
import { loopback } from "./faults.mjs";
import { still } from "./world/window.mjs";

const filename = basename(file);
const fileLabel = new RegExp(RegExp.escape(filename), "i");
const editor = (page, path = file) => page.getByRole("textbox", { name: new RegExp(RegExp.escape(basename(path)), "i") });
const target = boot => ({ project_id: grant(boot).project_id, path: file });
const read = boot => route("/api/live/read", target(boot));
const save = (boot, revision, text) => route("/api/live/save", { ...target(boot), revision, text });

async function search(page, label, prefix, query) {
  const field = named(page, ["searchbox", "textbox", "combobox"], label);
  if (!await field.isVisible()) {
    const open = page.getByRole("button", { name: label });
    if (!await open.isVisible()) return ask(page, `${prefix} ${query}`, false);
    await open.click();
  }
  // The named actions put "file " or "find " in Ask. Selecting all would undo the action.
  if (await field.inputValue() === `${prefix} `) return field.pressSequentially(query);
  return type(field, query);
}

function searchSummary({ matches, files, namesPartial, textPartial }) {
  return `"${halfName}" found ${filename}. "${word}": ${matches} matches in ${files} files, ` +
    `as in git grep.${namesPartial || textPartial ? " Scan marked partial." : ""}`;
}

export async function serviceSearch(boot, repo) {
  return searchSummary(await findInProject(boot, repo.lines));
}

export async function find({ page, boot, repo, photo, confirm, probe }) {
  const result = await probe(() => findInProject(boot, repo.lines));
  await confirm(() => searchSummary(result));
  const results = page.getByRole("group", { name: `Matches in ${projectName}`, exact: true });
  const status = results.getByRole("status");
  const partial = status.filter({ hasText: /there may be more/i });
  await search(page, /find (a )?file|file name|go to file|open file/i, "file", halfName);
  const hit = named(page, ["option", "button", "link", "treeitem"], fileLabel);
  await answer(page, hit, `${filename} for "${halfName}"`);
  if (result.namesPartial) await show(partial, "the partial file search warning");
  await photo("file");
  await hit.click();
  await show(editor(page), `an editor named ${filename}`);
  await search(page, /find in files|search (all files|project|in files)|project search/i, "find", word);

  // The status names the project now. Older windows gave the count there instead.
  const remaining = new Set(repo.lines);
  const total = remaining.size;
  const count = total.toLocaleString("en-US");
  const scope = new RegExp(`^(In ${RegExp.escape(projectName)}|${count} matching lines?)(?:\\. There may be more\\.)?$`);
  await answer(page, status.filter({ hasText: scope }), `the project or count for "${word}"`);
  if (result.textPartial) await show(partial, "the partial word search warning");
  const ranges = results.getByText(/^\d+-\d+ of [\d,]+$/).filter({ visible: true });
  const rows = results.locator("..").getByRole("listbox").getByRole("option");
  const next = results.getByRole("button", { name: /^Next(?:\s*PgDn)?$/i });
  for (let n = 1; remaining.size; n++) {
    const before = remaining.size;
    const first = total - before + 1;
    // Batches can arrive before the final total. A single page has no range at all.
    const range = ranges.filter({ hasText: new RegExp(`^${first}-\\d+ of ${count}$`) });
    await answer(page, n === 1 ? range.or(rows.nth(total - 1)) : range,
      `page ${n} of ${total} matching lines for "${word}"`);
    const size = await rows.count();
    if (await ranges.count()) {
      assert.equal(await ranges.innerText(), `${first}-${first + size - 1} of ${count}`, "Wrong search range.");
    } else {
      assert(!await next.isVisible(), "Paged results have no range.");
      assert.equal(size, total, "Wrong number of search rows.");
    }
    const matches = rows.filter({ hasText: word });
    for (const location of remaining) {
      const hit = matches.filter({ hasText: new RegExp(`^${RegExp.escape(location)}\\b`, "i") });
      if (await onScreen(hit.first())) remaining.delete(location);
    }
    assert.equal(before - remaining.size, size, "Each row must show a different matching line from git grep.");
    await photo(`word-${n}`);
    if (!remaining.size) break;
    assert(before > remaining.size && await onScreen(next) && await next.isEnabled(),
      `No visible "${word}" result at ${[...remaining][0]}.`);
    await next.click();
  }
  await escapeWorld(page);
  return `Opened ${filename} from "${halfName}" and saw "${word}" on all ${total} lines.` +
    (result.textPartial ? " The window warned there may be more." : "");
}

// Edit one real documentation line. Keeping all three versions distinct catches
// both a lost draft and a silent overwrite of the other writer.
export function edits(source) {
  const lines = source.split(/\r?\n/);
  const index = lines.findIndex(line => line.startsWith("/// "));
  assert(index >= 0, `No editable documentation line in ${filename}`);
  const original = lines[index];
  const version = line => ({ line, text: source.replace(original, line) });
  return {
    index, original,
    saved: version("/// Each column shows one day."),
    draft: version("/// Each day uses the same scale."),
    incoming: version("/// Hours line up across all days."),
  };
}

async function verifyIncoming(boot, incoming) {
  const disk = await read(boot);
  assert(disk.text === incoming.text, "The other writer's saved change was lost.");
  return "The first edit saved. The other writer's line is still on disk.";
}

export async function serviceConflict(boot, repo) {
  const { saved, draft, incoming } = edits(repo.original);
  const initial = await read(boot);
  assert(initial.text === repo.original, "The file already changed before the service check.");
  const first = await save(boot, initial.revision, saved.text);
  assert((await read(boot)).text === saved.text, "Could not read back the first save.");
  const other = await save(boot, first.revision, incoming.text);
  const response = await send("/api/live/save", "POST", { ...target(boot), revision: first.revision, text: draft.text });
  assert.equal(response.status, 409, "A stale save must return a conflict.");
  const conflict = await response.json();
  assert(conflict.current.revision === other.revision && conflict.current.text === incoming.text &&
    conflict.proposed === draft.text, "Conflict did not preserve both versions.");
  return `${await verifyIncoming(boot, incoming)} The stale save returned both versions (409).`;
}

async function replaceLine(field, index, line) {
  await field.click();
  await field.press("Control+Home");
  for (let i = 0; i < index; i++) await field.press("ArrowDown");
  await field.press("Home");
  await field.press("Shift+End");
  await field.pressSequentially(line);
  assert(await containsLine(field, line), "The new text did not appear in the editor.");
}

function containsLine(field, line) {
  return field.evaluate((el, text) => (el.value ?? el.innerText).split(/\r?\n/).includes(text), line);
}

async function saveInWindow(page) {
  await use(page, page.getByRole("button", { name: /^save(?: file| this file)?(?:\s+ctrl\s*\+?\s*s)?$/i }),
    "Save", { key: "Control+s", hint: /\bsave\b.*ctrl\s*\+?\s*s\b/i });
}

async function openFile(page, path) {
  const field = editor(page, path);
  if (!await field.isVisible()) {
    const tab = page.getByRole("article", { name: path, exact: true })
      .getByRole("button", { name: path, exact: true });
    if (await onScreen(tab)) await tab.click();
    else await ask(page, `open ${path}`);
    await answer(page, field, `an editor named ${basename(path)}`);
  }
  return field;
}

async function readOnly(field) {
  return await field.getAttribute("aria-readonly") === "true" || await field.getAttribute("readonly") !== null;
}

async function openEditor(page) {
  const field = await openFile(page, file);
  if (await readOnly(field)) throw new NotBuilt(`${filename} is open for reading, not editing.`);
  return field;
}

export async function edit({ page, boot, repo, photo, confirm, probe }) {
  const field = await openEditor(page);
  const { index, saved, draft, incoming } = edits(repo.original);
  await replaceLine(field, index, saved.line);
  await saveInWindow(page);
  await show(page.getByText(/^saved\b/i), "a saved-file confirmation");
  const first = await probe(() => read(boot));
  assert(first.text === saved.text, "The saved copy does not match the edit in the window.");
  await photo("saved");

  await replaceLine(field, index, draft.line);
  // The runner is a separate admitted window; only it plays the competing writer.
  await probe(() => save(boot, first.revision, incoming.text));
  // The file's collapsed title can also say "Two versions", even while it is hidden.
  const conflict = page.getByRole("article", { name: file, exact: true }).filter({ has: field })
    .getByRole("region", { name: /while you were typing/i })
    .getByText(/while you were typing/i).filter({ visible: true });
  if (!await conflict.isVisible()) await saveInWindow(page);
  await show(conflict, "a warning about the competing save");
  assert(await textInSight(conflict), "The competing save warning is outside the window.");
  assert((await field.isVisible() && await containsLine(field, draft.line)) ||
    await page.getByText(draft.line).first().isVisible(), "The warning lost the unsaved draft.");
  await confirm(() => verifyIncoming(boot, incoming));
  await photo("conflict");
  return `Saved ${filename}. A competing edit raised a warning and my draft was still there.`;
}

export function position(field) {
  return field.evaluate(el => {
    const view = { focused: el === document.activeElement, top: el.scrollTop, left: el.scrollLeft };
    if ("value" in el) return { ...view, text: el.value, start: el.selectionStart, end: el.selectionEnd };

    // Wrapped rows are not newlines. innerText also skips blocks outside the painted section.
    const rows = [...el.querySelectorAll("div:not(:has(div))")];
    const text = rows.map(row => row.textContent).join("\n");
    const offset = (node, at) => {
      const i = rows.findIndex(row => row.contains(node));
      if (i === -1) return null;
      const prefix = document.createRange();
      prefix.selectNodeContents(rows[i]);
      prefix.setEnd(node, at);
      return rows.slice(0, i).reduce((sum, row) => sum + row.textContent.length + 1, prefix.toString().length);
    };
    const selection = getSelection();
    const range = selection.rangeCount && selection.getRangeAt(0);
    return {
      ...view, text,
      start: range ? offset(range.startContainer, range.startOffset) : null,
      end: range ? offset(range.endContainer, range.endOffset) : null,
    };
  });
}

export async function pauseLine({ page, boot, probe }) {
  const field = await openEditor(page);
  const saved = await probe(() => read(boot));
  const disk = saved.text.split(/\r?\n/);
  await field.click();
  // Press keys in the focused editor; resolving the field for every key can
  // refocus it and take longer than the practice agent takes to ask.
  await page.keyboard.press("Control+End");
  // Pick a unique line in the last loaded section, not a fixed screen coordinate.
  let caret = await position(field);
  const lines = caret.text.split("\n");
  const index = lines.findLastIndex(line => line.trim().length > 16 && line.length < 70 &&
    disk.includes(line) && disk.indexOf(line) === disk.lastIndexOf(line));
  assert(index >= 0, "Could not locate an unambiguous line in the saved file.");
  const line = lines[index];
  const lineAt = () => caret.text.slice(0, caret.start).split("\n").length - 1;
  for (let i = 0; i < 40 && lineAt() > index; i++) {
    await page.keyboard.press("ArrowUp");
    caret = await position(field);
  }
  assert(caret.start !== null && lineAt() === index, "Could not move to the chosen line in the editor.");
  await page.keyboard.press("End");
  const middle = Math.floor(line.length / 2);
  for (let i = line.length; i > middle; i--) await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Space");
  const draft = await position(field);
  const column = draft.start - draft.text.lastIndexOf("\n", draft.start - 1);
  const typed = line.slice(0, middle) + " " + line.slice(middle);
  assert(draft.focused && draft.top > 0 && draft.start === draft.end &&
    draft.text.split("\n")[index] === typed && column === middle + 2,
  "Could not leave an unsaved edit in the middle of a scrolled line.");
  return {
    location: `${filename}:${disk.indexOf(line) + 1}:${column}`,
    same: async () => assert.deepEqual(await position(field), draft, "Focus, draft, caret or scroll position changed."),
    unsaved: async () => {
      const current = await read(boot);
      assert(current.revision === saved.revision && current.text === saved.text, "The interruption wrote the draft.");
      return "The project still has the saved version, not the interrupted draft.";
    },
  };
}

export function checkDiff(diff, { original, incoming, index }) {
  const change = diff.files.find(change => change.path === file);
  assert(change?.kind === "modified" && !change.issue && !diff.partial, "No complete working diff for the edited file.");
  const lines = change.hunks.flatMap(hunk => hunk.lines);
  assert(lines.some(l => l.kind === "removal" && l.old_line === index + 1 && l.text === original) &&
    lines.some(l => l.kind === "addition" && l.new_line === index + 1 && l.text === incoming.line),
  "The working diff does not show the original line replaced by the other writer's line.");
  return `The working diff confirms both sides of ${filename}:${index + 1}.`;
}

export async function serviceDiff(boot, repo) {
  return checkDiff(await route("/api/live/diff", {
    ...target(boot), comparison: { kind: "working" },
  }), edits(repo.original));
}

export async function compare({ page, repo, photo, confirm }) {
  const versions = edits(repo.original);
  const keepSaved = action(page, /^(use (the )?(entire )?saved file|use disk version)$/i);
  if (await keepSaved.isVisible()) await keepSaved.click();
  const open = action(page, /^(compare( changes| last commit)?|show (diff|changes)|working changes)$/i);
  if (await open.isVisible()) await open.click();
  else await ask(page, `compare changes in ${file}`);
  const name = /changes since the last commit|working changes/i;
  const diff = page.getByRole("article", { name }).or(page.getByLabel(name));
  await answer(page, diff.getByText(file, { exact: true }), `a comparison of ${filename}`);
  const number = new RegExp(`^${versions.index + 1}$`);
  const changed = (title, sign) => diff.getByRole("button")
    .filter({ has: page.getByTitle(title, { exact: true }).filter({ hasText: number, visible: true }) })
    .filter({ has: page.getByText(sign, { exact: true }).filter({ visible: true }) });
  const before = changed("Before", "-");
  const after = changed("After", "+");
  await show(before, "the removed line with its original number");
  await show(after, "the added line with its new number");
  const code = before.or(after).getByRole("code");
  await readLines(page, code, { path: file, lines: [versions.original, versions.incoming.line] }, photo, "changes");
  await confirm();
  return `Read the old and new text at ${filename}:${versions.index + 1}.`;
}

async function localPage({ dir, path, initial, updated }, run) {
  const source = join(dir, path);
  await writeFile(source, initial, { flag: "wx" });
  // A single-file dev server. Refresh reads the actual saved bytes, never the editor's draft.
  await loopback((request, response) => {
    if (request.method !== "GET" || request.url !== "/") return response.writeHead(404).end();
    readFile(source, "utf8", (error, text) => {
      if (error || (text !== initial && text !== updated)) return response.writeHead(500).end();
      response.writeHead(200, {
        "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store", Refresh: "1",
        "Content-Security-Policy": `default-src 'none'; frame-ancestors ${origin}`,
      }).end(text);
    });
  }, run);
}

export async function previewTitleInSight(title) {
  try {
    return await textInSight(title);
  } catch (error) {
    // The one-second refresh can replace the frame during the visibility check.
    if (!error.message.startsWith("locator.evaluateAll: Execution context was destroyed")) throw error;
    await show(title, "the same page heading after refresh");
    return textInSight(title);
  }
}

export async function preview({ page, boot, repo, photo, probe, confirm }) {
  const path = "day-preview.html";
  const before = "Morning departures";
  const after = "Evening departures";
  const html = heading => `<!doctype html>\n<meta charset="utf-8">\n<h1>${heading}</h1>\n`;
  const initial = html(before);
  const updated = html(after);
  const project_id = grant(boot).project_id;
  const saved = () => route("/api/live/read", { project_id, path });
  const serve = repo.servePage ?? localPage;
  await serve({ dir: repo.path, project_id, path, initial, updated }, async url => {
    const field = await openFile(page, path);
    assert((await probe(saved)).text === initial, "The preview source does not match the project.");
    await still(page);
    const address = page.getByRole("textbox", { name: "Local address or port", exact: true });
    const reveal = action(page, /^Show a page\b/i);
    if (!await onScreen(address) && await onScreen(reveal)) {
      await photo("show-page");
      await reveal.click();
      await show(address, "the local address or port");
      await still(page);
      assert(await onScreen(address), "Show a page left the address outside the window.");
    }
    if (await onScreen(address)) {
      await type(address, `${url}/`);
      await photo("address");
      await use(page, action(page, /^Open page\b/i), "Open page");
    } else {
      await ask(page, `open page ${new URL(url).port}`);
    }
    const frame = page.getByTitle("Local development server", { exact: true });
    await answer(page, frame, "the local development server beside the code");
    assert.equal(await frame.evaluate(el => el.src), `${url}/`, "The preview opened a different address.");
    const close = action(page, /^close preview\b/i);
    async function together(heading, name) {
      const title = frame.contentFrame().getByRole("heading", { name: heading, exact: true });
      await show(title, `the page saying "${heading}"`);
      await still(page);
      await photo(name);
      if (!await textInSight(field, `<h1>${heading}</h1>`) || !await onScreen(frame) || !await previewTitleInSight(title)) {
        if (await onScreen(close)) await close.click();
        assert.fail(`The source line and page saying "${heading}" are not both in sight.`);
      }
      const a = await field.boundingBox();
      const b = await frame.boundingBox();
      assert(a.x + a.width <= b.x || b.x + b.width <= a.x, "The page is not beside the editor.");
    }
    await together(before, "page");
    if (await readOnly(field)) {
      await use(page, close, "Close preview");
      throw new NotBuilt(`Saw "${before}" beside ${path}. The file is read-only, so no edit or refresh was tested.`);
    }
    await replaceLine(field, 2, `<h1>${after}</h1>`);
    await saveInWindow(page);
    await together(after, "changed");
    await confirm(async () => {
      assert((await saved()).text === updated, "The displayed change did not reach the saved file.");
      return `Read back the new heading in ${path} from the granted project.`;
    });
    await use(page, close, "Close preview");
  });
  return `Beside the editor the local page changed from "${before}" to "${after}" after Save.`;
}
