import assert from "node:assert/strict";
import { copyFile, mkdtemp, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { withChrome, withPage } from "./browser.mjs";
import { enterWindow, origin, ProtocolError } from "./contract.mjs";
import { copyProject, file, findInProject, halfName, NotBuilt, projectName, standing, word } from "./day-project.mjs";
import { withService } from "./service.mjs";

function itinerary() {
  return [
    ["Project and standing", "No project window opened."],
    ["Find file and word", "No project search opened."],
    ["Save and conflict", "Needs an editor, a save and a competing disk edit."],
    ["Read the diff", "Needs the old and new lines from that edit."],
    ["Terminal and reload", process.platform === "win32" ? "Windows: the terminal needs Linux." :
      "Needs a shell, a full-screen program and reattachment on reload."],
    ["Local preview", "Needs the developer's server beside the editor and a visible page update."],
    ["Practice agent", "Needs a question, reply, review, apply and undo in the project."],
    ["Resume editing", "Needs an interruption and a return to the same line, caret and scroll."],
    ["Undo and restore", "Needs a setting changed by asking, undo, delete and restore."],
    ["Why is it slow?", "Needs a machine explanation from the asking field."],
    ["Restart AkashOS", "Needs previous work in the interface to check after restarting."],
  ].map(([task, seen], index) => ({ step: index + 1, task, status: "not built yet", ms: null, seen, pictures: [] }));
}

function failure(error) {
  if (error instanceof assert.AssertionError || error instanceof ProtocolError) return error.message;
  if (error.name === "TimeoutError") return "Timed out waiting for a response or visible result.";
  // Navigation errors can contain the ticket URL. Never include driver logs in the report.
  return `Could not complete this step (${error.name}).`;
}

async function photo(page, dir, row, name) {
  const image = `${name}.png`;
  await page.screenshot({ path: join(dir, image) });
  row.pictures.push(image);
}

function named(page, roles, name) {
  return roles.map(role => page.getByRole(role, { name })).reduce((a, b) => a.or(b));
}

async function openPlace(page, dir, row, line) {
  // The ticket and #next both use the fragment. Enter first, then boot #next in the same tab.
  await Promise.all([
    page.waitForResponse(r => r.url().startsWith(`${origin}/api/boot`) && r.ok()),
    enterWindow(page),
  ]);
  await page.goto(`${origin}/#next`);
  await page.reload();
  await page.getByRole("button", { name: /\S/ }).first().waitFor();
  const welcome = page.getByRole("button", { name: "Try the sample studio", exact: true });
  if (await welcome.isVisible()) {
    await photo(page, dir, row, "01-welcome");
    await welcome.click();
    await welcome.waitFor({ state: "hidden" });
  }
  const place = named(page, ["button", "link", "treeitem"], /AkashOS-day/i);
  const sample = page.getByRole("button", { name: "Appearance and connections" });
  await place.or(sample).first().waitFor();
  await photo(page, dir, row, "01-place");
  if (!await place.isVisible()) {
    const label = (await sample.innerText()).trim();
    throw new NotBuilt(`${label}. No button, link or tree item named ${projectName}.`);
  }
  assert(line, "No service standing to compare with the place");
  await page.getByText(line, { exact: true }).first().waitFor();
  await place.click();
  return `Opened ${projectName}: ${line}`;
}

async function typeSearch(page, name, description, query) {
  const field = named(page, ["searchbox", "textbox", "combobox"], name);
  if (!await field.isVisible()) {
    const button = page.getByRole("button", { name });
    if (!await button.isVisible()) throw new NotBuilt(`No named ${description} button or search field.`);
    await button.click();
  }
  await field.click();
  await field.press("Control+a");
  await field.pressSequentially(query);
}

async function findOnScreen(page, dir, row, lines) {
  await typeSearch(page, /find (a )?file|file name|go to file|open file/i, "Find file", halfName);
  const hit = named(page, ["option", "button", "link", "treeitem"], /timetable\.rs/i);
  await hit.waitFor();
  await photo(page, dir, row, "02-file");
  await hit.click();
  await typeSearch(page, /find in files|search (all files|project|in files)|project search/i, "Search project", word);
  for (const path of new Set(lines.map(line => line.slice(0, line.lastIndexOf(":"))))) {
    const name = basename(path).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    await named(page, ["option", "button", "link", "treeitem", "row"], new RegExp(name, "i")).first().waitFor();
  }
  await page.getByText(word, { exact: false }).first().waitFor();
  await photo(page, dir, row, "02-word");
  return `Opened ${basename(file)} from "${halfName}" and saw "${word}" across the project.`;
}

export async function checkStep(row, service, interact, start = performance.now()) {
  let result;
  try {
    result = await service();
    row.service = result.detail;
  } catch (error) {
    row.service = error instanceof NotBuilt ? error.message : failure(error);
    if (!(error instanceof NotBuilt)) row.status = "fails";
  }
  row.serviceMs = Math.round(performance.now() - start);
  try {
    row.seen = await interact(result);
    if (row.status !== "fails") row.status = "works";
  } catch (error) {
    if (error instanceof NotBuilt) {
      row.seen = error.message;
      if (result) row.status = "service only";
    } else {
      row.seen = failure(error);
      row.status = "fails";
    }
  }
  row.ms = Math.round(performance.now() - start);
}

async function visit(page, dir, steps, boot, repo, started) {
  const [place, search] = steps;
  await checkStep(place, async () => ({ detail: await standing(boot) }),
    result => openPlace(page, dir, place, result?.detail), started);
  await checkStep(search, async () => {
    const { matches, files, partial } = await findInProject(boot, repo.lines);
    const detail = `"${halfName}" found ${basename(file)}. "${word}": ${matches} matches in ${files} files, ` +
      `as in git grep.${partial ? " Scan marked partial." : ""}`;
    return { detail };
  }, () => findOnScreen(page, dir, search, repo.lines));
}

function escape(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

export function dayHtml({ revision, steps }) {
  const rows = steps.map(row => `<tr><th scope="row">${row.step}. ${escape(row.task)}</th>
    <td>${row.status}</td><td>${row.ms === null ? "—" : `${row.ms} ms`}</td><td>${escape(row.seen)}
    ${row.service ? `<small>Service (${row.serviceMs} ms): ${escape(row.service)}</small>` : ""}</td></tr>`);
  const images = steps.flatMap(row => row.pictures.map(image =>
    `<figure><a href="${image}"><img src="${image}" alt="${escape(row.task)}"></a><figcaption>${image}</figcaption></figure>`));
  return `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
    <title>AkashOS developer day</title><style>
    body{font:14px/1.4 var(--font-sans,system-ui);color:var(--foreground,inherit);margin:0}
    table{border-collapse:collapse;width:100%;text-align:left}th,td{padding:6px;border-bottom:1px solid var(--border,#8886);vertical-align:top}
    td:nth-child(3){white-space:nowrap}small,figcaption{display:block;color:var(--muted-foreground,#737373)}
    figure{margin:14px 0}img{display:block;width:100%;height:auto}section{overflow:auto}</style>
    <p>${steps.filter(row => row.status === "works").length}/11 via the interface · ${projectName} at ${revision.slice(0, 9)} · — not run</p>
    <section><table><thead><tr><th>Step</th><th>Result</th><th>Time</th><th>What was visible</th></tr></thead>
    <tbody>${rows.join("")}</tbody></table></section>${images.join("")}</html>`;
}

export async function developerDay(executable, dir) {
  const sandbox = await mkdtemp(join(dir, "work-"));
  const steps = itinerary();
  try {
    const repo = await copyProject(sandbox);
    // Don't lock another developer's build output on Windows.
    const binary = join(sandbox, "akashd.exe");
    await copyFile(executable, binary);
    const started = performance.now();
    await withService(binary, sandbox, ({ boot }) => withChrome(browser =>
      withPage(browser, page => visit(page, dir, steps, boot, repo, started)), { checkGraphics: false }),
    { project: repo.path });
    const result = { revision: repo.revision, steps, pass: steps.every(row => row.status === "works") };
    await writeFile(join(dir, "day.html"), dayHtml(result));
    return result;
  } finally {
    await rm(sandbox, { recursive: true, maxRetries: 3 });
  }
}
