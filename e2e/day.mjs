import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, mkdtemp, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";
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
  if (error instanceof NotBuilt || error instanceof assert.AssertionError || error instanceof ProtocolError) {
    return error.message;
  }
  if (error.code === "EADDRINUSE") return "The Quality port was already in use.";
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
  const [boot] = await Promise.all([
    page.waitForResponse(r => r.url().startsWith(`${origin}/api/boot`)),
    enterWindow(page),
  ]);
  assert(boot.ok(), `Window boot returned HTTP ${boot.status()}`);
  await page.goto(`${origin}/#next`);
  const welcome = page.getByRole("button", { name: "Try the sample studio", exact: true });
  const sample = page.getByRole("button", { name: "Appearance and connections" });
  const lab = page.getByRole("heading", { name: "Workspace test", exact: true });
  const projects = page.getByRole("list", { name: "Projects" });
  const place = projects.getByRole("button", { name: new RegExp(projectName, "i") });
  const desk = projects.getByRole("button", { name: /^Desk\b/ });
  const alert = page.getByRole("alert");
  // The hash change starts its own reload. The old welcome screen can still be
  // visible until then, so only consider it if the new window never appears.
  try {
    await place.or(desk).or(lab).or(alert).first().waitFor();
  } catch (error) {
    if (error.name !== "TimeoutError" || !await welcome.isVisible()) throw error;
    await photo(page, dir, row, "01-welcome");
    await welcome.click();
    await sample.waitFor();
  }
  assert.equal(page.url(), `${origin}/#next`, "Did not reach the #next window");
  if (await lab.isVisible()) {
    await photo(page, dir, row, "01-lab");
    throw new NotBuilt('Only the "Workspace test" lab appeared, not the product.');
  }
  assert(!await alert.isVisible(), "The window showed an alert instead of the project.");
  if (!await place.isVisible()) {
    await photo(page, dir, row, "01-place");
    const label = await sample.isVisible() ? (await sample.innerText()).trim() : "Projects";
    throw new NotBuilt(`${label}. No ${projectName} button in Projects.`);
  }
  assert(line, "No service standing to compare with the place");
  await place.getByText(line, { exact: true }).waitFor();
  await photo(page, dir, row, "01-place");
  await place.click();
  await page.getByRole("navigation", { name: "Where you are" }).getByText(projectName, { exact: true }).waitFor();
  const opened = page.getByRole("region", { name: projectName, exact: true });
  await opened.getByRole("heading", { name: projectName, exact: true }).waitFor();
  await photo(page, dir, row, "01-open");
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
  await named(page, ["tab", "heading", "region", "textbox"], /timetable\.rs/i).first().waitFor();
  await typeSearch(page, /find in files|search (all files|project|in files)|project search/i, "Search project", word);
  for (const path of new Set(lines.map(line => line.slice(0, line.lastIndexOf(":"))))) {
    const name = basename(path).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const results = named(page, ["option", "button", "link", "treeitem", "row", "group"], new RegExp(name, "i"));
    await results.filter({ hasText: word }).first().waitFor();
  }
  await photo(page, dir, row, "02-word");
  return `Opened ${basename(file)} from "${halfName}" and saw "${word}" across the project.`;
}

export async function checkStep(row, service, interact, start = performance.now()) {
  const serviceStart = performance.now();
  let result;
  try {
    result = await service();
    row.service = result;
  } catch (error) {
    row.service = failure(error);
    if (!(error instanceof NotBuilt)) row.status = "fails";
  }
  row.serviceMs = Math.round(performance.now() - serviceStart);
  try {
    row.seen = await interact(result);
    if (row.status !== "fails") row.status = "works";
  } catch (error) {
    row.seen = failure(error);
    if (!(error instanceof NotBuilt)) row.status = "fails";
    else if (result) row.status = "service only";
  }
  row.ms = Math.round(performance.now() - start);
}

async function visit(page, dir, steps, boot, repo, started) {
  const [place, search] = steps;
  await checkStep(place, () => standing(boot), line => openPlace(page, dir, place, line), started);
  if (place.status === "fails" && page.url() === `${origin}/#next`) await photo(page, dir, place, "01-error");
  await checkStep(search, async () => {
    const { matches, files, partial } = await findInProject(boot, repo.lines);
    return `"${halfName}" found ${basename(file)}. "${word}": ${matches} matches in ${files} files, ` +
      `as in git grep.${partial ? " Scan marked partial." : ""}`;
  }, () => {
    if (place.status !== "works") throw new NotBuilt("No open project to search in #next.");
    return findOnScreen(page, dir, search, repo.lines);
  });
  if (search.status === "fails" && place.status === "works") await photo(page, dir, search, "02-error");
}

function escape(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

export function dayHtml({ revision, binarySha256, steps }, dir) {
  const rows = steps.map(row => `<tr><th scope="row">${row.step}. ${escape(row.task)}</th>
    <td>${row.status}</td><td>${row.ms === null ? "—" : `${row.ms} ms`}</td><td>${escape(row.seen)}
    ${row.service ? `<small>Service (${row.serviceMs} ms): ${escape(row.service)}</small>` : ""}</td></tr>`);
  const images = steps.flatMap(row => row.pictures.map(image => {
    const src = pathToFileURL(join(dir, image)).href;
    return `<figure><a href="${image}"><img src="${src}" alt="${escape(row.task)}"></a><figcaption>${image}</figcaption></figure>`;
  }));
  return `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
    <title>AkashOS developer day</title><style>
    body{font:14px/1.4 var(--font-sans,system-ui);color:var(--foreground,inherit);margin:0}
    table{border-collapse:collapse;width:100%;text-align:left}th,td{padding:6px;border-bottom:1px solid var(--border,#8886);vertical-align:top}
    td:nth-child(2),td:nth-child(3){white-space:nowrap}small,figcaption{display:block;color:var(--muted-foreground,#666)}
    figure{margin:14px 0}img{display:block;width:100%;height:auto}section{overflow:auto}</style>
    <p><b>${steps.filter(row => row.status === "works").length}/${steps.length} via the interface</b>
    · ${projectName} at ${revision.slice(0, 9)} · akashd SHA-256 ${binarySha256.slice(0, 12)} · — not run</p>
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
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(binary)) hash.update(chunk);
    const started = performance.now();
    try {
      await withService(binary, sandbox, ({ boot }) => withChrome(browser =>
        withPage(browser, page => visit(page, dir, steps, boot, repo, started)), { checkGraphics: false }),
      { project: repo.path });
    } catch (error) {
      const row = steps.findLast(step => step.ms !== null) ?? steps[0];
      row.status = "fails";
      row.ms ??= Math.round(performance.now() - started);
      row.seen += ` Run interrupted: ${failure(error)}`;
    }
    const result = { revision: repo.revision, binarySha256: hash.digest("hex"), steps,
      pass: steps.every(row => row.status === "works") };
    await writeFile(join(dir, "day.html"), dayHtml(result, dir));
    return result;
  } finally {
    await rm(sandbox, { recursive: true, maxRetries: 3 });
  }
}
