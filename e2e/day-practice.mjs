import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { grant, NotBuilt, route } from "./day-project.mjs";
import { action, answer, ask, named, show, type, use } from "./day-ui.mjs";

const task = "Add a note to the project.";
const path = "practice-run.md";
const runs = async () => (await route("/api/run/updates", { after: 0 })).runs;

async function waitForRun(project_id, state, run_id) {
  const deadline = performance.now() + 15_000;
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

async function absent(project_id) {
  const files = await route("/api/live/list", { project_id, path: "" });
  assert(!files.some(file => file.name === path), `${path} should not be in the project.`);
}

async function question(project_id) {
  const { run_id, question } = await waitForRun(project_id, "needs_you");
  assert(question?.state.is === "open" && question.before.trim(), "Practice did not ask an open question.");
  const choice = question.choices.findIndex(({ writes }) =>
    writes.length === 1 && writes[0].path === path && !writes[0].was.length && writes[0].becomes.length);
  assert(choice !== -1, `Practice did not offer to add ${path} to its copy.`);
  await absent(project_id);
  return { run_id, question, choice, option: question.choices[choice] };
}

async function review(project_id, { run_id, question, choice, option }) {
  const ready = await waitForRun(project_id, "ready", run_id);
  const reply = ready.question?.state;
  assert(ready.question?.question_id === question.question_id && reply?.is === "answered" &&
    reply.answer.with === "choice" && reply.answer.choice === choice && reply.read_ms != null &&
    reply.used?.path === path, "Practice did not read and use the selected answer.");
  await absent(project_id);
  const result = await route("/api/run/review", { run_id }).catch(error => {
    if (!(error instanceof NotBuilt)) throw error;
    throw new NotBuilt(`Practice asked, read the answer and reached review. ${error.message}`);
  });
  const [file] = result.files;
  assert(result.run_id === run_id && result.revision && !result.why_not && !result.outdated.length &&
    result.files.length === 1 && file.path === path && file.kind === "added" && !file.runs_later,
  `The practice review must only add ${path}.`);
  // Newer reviews select blocks. Never apply more than the addition we read.
  const apply = { run_id, revision: result.revision };
  if (result.blocks) {
    const [block] = result.blocks;
    assert(result.blocks.length === 1 && block.path === path && block.standing.is === "fits",
      "The practice review contains other or conflicting changes.");
    apply.blocks = [0];
  } else {
    assert(file.standing.is === "fits", "The practice change does not fit.");
  }
  const { start, agent, now } = await route("/api/run/file", { run_id, path });
  const lines = option.writes[0].becomes;
  assert(start.is === "missing" && now.is === "missing" && agent.is === "text" &&
    agent.text.replaceAll("\r\n", "\n").replace(/\n$/, "") === lines.join("\n"),
  "The reviewed change is not the one shown with the answer.");
  return { apply, text: agent.text, lines };
}

async function applied(project_id, run_id, text) {
  const run = await waitForRun(project_id, "applied", run_id);
  const disk = await route("/api/live/read", { project_id, path });
  assert(run.can_undo && disk.text === text, "Apply did not write the reviewed text with a way back.");
}

async function undone(project_id, run_id) {
  const run = await waitForRun(project_id, "undone", run_id);
  assert(!run.can_undo, "The practice change is still applied.");
  await absent(project_id);
  return `Practice used the reply. Only ${path} was reviewed, written as shown and removed by undo.`;
}

export async function servicePractice(boot) {
  const { project_id } = grant(boot);
  assert(!(await runs()).length, "A run already started; not starting a second agent.");
  await route("/api/run/start", { project_id, task, with: { agent: "practice" } });
  const offer = await question(project_id);
  const { run_id, choice } = offer;
  await route("/api/run/answer", { run_id, question_id: offer.question.question_id, answer: { with: "choice", choice } });
  const { apply, text } = await review(project_id, offer);
  await route("/api/run/apply", apply);
  await applied(project_id, run_id, text);
  await route("/api/run/undo", { run_id });
  return undone(project_id, run_id);
}

export async function practice({ page, boot, photo, confirm }) {
  const { project_id } = grant(boot);
  const start = action(page, /^(?:start|try|run) (?:a )?practice (?:agent|run)\b/i);
  if (!await start.isVisible()) {
    await ask(page, "Start a practice agent");
    await answer(page, start, "a named action to start a practice agent");
  }
  const instructions = named(page, ["textbox"], /task|what should (?:it|the agent) do/i);
  if (await instructions.isVisible()) await type(instructions, task);
  await start.click();
  const offer = await question(project_id);
  const choice = named(page, ["button", "option", "radio"], new RegExp(RegExp.escape(offer.option.answer), "i"));
  const need = action(page, /needs? you\b|^answer\b|^open question\b/i);
  await show(choice.or(need), "the question or a flag that needs an answer");
  if (!await choice.isVisible()) await need.click();
  await show(page.getByText(/\bpractice\b/i), "the practice label");
  await show(page.getByText(offer.question.before.trim()), "the sentence to answer");
  await show(page.getByText(offer.option.effect), "what the choice will do");
  await photo("question");
  await use(page, choice, "practice choice");
  const submit = action(page, /^(send (?:my )?answer|answer|send|let it go on)\b/i);
  if (await submit.isVisible()) await submit.click();

  const { text, lines } = await review(project_id, offer);
  const open = action(page, /^(?:review|see (?:the )?(?:result|changes)|read (?:the )?result)\b/i);
  const apply = action(page, /^(?:apply|put (?:it|this|these|\d+ changes?) in)\b/i);
  await show(open.or(apply), "a way to review the practice result");
  if (!await apply.isVisible()) await open.click();
  await show(page.getByText(path), `the proposed file ${path}`);
  const expand = action(page, /^(?:show|see|read) (?:the )?(?:lines|diff)\b/i);
  if (await expand.isVisible()) await expand.click();
  for (const line of lines.filter(Boolean)) await show(page.getByText(line), "the proposed text in the review");
  await photo("review");
  await use(page, apply, "Apply");
  await applied(project_id, offer.run_id, text);
  await show(page.getByText(/\b(?:applied|put in|added to (?:the |your )?project)\b/i), "the applied change");
  await photo("applied");
  await use(page, action(page, /^(?:undo|take it out)\b/i), "Undo practice change",
    { key: "Alt+z", hint: /\bundo\b.*alt\s*\+?\s*z\b/i });
  await show(page.getByText(/\b(?:undone|taken out|removed from (?:the |your )?project)\b/i), "the undo result");
  await confirm(() => undone(project_id, offer.run_id));
  await photo("undone");
  return `Answered the practice agent, read ${path}, applied it and took it out again.`;
}
