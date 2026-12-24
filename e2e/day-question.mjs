import assert from "node:assert/strict";
import { windowOrigin } from "./contract.mjs";
import { file, grant, projectName, route } from "./day-project.mjs";
import { ask, escapeWorld, onScreen, show, textInSight } from "./day-ui.mjs";
import { position } from "./day-work.mjs";
import { projectStandIn } from "./service.mjs";
import { still } from "./world/window.mjs";

const question = "In this project, what hours does the timetable show even when nothing is planned?";
const report = "The timetable always includes 09:00 to 17:00.";
const finding = "WORKDAY fixes the minimum range.";
const source = "const WORKDAY: (i64, i64) = (9, 17);";
const runs = async () => (await route("/api/run/updates", { after: 0 })).runs;

export function checkProjectAnswer(project, original, { run, read, changed }, review) {
  assert(run.project_id === project && run.task === question && run.by.agent === "model" &&
    run.by.provider === "copilot" && run.by.model === projectStandIn && run.may_change.is === "nothing",
  "Not the read-only question sent to the local project stand-in.");
  assert(run.state === "ready" && run.read === 1 && read.length === 1 && read[0].path === file &&
    run.changed === 0 && !changed.length && run.report === report &&
    review.run_id === run.run_id && !review.files.length && !review.blocks.length && !review.outdated.length &&
    !review.wanted.length, "Expected one file read, a completed timetable answer and no changes.");
  const line = original.split(/\r?\n/).indexOf(source) + 1;
  const found = review.handed?.found;
  const place = found?.[0]?.place;
  assert(line > 0 && found?.length === 1 && found[0].says === finding && place?.path === file &&
    place.line === line && place.lines[line - place.first_line] === source,
  "The finding does not cite the actual WORKDAY declaration in timetable.rs.");
  return line;
}

// Count the declaration across the whole excerpt before checking which line is marked.
// A second copy on a neighbouring line would otherwise go unnoticed.
export async function checkSupportingLine(row, line) {
  const lines = row.locator("ol > li");
  const declaration = lines.locator(":scope > code").filter({ hasText: new RegExp(`^${RegExp.escape(source)}$`) });
  assert.equal(await declaration.count(), 1, "Expected one exact WORKDAY declaration in the finding.");
  const marked = declaration.locator("..");
  const number = marked.locator(":scope > span");
  assert.equal(await marked.getAttribute("aria-current"), "location", "The declaration must be the cited line.");
  assert.deepEqual(await number.allTextContents(), [String(line)], "Wrong line number beside the declaration.");
  // A single line has its number in the citation alone. With context, both must be readable.
  if (await lines.count() > 1) assert(await textInSight(number, String(line)), "The line number is out of sight.");
  assert(await textInSight(declaration, source), "The supporting declaration is out of sight.");
}

export async function askProject({ page, boot, repo, photo, confirm, probe }) {
  const { project_id } = grant(boot);
  let starts = 0;
  page.on("request", request => {
    if (request.url() === `${windowOrigin()}/api/run/start`) starts++;
  });
  const [reply, field] = await Promise.all([
    page.waitForResponse(r => r.url() === `${windowOrigin()}/api/glance` &&
      r.request().method() === "POST" && r.request().postDataJSON().query === question),
    ask(page, question, false),
  ]);
  const offer = await probe(async () => {
    assert(reply.ok(), `The project question returned HTTP ${reply.status()}.`);
    const [first] = (await reply.json()).offers;
    assert(first?.deed.do === "ask_project" && first.deed.project === project_id && first.deed.question === question &&
      first.label === `Ask about ${projectName}` && /Copilot.*reads.*files.*changes nothing/i.test(first.effect),
    "No read-only Copilot offer for this question in the granted project.");
    return first;
  });
  const selected = page.getByRole("option", { name: `${offer.label} ${offer.effect}`, exact: true, selected: true });
  await show(selected, "the selected project question");
  assert(await textInSight(selected, offer.label) && await textInSight(selected, offer.effect),
    "The offer does not visibly name the project, reader and read-only limit.");
  await photo("offer");
  await field.press("Enter");

  const panel = page.getByRole("article", { name: question, exact: true });
  const choose = panel.getByRole("button", { name: "Ask Copilot", exact: true });
  await show(choose, "an explicit choice of who may read the project");
  await still(page);
  const disclosure = "What Copilot reads goes to GitHub.";
  assert(await onScreen(choose) && await textInSight(panel.getByText(disclosure), disclosure),
    "The provider or what it receives is out of sight.");
  await photo("consent");
  assert(!(await probe(runs)).length && starts === 0, "Enter started a run before I chose Ask Copilot.");
  await choose.click();

  const answer = panel.getByRole("region", { name: question, exact: true });
  const heading = answer.getByRole("heading", { name: report, exact: true });
  await show(heading, "the timetable answer", 15_000);
  const line = await probe(async () => {
    const current = await runs();
    assert(current.length === 1 && starts === 1, "Expected exactly one project question to start.");
    const { run_id } = current[0];
    const detail = await route("/api/run/get", { run_id });
    const review = await route("/api/run/review", { run_id });
    return checkProjectAnswer(project_id, repo.original, detail, review);
  });
  const citation = `${file}, line ${line}`;
  const row = answer.getByRole("listitem").filter({ hasText: finding });
  const visit = row.getByRole("button", { name: citation, exact: true });
  await show(visit, "the finding's source link");
  await still(page);
  await photo("answer");
  assert(await textInSight(heading, report) && await textInSight(answer.getByText(projectStandIn), projectStandIn),
    "The answer or its local stand-in label is out of sight.");
  assert(await textInSight(row, finding) && await textInSight(visit, citation),
    "The finding and citation must both be visible.");
  await checkSupportingLine(row, line);

  await visit.click();
  const editor = page.getByRole("textbox", { name: file, exact: true });
  await show(editor, "the cited file in the editor");
  await still(page);
  await photo("line");
  const caret = await position(editor);
  const at = caret.text.slice(0, caret.start).split("\n").length - 1;
  assert(caret.focused && caret.start !== null && caret.start === caret.end && at + 1 === line &&
    caret.text.split("\n")[at] === source && await textInSight(editor, source),
  `The citation did not put the caret on the visible WORKDAY line at ${file}:${line}.`);
  await escapeWorld(page);
  assert(await textInSight(heading, report) && await textInSight(visit, citation),
    "Esc from the cited line did not return to the answer and its source link.");
  await photo("back");
  await confirm(async () => {
    const saved = await route("/api/live/read", { project_id, path: file });
    assert(saved.text === repo.original, "The timetable changed while asking the question.");
    await repo.checkClean();
    return `${projectStandIn}. One read-only run after consent, one file read, none changed. Git is clean.`;
  });
  return `Local stand-in: ${report} Followed the finding to ${file}:${line}.`;
}
