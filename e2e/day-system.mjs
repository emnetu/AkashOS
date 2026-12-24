import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { api, bootPath, ProtocolError, send, windowTimeout } from "./contract.mjs";
import { currentStanding, file, grant, NotBuilt, projectName, route } from "./day-project.mjs";
import {
  action, answer, ask, crowdedPanels, enterNext, escapeWorld, onScreen, reloadWorld, requireContent, show, textInSight,
  undoKey, use,
} from "./day-ui.mjs";
import { still } from "./world/window.mjs";

const notePath = "/api/item/note-packing";
const history = async () => (await route("/api/history")).entries;
const bin = async () => (await route("/api/history?bin=true")).entries;
const settings = async () => (await route(bootPath())).settings;

// The test project itself contains these questions and some of the expected replies.
function responseText(page, text) {
  return page.getByText(text).filter({ visible: true }).and(page.locator(
    ":not(textarea, [role=textbox], [role=textbox] *, [role=listbox] *, code, code *, pre, pre *)"));
}

// The Windows day grants a folder, never a terminal worker. No command is sent.
export async function terminalRefusal(boot) {
  const response = await send("/api/live/terminal/open", "POST", {
    project_id: grant(boot).project_id, size: { cols: 80, rows: 24 },
  });
  assert.equal(response.status, 503, "Expected the project without a terminal worker to refuse a shell (503).");
  const { message } = await response.json();
  assert.equal(message, "The isolated terminal is unavailable for this project.",
    "The service failure did not explain the missing terminal.");
  assert.equal((await route(bootPath())).live.terminals.length, 0, "A terminal started despite the refusal.");
  return `${message} HTTP 503, no session.`;
}

export async function openTerminal(page) {
  const open = action(page, /^(?:(?:open|start|show) (?:a )?)?terminal\b/i);
  if (await onScreen(open) && await open.isEnabled()) await open.click();
  else await ask(page, "Open a terminal");
}

export async function terminal({ page, confirm, photo }) {
  const unavailable = responseText(page, /\b(?:terminal|shell)s?\b/i).filter({
    hasText: /\bunavailable|(?:not|isn['’]t|aren['’]t) (?:available|supported)|(?:can['’]t|cannot) (?:open|start|run)|(?:only|needs?|requires?) .*\b(?:linux|docker)\b|no (?:terminal|shell)s? on windows/i,
  });
  if (!await unavailable.count()) await openTerminal(page);
  await confirm();
  await answer(page, unavailable, "why this project cannot open a terminal");
  assert(await onScreen(unavailable.first()), "The terminal explanation is outside the window.");
  const line = (await unavailable.first().innerText()).trim();
  await photo("unavailable");
  return `Windows: ${line} No Linux shell or reload tested.`;
}

async function savedWork(boot) {
  const project = grant(boot);
  const { places, view } = await route("/api/world");
  const place = places.find(p => p.id === project.place);
  assert(place?.project === project.project_id && place.name === projectName && place.spot && view,
    "No saved place and viewpoint for the granted project.");
  const { text } = await route("/api/live/read", { project_id: project.project_id, path: file });
  const { runs } = await route("/api/run/updates", { after: 0 });
  assert(runs.every(run => run.project_id === project.project_id && run.by.agent === "practice"),
    "A practice run no longer belongs to the project.");
  return {
    place: place.id, spot: place.spot, view, text, settings: boot.settings,
    history: (await history()).map(entry => [entry.seq, entry.undoes]),
    note: (await route(notePath)).item,
    runs: runs.map(run => [run.run_id, run.state, run.question?.question_id, run.question?.state, run.last.kind]),
  };
}

async function reloadUnkept(page, photo, probe, projectZoom) {
  // Reload only after the service has saved the camera move, not just after the animation.
  async function savedZoom(matches, description) {
    const deadline = performance.now() + windowTimeout(5_000);
    for (;;) {
      const { view } = await probe(() => route("/api/world"));
      if (view && matches(view.zoom)) return view.zoom;
      assert(performance.now() < deadline, `The service did not save ${description}.`);
      await delay(100);
    }
  }

  await escapeWorld(page);
  const overview = page.getByRole("list", { name: "Projects" });
  if (!await overview.isVisible()) {
    const everything = page.getByRole("navigation", { name: "Where you are" })
      .getByRole("button", { name: /^Everything\b/ });
    assert(await onScreen(everything), "No way back to Everything after leaving the editor.");
    await everything.click();
  }
  await show(overview, "Everything before asking away from the project");
  await still(page);
  await photo("overview");
  // Esc leaves the project selected. Asking there would test a project answer instead.
  const far = await savedZoom(zoom => zoom < projectZoom, "the overview");
  await reloadWorld(page, "reloading Everything");
  // The project row can also announce the standing. Its name has a separate span.
  const project = overview.locator("button.project-row").filter({
    has: page.getByText(projectName, { exact: true }), visible: true,
  });
  assert(await onScreen(project) && await textInSight(project, projectName),
    "The overview did not return before asking.");
  assert.equal(await overview.locator("[data-testid=place-card][data-chosen]").count(), 0,
    "The project is still selected after reloading Everything.");
  const words = "What needs a reply?";
  await ask(page, words);
  const answer = page.getByRole("article", { name: words, exact: true });
  const keep = answer.getByRole("button", { name: "Keep", exact: true });
  await show(keep, "a temporary answer that can be kept");
  await still(page);
  assert(await onScreen(keep) && await textInSight(answer.getByRole("heading", { level: 1 })),
    "The temporary answer or its Keep button is out of sight.");
  await photo("unkept");
  await savedZoom(zoom => zoom > far, "the view of the unkept answer");
  assert.equal((await probe(() => route("/api/canvas"))).length, 0, "The temporary answer was kept.");
  await reloadWorld(page, "reloading with an unkept answer open");
  assert(!await answer.isVisible(), "The temporary answer survived reload without being kept.");
  await photo("reloaded");
}

export async function restartWindow({ page, photo, probe, confirm }, { restart, servicePids, containers }) {
  const opened = page.getByRole("region", { name: projectName, exact: true });
  const location = opened.getByRole("heading", { name: projectName, exact: true });
  // At the end of a long answer the heading can be above the camera.
  const breadcrumb = page.getByRole("navigation", { name: "Where you are" })
    .getByRole("button", { name: projectName, exact: true });
  assert(await textInSight(location, projectName) || await textInSight(breadcrumb, projectName),
    "The open project's name is out of sight before restart.");
  await photo("before");
  const before = await probe(() => route(bootPath()));
  const saved = await probe(() => savedWork(before));
  // Discard the old document and stream. A service restart invalidates both window proofs.
  await page.goto("about:blank");
  const after = await probe(restart);
  await confirm(async () => {
    let source;
    if (containers) {
      assert(containers.length === 2 && containers[0].service !== containers[1].service &&
        containers[0].tools !== containers[1].tools, "Both lab containers must restart.");
      source = `New service and tools containers (${containers.map(c => c.service.slice(0, 12)).join(" to ")})`;
    } else {
      assert(servicePids.length === 2 && servicePids[0] !== servicePids[1], "The service did not restart.");
      source = `PID ${servicePids.join(" to ")}`;
    }
    assert.notEqual(grant(before).project_id, grant(after).project_id, "The old grant survived a restart.");
    const restored = await savedWork(after);
    for (const key of Object.keys(saved)) {
      assert.deepEqual(restored[key], saved[key], `Restart changed the saved ${key}.`);
    }
    return `${source}, new grant. Same place, view, saved file, settings, note and history. ` +
      `Practice runs and questions retained: ${restored.runs.length}.`;
  });
  await enterNext(page);
  await show(location, "the previous project without selecting it again");
  const { line } = await probe(() => currentStanding(grant(after)));
  const standing = opened.getByText(line);
  await show(standing, "the restored project's current standing");
  // Let the camera finish returning without scrolling or moving it ourselves.
  await still(page);
  await requireContent(page, "restart");
  const deadline = performance.now() + windowTimeout(5_000);
  const inSight = async () => await textInSight(location, projectName) && await textInSight(standing, line);
  while (!await inSight() && performance.now() < deadline) {
    await delay(50);
  }
  const returned = await inSight();
  await photo(returned ? "returned" : "standing-hidden");
  await reloadUnkept(page, photo, probe, saved.view.zoom);
  assert(returned, "The restored project name or standing was outside the window. Esc and reload kept work in sight.");
  return `Reopened at ${projectName} without choosing it again: ${line} Work remained in sight after Esc and reload.`;
}

async function changedAppearance(value) {
  assert((await settings()).appearance === value, `The service did not save ${value} appearance.`);
  const change = (await history()).find(entry => entry.target?.setting === "appearance");
  assert(change?.target.what === "setting" && change.by.who === "person" && change.can_undo,
    "The appearance change is missing from undo history.");
  return change.seq;
}

async function checkUndo(seq) {
  assert((await history()).some(entry => entry.undoes === seq && entry.by.who === "person"),
    "History did not take back the requested change.");
}

async function appearanceBack(seq, original) {
  await checkUndo(seq);
  assert((await settings()).appearance === original, "Undo did not restore the original appearance.");
}

async function deleted(note) {
  const response = await send(notePath);
  await response.body?.cancel();
  assert.equal(response.status, 404, "The deleted note is still available.");
  const change = (await bin()).find(entry => entry.target?.id === note.id);
  assert(change?.target.what === "item" && change.by.who === "person" && change.name === note.title &&
    change.bin_until_ms > change.at_ms && change.can_undo, "The deleted note is not recoverable from the bin.");
  return change.seq;
}

async function restored(seq, note) {
  await checkUndo(seq);
  assert(!(await bin()).some(entry => entry.target?.id === note.id), "The restored note is still in the bin.");
  assert.deepEqual((await route(notePath)).item, note, "Undo did not restore the original note.");
  return "Appearance returned to its original value. The note was restored intact. History links both undos.";
}

async function undo(seq) {
  const result = await route(`/api/history/${seq}/undo`, {});
  assert(result.outcome === "done" && result.change.undoes === seq, "The service refused the undo.");
}

export async function serviceHistory() {
  const original = await settings();
  assert(original.appearance !== "dark", "The setting already changed; not replaying the action.");
  await history();
  await (await api("/api/settings", "PUT", { ...original, appearance: "dark" })).arrayBuffer();
  const change = await changedAppearance("dark");
  await undo(change);
  await appearanceBack(change, original.appearance);
  const { item } = await route(notePath);
  const removal = await route(notePath, undefined, "DELETE");
  const seq = await deleted(item);
  assert.equal(removal.seq, seq, "The bin has a different deletion.");
  await undo(seq);
  return `Setting changed directly, not by asking. ${await restored(seq, item)}`;
}

export async function openNote(page, note) {
  await ask(page, `Open my note "${note.title}"`);
  const result = action(page, new RegExp(`^(?:Open )?["“]?${RegExp.escape(note.title)}["”]?$`, "i"));
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: note.title, exact: true }) }).last();
  // A leading dash in the saved note becomes a list marker, not part of the text.
  const first = note.body.text.split(/\r?\n/)[0].replace(/^- /, "");
  const body = card.getByText(first);
  await show(result.or(body), `the note "${note.title}"`);
  if (!await body.first().isVisible()) await result.click();
  await show(body, `the contents of "${note.title}"`);
  await body.hover({ trial: true });
  assert(await textInSight(body), `The contents of "${note.title}" are out of sight.`);
  return card;
}

const undoButton = page => action(page, /^undo(?:\s+ctrl\s*\+?\s*z)?$/i);

export async function bringBack(page, title) {
  const restore = action(page, /^(?:bring it back|put it back|restore)(?:\s+ctrl\s*\+?\s*z)?$/i);
  await use(page, await onScreen(restore) ? restore : undoButton(page), "Bring the note back", undoKey);
  const receipt = responseText(page, `Brought back ${title}.`);
  await show(receipt, "the note restored");
  assert(await textInSight(receipt, title), "The note's recovery notice is out of sight.");
}

export async function undoAndRestore({ page, photo, confirm, probe }) {
  let crowding;
  async function capture(name) {
    await still(page);
    await photo(name);
    const [problem] = await crowdedPanels(page);
    if (problem) crowding ??= `${name}: ${problem}`;
  }
  const original = await settings();
  assert(original.appearance === "auto", "This fresh window is not following the computer's appearance.");
  const target = await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches) ? "light" : "dark";
  await ask(page, `Make it ${target}`);
  const changed = new RegExp(`(?:AkashOS|appearance) is (?:now )?${target}\\b|changed (?:appearance )?to ${target}`, "i");
  await answer(page, responseText(page, changed), `a sentence confirming ${target} appearance`);
  const change = await changedAppearance(target);
  await capture(target);
  await use(page, undoButton(page), "Undo appearance", undoKey);
  await show(page.getByText(/as before:.*(?:light|dark|computer)|appearance (?:restored|undone)/i),
    "the original appearance restored");
  await appearanceBack(change, original.appearance);
  await capture("appearance-back");

  const { item } = await route(notePath);
  const card = await openNote(page, item);
  await capture("note");
  const remove = action(card, /^delete(?: (?:this )?note)?$/i);
  if (await onScreen(remove)) await remove.click();
  else await ask(page, `Delete my note "${item.title}"`);
  const title = RegExp.escape(item.title);
  const notice = responseText(page, new RegExp(`deleted .*${title}|${title}.*(?:bin|deleted)`, "i"));
  const refusalText = /can(?:['’]t|not) delete (?:things|notes?) yet/i;
  const explanation = card.getByRole("paragraph").filter({ hasText: refusalText });
  const status = page.getByRole("status").filter({ hasText: refusalText });
  await show(notice.or(explanation).or(status), "the note's deletion notice");
  // A card can also announce its message in a one-pixel status box.
  const refusal = await explanation.isVisible() ? explanation : status;
  if (await refusal.isVisible()) {
    await refusal.hover({ trial: true });
    assert(await textInSight(refusal), "The deletion refusal is outside the window.");
    const reason = (await refusal.innerText()).trim();
    const current = await probe(() => route(notePath));
    assert.deepEqual(current.item, item, "The note changed despite the refusal.");
    throw new NotBuilt(`Asked for ${target}, undid it and opened "${item.title}". ${reason}`);
  }
  const seq = await deleted(item);
  await capture("deleted");
  await bringBack(page, item.title);
  await openNote(page, item);
  await confirm(() => restored(seq, item));
  await capture("restored");
  assert(!crowding, `Appearance and note restored, but ${crowding}`);
  return `Asked for ${target}, undid it, deleted "${item.title}" and opened the recovered note. No empty panel crowded out another.`;
}

// The runner has its own admitted window. Read just its first update, then
// close the subscription; never add a second stream to the person's page.
export async function firstUpdate(subscription) {
  const response = await send("/api/stream", "POST", subscription);
  if (!response.ok) {
    const unsupported = response.status === 422 &&
      (await response.json()).message === "AkashOS did not understand that request.";
    if (!response.bodyUsed) await response.body?.cancel();
    if (response.status === 404 || unsupported) {
      const source = subscription.machine ? "machine readings" : "terminal screens";
      throw new NotBuilt(`The stream does not accept ${source} in this build (${response.status}).`);
    }
    throw new ProtocolError(`/api/stream: HTTP ${response.status}`);
  }
  let buffer = "";
  for await (const chunk of response.body.pipeThrough(new TextDecoderStream())) {
    buffer += chunk;
    const end = buffer.indexOf("\n");
    if (end === -1) continue;
    return JSON.parse(buffer.slice(0, end));
  }
  assert.fail("The stream ended without an update.");
}

export async function serviceExplanation() {
  const { source, current, why_slow } = await firstUpdate({ machine: true });
  assert(source === "machine" && current?.scope && Number.isSafeInteger(current.at_ms) &&
    typeof why_slow === "string" && why_slow.trim(), "The service sent no dated machine explanation.");
  return why_slow;
}

export async function whySlow({ page, photo, confirm }) {
  await ask(page, "Why is my computer slow?");
  const explanation = await confirm();
  const shown = responseText(page, explanation);
  await answer(page, shown, "the explanation from the current machine reading");
  await still(page);
  assert(await onScreen(shown.first()), "The machine explanation is outside the window.");
  await photo("explanation");
  return explanation;
}
