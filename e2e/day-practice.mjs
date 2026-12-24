import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { windowTimeout } from "./contract.mjs";
import { grant, NotBuilt, projectName, route } from "./day-project.mjs";
import { action, answer, ask, named, onScreen, readLines, show, textInSight, type, undoKey, use } from "./day-ui.mjs";
import { pauseLine } from "./day-work.mjs";
import { still } from "./world/window.mjs";

const task = "Add a note to the project.";
const note = "practice-run.md";
const unmentioned = "practice-run.unmentioned.md";
const paths = [note, unmentioned];
const proof = "Practice used the answer. Only the requested note went in first, then both as reviewed. Each undo removed exactly what went in.";
const runs = async () => (await route("/api/run/updates", { after: 0 })).runs;

async function waitForRun(project_id, state, run_id) {
  const deadline = performance.now() + windowTimeout(15_000);
  for (;;) {
    const current = await runs();
    assert(current.length <= 1, "Expected only the practice run in this new store.");
    const [run] = current;
    if (run) {
      assert(run.project_id === project_id && run.by.agent === "practice" &&
        run.run_id && (!run_id || run.run_id === run_id), "Not the same practice agent on the project copy.");
      if (state === "undone" ? run.last.kind === "undone" : run.state === state) return run;
      assert(!["stopped", "failed"].includes(run.state), `Practice ${run.state} before ${state}.`);
    }
    assert(performance.now() < deadline, `Practice did not reach ${state}.`);
    await delay(150);
  }
}

async function absent(project_id, expected = paths) {
  const files = await route("/api/live/list", { project_id, path: "" });
  for (const path of expected) assert(!files.some(file => file.name === path), `${path} should not be in the project.`);
}

async function question(project_id) {
  const { run_id, name, question } = await waitForRun(project_id, "needs_you");
  assert(question?.state.is === "open" && question.before.trim(), "Practice did not ask an open question.");
  const choice = question.choices.findIndex(({ writes }) => writes.some(change =>
    change.path === note && !change.was.length && change.becomes.length));
  assert(choice !== -1, `Practice did not offer to add ${note} to its copy.`);
  await absent(project_id);
  return { run_id, name, question, choice, option: question.choices[choice] };
}

async function answered(project_id, { run_id, question, choice }) {
  const ready = await waitForRun(project_id, "ready", run_id);
  const reply = ready.question?.state;
  assert(ready.question?.question_id === question.question_id && reply?.is === "answered" &&
    reply.answer.with === "choice" && reply.answer.choice === choice && reply.read_ms != null &&
    reply.used?.path === note, "Practice did not read and use the selected answer.");
  await absent(project_id);
}

async function review({ run_id, option }) {
  const result = await route("/api/run/review", { run_id }).catch(async error => {
    if (!(error instanceof NotBuilt)) throw error;
    // A summary can name the additions before this build can show their lines.
    const { run, changed } = await route("/api/run/get", { run_id });
    assert(run.run_id === run_id && run.state === "ready" &&
      changed.some(change => change.path === note) &&
      changed.every(change => change.kind === "added" && paths.includes(change.path)),
    "The practice summary does not describe the expected additions.");
    const additions = changed.map(change => change.path).join(", ");
    throw new NotBuilt(`Practice read the answer. Added in its copy only: ${additions}. ${error.message}`);
  });
  assert(result.run_id === run_id && result.revision && !result.why_not && !result.outdated.length &&
    result.files.length === paths.length && result.blocks.length === paths.length,
  "Expected the two practice additions, nothing else.");
  const changes = [];
  for (const path of paths) {
    const file = result.files.find(file => file.path === path);
    const index = result.blocks.findIndex(block => block.path === path);
    assert(file?.kind === "added" && !file.runs_later && !file.changed_meanwhile &&
      result.blocks[index]?.standing.is === "fits", `The proposed addition of ${path} does not fit.`);
    if (path === unmentioned) {
      const handover = result.handed;
      assert(handover?.unsaid.includes(index) || handover?.sentences.some(s => s.unasked && s.blocks.includes(index)),
        "Review did not identify the unrequested file.");
    }
    const { path: reviewed, start, agent, now } = await route("/api/run/file", { run_id, path });
    assert(reviewed === path && start.is === "missing" && now.is === "missing" && agent.is === "text" && agent.text.trim(),
      `Practice did not propose a new text file at ${path}.`);
    const lines = agent.text.replaceAll("\r\n", "\n").replace(/\n$/, "").split("\n");
    if (path === note) {
      assert.deepEqual(lines, option.writes.find(write => write.path === note).becomes,
        "The reviewed change is not the one shown with the answer.");
    }
    changes.push({ path, text: agent.text, lines, block: index });
  }
  return { revision: result.revision, changes };
}

function selected(changes, includeExtra) {
  return changes.filter(change => includeExtra || change.path === note);
}

async function applied(project_id, run_id, changes, includeExtra) {
  const run = await waitForRun(project_id, "applied", run_id);
  assert(run.can_undo, "There is no way back from applying practice.");
  if (!includeExtra) await absent(project_id, [unmentioned]);
  for (const { path, text } of selected(changes, includeExtra)) {
    const disk = await route("/api/live/read", { project_id, path });
    assert(disk.text === text, `Apply did not write the reviewed text of ${path}.`);
  }
}

async function undone(project_id, run_id) {
  const run = await waitForRun(project_id, "undone", run_id);
  assert(!run.can_undo, "The practice change is still applied.");
  await absent(project_id);
}

export async function servicePractice(boot) {
  const { project_id } = grant(boot);
  assert(!(await runs()).length, "A run already started; not starting a second agent.");
  await route("/api/run/start", { project_id, task, with: { agent: "practice" } });
  const offer = await question(project_id);
  const { run_id, choice } = offer;
  await route("/api/run/answer", { run_id, question_id: offer.question.question_id, answer: { with: "choice", choice } });
  await answered(project_id, offer);
  for (const includeExtra of [false, true]) {
    const { revision, changes } = await review(offer);
    const blocks = selected(changes, includeExtra).map(change => change.block);
    await route("/api/run/apply", { run_id, revision, blocks });
    await applied(project_id, run_id, changes, includeExtra);
    await route("/api/run/undo", { run_id });
    await undone(project_id, run_id);
  }
  return proof;
}

export async function openReview(page) {
  const reply = page.getByRole("region", { name: "What became of your answer" });
  const receipt = action(reply, /^Review the result$/);
  const flag = action(page, /^\d+ needs? you\b.*F8/i);
  const place = page.getByRole("region", { name: projectName, exact: true });
  const heading = action(place, /^Review it$/);
  await show(receipt.or(flag).or(heading), "a way to review the practice result");
  for (const [button, label] of [[receipt, "Review the result"], [flag, "F8 flag"], [heading, "Review it"]]) {
    if (await onScreen(button)) {
      await button.click();
      return label;
    }
  }
  assert.fail("No review action is in sight after answering practice.");
}

const reviewPanel = page => page.getByRole("region", { name: "Review the result", exact: true });

export async function reviewChoice(page, includeExtra) {
  const panel = reviewPanel(page);
  const requested = panel.getByRole("button", { name: new RegExp(`^Apply 1 change to ${RegExp.escape(projectName)}$`, "i") });
  const all = panel.getByRole("button", {
    name: new RegExp(`^Apply all to ${RegExp.escape(projectName)}$`, "i"),
  });
  const consent = panel.getByRole("checkbox", {
    name: new RegExp(`^Include additional changes: ${RegExp.escape(unmentioned)}$`, "i"),
  });
  await show(requested.or(all), "the review decision");
  assert(await onScreen(requested) && await requested.isEnabled() && !await all.isVisible(),
    "Review does not default to excluding additional changes.");
  assert(await onScreen(consent) && !await consent.isChecked(),
    `Expected an unchecked choice naming ${unmentioned}.`);
  if (!includeExtra) return requested;
  await consent.click();
  await show(all, `Apply all to ${projectName}`);
  assert(await consent.isChecked() && await onScreen(all) && await all.isEnabled(),
    "Including the named extra file did not offer both changes.");
  return all;
}

export async function readChanges(page, changes, photo, untouched) {
  const panel = reviewPanel(page);
  const fromAgent = action(page.getByRole("region", { name: "Following the agent" }), /^Review the result$/);
  await show(panel.or(fromAgent), "the review or a way to open it from the agent");
  if (!await panel.isVisible()) await fromAgent.click();
  const sentences = panel.getByRole("region", { name: "The sentences", exact: true });
  const lines = panel.getByRole("region", { name: "The lines", exact: true });
  // The first row can exist above the viewport until the camera brings the review into place.
  await show(sentences.getByRole("button", { name: "Show the lines for sentence 1", exact: true }),
    "the first sentence in the review");
  if (await page.getByTestId("world").count()) await still(page);
  await reviewChoice(page, false);
  for (const change of changes) {
    const extra = change.path === unmentioned;
    const name = extra ? "Show the lines for change 2" : "Show the lines for sentence 1";
    const row = sentences.getByRole("button", { name, exact: true });
    assert(await onScreen(row), `No visible "${name}" row.`);
    if (extra) assert(await row.filter({ hasText: /missing from agent report/i }).filter({ hasText: unmentioned }).isVisible(),
      "The warning does not name the unrequested file.");
    await row.press("Enter");
    await untouched();
    await show(lines.and(page.locator(":focus")), "Enter moving focus to the lines without deciding");
    await show(lines.getByText(change.path, { exact: true }), `the proposed file ${change.path}`);
    const code = lines.getByRole("code").filter({ hasText: /\S/ });
    await readLines(page, code, change, photo, extra ? "unrequested" : "review");
    await reviewChoice(page, false);
  }
}

export async function practiceReceipt(page, result, extra = result) {
  const rows = reviewPanel(page).getByRole("list", { name: "What changed", exact: true }).getByRole("listitem");
  await show(rows.filter({ hasText: result }), `the ${result} receipt`);
  assert.equal(await rows.count(), extra ? 2 : 1, "Wrong number of files in the practice receipt.");
  for (const [path, outcome] of [[note, result], [unmentioned, extra]]) {
    if (!outcome) continue;
    const row = rows.filter({ hasText: new RegExp(`^${RegExp.escape(path)}\\s+${outcome}\\.?$`, "i") });
    assert(await onScreen(row), `No visible "${outcome}" receipt for ${path}.`);
  }
}

export async function resumeEditing(context) {
  const { page, boot, photo, confirm, probe } = context;
  const line = await pauseLine(context);
  const need = action(page, /^\d+ needs? you\b/i);
  assert(!await need.isVisible(), "Practice was already waiting before the edit; no interruption was observed.");
  await show(need, "the practice question flag while editing", 15_000);
  const { project_id } = grant(boot);
  const offer = await probe(() => question(project_id));
  await line.same();
  await photo("paused");
  await need.click();
  const panel = page.getByRole("region", { name: "A question", exact: true });
  await show(panel.getByText(offer.question.before.trim()), "the waiting practice question");
  await photo("interruption");
  await use(page, action(panel, /^Back to your line$/i), "Back to your line");
  await panel.waitFor({ state: "hidden" });
  // Do not click, focus or scroll the editor to help it recover.
  await line.same();
  await confirm(async () => {
    const waiting = await question(project_id);
    assert(waiting.run_id === offer.run_id && waiting.question.question_id === offer.question.question_id,
      "Returning to the line changed the pending question.");
    return `${await line.unsaved()} The same question is open and neither practice file is in the project.`;
  });
  await photo("returned");
  return `Back at ${line.location} with the same draft, caret and scroll.`;
}

export async function startPractice(page, photo) {
  const label = /^(?:start|try|run) (?:a )?practice (?:agent|run)\b/i;
  const start = page.getByRole("button", { name: label });
  if (!await start.isVisible()) {
    await ask(page, "Start a practice agent", false);
    const offer = page.getByRole("option", { name: label });
    await show(offer, "the practice agent in Ask");
    await photo("offer");
    await offer.click();
    await answer(page, start, "a named action to start a practice agent");
  }
  const instructions = named(page, ["textbox"], /task|what should (?:it|the agent) do/i);
  if (await instructions.isVisible()) await type(instructions, task);
  await photo("start");
  await start.click();
}

export async function practice({ page, boot, photo, confirm, probe }, whileWorking) {
  const { project_id } = grant(boot);
  await startPractice(page, photo);
  await show(page.getByRole("region", { name: "Following the agent" })
    .or(page.getByText(`Started a practice agent in ${projectName}.`)), "the practice run starting");
  await whileWorking();
  const offer = await probe(() => question(project_id));
  const questionPanel = page.getByRole("region", { name: "A question", exact: true });
  const need = action(page, /^\d+ needs? you\b/i);
  await show(questionPanel.or(need), "the question or a flag that needs an answer");
  if (!await questionPanel.isVisible()) await need.click();
  // Earlier windows identified practice in the question itself. Now its own panel names the run.
  const title = `Practice run ${offer.name}`;
  const heading = page.getByRole("article", { name: title, exact: true }).filter({ has: questionPanel })
    .getByRole("heading", { name: title, exact: true });
  const earlier = questionPanel.getByText(/\bpractice agent asks\b/i);
  await show(heading.or(earlier), "the practice label");
  await still(page);
  assert(await textInSight(heading, title) || await textInSight(earlier),
    "The active question must visibly identify the practice run.");
  await show(questionPanel.getByText(offer.question.before.trim()), "the sentence to answer");
  const choice = questionPanel.getByRole("radio", { name: `Answer ${offer.choice + 1}`, exact: true })
    .filter({ hasText: offer.option.answer });
  await show(choice.getByText(offer.option.effect), "what the choice will do");
  await photo("question");
  await use(page, choice, "practice choice");
  await use(page, action(questionPanel, /^Answer$/), "Answer");
  await probe(() => answered(project_id, offer));
  const reply = page.getByRole("region", { name: "What became of your answer" });
  await show(reply.getByText(offer.option.answer), "the answer I gave");
  await show(reply.getByRole("status").filter({ hasText: note }), "where the answer was used");
  await photo("answer");
  const opened = await openReview(page);
  const { changes } = await probe(() => review(offer)).catch(async error => {
    if (!(error instanceof NotBuilt)) throw error;
    const unavailable = page.getByText(/there is no work to judge/i);
    await show(unavailable.or(page.getByRole("region", { name: "Following the agent" })), "the review response");
    throw new NotBuilt(`Answered the practice question. "${opened}" opened the agent, not the changes.`);
  });
  const untouched = () => probe(async () => {
    const [run] = await runs();
    assert(run?.run_id === offer.run_id && run.state === "ready" && !run.can_undo,
      "Reading the lines or selecting files decided the review.");
    await absent(project_id);
  });
  await readChanges(page, changes, photo, untouched);
  const panel = reviewPanel(page);
  for (const includeExtra of [false, true]) {
    if (includeExtra) {
      await use(page, action(panel, /^Review again$/), "Review again");
      const again = await probe(() => review(offer));
      assert.deepEqual(again.changes, changes, "Review again offered different changes.");
    }
    const apply = await reviewChoice(page, includeExtra);
    await untouched();
    await photo(includeExtra ? "included" : "requested");
    await apply.click();
    await probe(() => applied(project_id, offer.run_id, changes, includeExtra));
    await practiceReceipt(page, "Put in", includeExtra ? "Put in" : "Left out");
    await photo(includeExtra ? "applied" : "requested-applied");
    await use(page, action(panel, /^(?:Undo: )?Take it out again\b/i), "Undo practice change", undoKey);
    await practiceReceipt(page, "Taken out", includeExtra ? "Taken out" : null);
    await probe(() => undone(project_id, offer.run_id));
    await photo(includeExtra ? "undone" : "requested-undone");
  }
  await confirm(() => proof);
  return "Enter opened each change. Applied only the requested note, then explicitly included the extra file. Undid both decisions.";
}
