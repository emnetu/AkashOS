import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { withChrome, withPage } from "./browser.mjs";
import { ProtocolError, windowOrigin, windowTimeout } from "./contract.mjs";
import { practice, resumeEditing, servicePractice } from "./day-practice.mjs";
import { NotBuilt, projectName, standing, withProjectCopy } from "./day-project.mjs";
import { askProject } from "./day-question.mjs";
import {
  restartWindow, serviceExplanation, serviceHistory, terminal, terminalRefusal, undoAndRestore, whySlow,
} from "./day-system.mjs";
import { enterNext, show, textInSight } from "./day-ui.mjs";
import { compare, edit, find, preview, serviceConflict, serviceDiff, serviceSearch } from "./day-work.mjs";
import { withService } from "./service.mjs";

export const dayScreens = [
  { width: 1440, height: 900, colorScheme: "dark" },
  { width: 1920, height: 1080, colorScheme: "light" },
  { width: 3440, height: 1440, colorScheme: "dark" },
];

function itinerary(lab, agent) {
  const tasks = [
    ["Project and standing", "No project window opened."],
    ["Find file and word", "No project search opened."],
    ["Save and conflict", "No file was edited."],
    ["Read the diff", "No difference was opened."],
    !lab && process.platform === "win32" ? ["Terminal availability", "No Windows terminal explanation checked."] :
      ["Terminal and reload", "No shell, full-screen program or reattachment checked."],
    ["Local preview", "Needs the developer's server beside the editor and a visible page update."],
    ["Practice agent", "Needs a question, reply, review, apply and undo in the project."],
    ["Resume editing", "Needs an interruption and a return to the same line, caret and scroll."],
    ["Undo and restore", "Needs a setting changed by asking, undo, delete and restore."],
    ["Why is it slow?", "Needs a machine explanation from the asking field."],
    ["Restart AkashOS", "Needs previous work in the interface to check after restarting."],
  ];
  if (agent) tasks.push(["Project question (local stand-in)", "No read-only answer and source line checked."]);
  return tasks.map(([task, seen], index) => ({ step: index + 1, task, status: "not built yet", ms: null, seen, pictures: [] }));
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

async function openPlace({ page, photo, boot: initial, confirm }) {
  const line = await confirm(() => standing(initial));
  await enterNext(page);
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
    await photo("welcome");
    await welcome.click();
    await sample.waitFor();
  }
  assert(page.url() === `${windowOrigin()}/#next`, "Did not reach the #next window");
  if (await lab.isVisible()) {
    throw new NotBuilt('Only the "Workspace test" lab appeared, not the product.');
  }
  assert(!await alert.isVisible(), "The window showed an alert instead of the project.");
  if (!await place.isVisible()) {
    const label = await sample.isVisible() ? (await sample.innerText()).trim() : "Projects";
    throw new NotBuilt(`${label}. No ${projectName} button in Projects.`);
  }
  assert(line, "No service standing to compare with the place");
  let summary = place.getByText(line, { exact: true });
  if (line === "Everything is committed on day.") {
    const row = projects.getByRole("listitem").filter({ has: page.getByRole("button", { name: projectName, exact: true }) });
    summary = summary.or(row.getByRole("region", { name: "What changed" })
      .getByRole("heading", { name: "All committed on day", exact: true }));
  }
  await show(summary, "the project's standing in the overview");
  assert(await textInSight(summary), "The project's standing is out of sight in the overview.");
  await photo("place");
  await place.click();
  const opened = page.getByRole("region", { name: projectName, exact: true });
  // The project name is in the heading, not necessarily in the navigation bar.
  await opened.getByRole("heading", { name: projectName, exact: true }).click({ trial: true });
  const sentence = opened.getByText(line, { exact: true });
  await show(sentence, "the full standing of the open project");
  assert(await textInSight(sentence), "The open project's standing is outside the window.");
  await photo("open");
  return `Opened ${projectName}: ${line}`;
}

export async function checkStep(row, interact, serviceOnly) {
  let confirmed = false;
  async function probe(read) {
    const start = performance.now();
    try {
      return await read();
    } catch (error) {
      row.service = failure(error);
      throw error;
    } finally {
      row.serviceMs = (row.serviceMs ?? 0) + Math.round(performance.now() - start);
    }
  }
  async function confirm(read = serviceOnly) {
    const detail = await probe(read);
    assert(typeof detail === "string" && detail.length, "The service gave no evidence.");
    row.service = detail;
    confirmed = true;
    return detail;
  }
  try {
    const seen = await interact(confirm, probe);
    assert(typeof seen === "string" && seen.length, "No visible result.");
    assert(confirmed, "The visible result was not confirmed by the service.");
    row.seen = seen;
    row.status = "works";
  } catch (error) {
    row.seen = failure(error);
    row.status = "fails";
    if (!(error instanceof NotBuilt)) return;
    if (!row.service && serviceOnly) {
      try {
        await confirm();
      } catch (probeError) {
        if (!(probeError instanceof NotBuilt)) return;
      }
    }
    row.status = confirmed ? "service only" : "not built yet";
  }
}

async function visit(page, dir, steps, service, repo, started, questionOnly) {
  const { boot } = service;
  const first = questionOnly ? 12 : 1;
  page.setDefaultTimeout(windowTimeout(12_000));
  async function step(number, interact, serviceOnly) {
    const row = steps[number - 1];
    const start = number === first ? started : performance.now();
    const photo = async name => {
      const image = `${String(number).padStart(2, "0")}-${name}.png`;
      await page.screenshot({ path: join(dir, image) });
      row.pictures.push(image);
    };
    await checkStep(row, async (confirm, probe) => {
      if (number !== first && steps[0].status !== "works") throw new NotBuilt("No open project in #next.");
      try {
        return await interact({ page, boot, repo, photo, confirm, probe });
      } catch (error) {
        // Record the person's window before a service-only run changes it.
        if (page.url() === `${windowOrigin()}/#next`) await photo(error instanceof NotBuilt ? "window" : "error");
        throw error;
      }
    }, serviceOnly);
    row.ms = Math.round(performance.now() - start);
  }
  if (questionOnly) {
    return step(12, async context => {
      await openPlace({ ...context, confirm: context.probe });
      return askProject(context);
    });
  }
  await step(1, openPlace);
  await step(2, find, () => serviceSearch(boot, repo));
  await step(3, edit, () => serviceConflict(boot, repo));
  await step(4, compare, () => serviceDiff(boot, repo));
  if (service.shell) await step(5, service.shell);
  else if (process.platform === "win32") await step(5, terminal, () => terminalRefusal(boot));
  await step(6, preview);
  await step(7, context => practice(context, () => step(8, resumeEditing)), () => servicePractice(boot));
  await step(9, undoAndRestore, serviceHistory);
  await step(10, whySlow, serviceExplanation);
  await step(11, context => restartWindow(context, service));
}

function escape(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

export function dayHtml({ revision, binarySha256, imageSha256, projectAgentSha256, screen, steps }, dir) {
  const window = screen ? `${screen.width} x ${screen.height}, ${screen.colorScheme} · ` : "";
  const build = imageSha256
    ? `Docker image SHA-256 ${imageSha256.slice(0, 12)} · emulated Linux; not a speed measurement`
    : `akashd SHA-256 ${binarySha256.slice(0, 12)}` +
      (projectAgentSha256 ? ` · step 12 only: test-hooks SHA-256 ${projectAgentSha256.slice(0, 12)}, no model` : "");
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
    · ${window}${projectName} at ${revision.slice(0, 9)} · ${build} · — not run</p>
    <section><table><thead><tr><th>Step</th><th>Result</th><th>Time</th><th>What was visible</th></tr></thead>
    <tbody>${rows.join("")}</tbody></table></section>${images.join("")}</html>`;
}

export async function runDay(dir, repo, build, start, screen = dayScreens[1], agent) {
  const steps = itinerary(Boolean(build.imageSha256), agent);
  async function session(launch, copy, questionOnly) {
    const started = performance.now();
    try {
      await launch(service => withChrome(browser => withPage(browser, async page => {
        const { width, height, colorScheme } = screen;
        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme });
        await visit(page, dir, steps, service, copy, started, questionOnly);
      }), { checkGraphics: false }));
    } catch (error) {
      const row = questionOnly ? steps.at(-1) : steps.findLast(step => step.ms !== null) ?? steps[0];
      row.status = "fails";
      row.ms ??= Math.round(performance.now() - started);
      row.seen += ` Run interrupted: ${failure(error)}`;
    }
  }
  await session(start, repo, false);
  if (agent) {
    await session(run => withService(agent.binary, agent.sandbox, run, {
      project: agent.repo.path, testProjectAgent: true,
    }), agent.repo, true);
  }
  const result = { revision: repo.revision, ...build, projectAgentSha256: agent?.binarySha256,
    screen, steps, pass: steps.every(row => row.status === "works") };
  await writeFile(join(dir, "day.html"), dayHtml(result, dir));
  return result;
}

export function developerDay(executable, dir, screen, source, agentExecutable) {
  return withProjectCopy(executable, dir, ({ binary, sandbox, repo, binarySha256 }) => {
    const start = run => withService(binary, sandbox, run, { project: repo.path });
    const check = agent => runDay(dir, repo, { binarySha256 }, start, screen, agent);
    if (!agentExecutable) return check();
    return withProjectCopy(agentExecutable, dir, check, {
      revision: repo.revision, binarySha256: source?.projectAgentSha256,
    });
  }, source);
}
