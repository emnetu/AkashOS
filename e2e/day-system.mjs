import assert from "node:assert/strict";
import { api, bootPath, ProtocolError, send } from "./contract.mjs";
import { NotBuilt, route } from "./day-project.mjs";
import { action, answer, ask, show, use } from "./day-ui.mjs";

const notePath = "/api/item/note-packing";
const history = async () => (await route("/api/history")).entries;
const bin = async () => (await route("/api/history?bin=true")).entries;
const settings = async () => (await route(bootPath())).settings;

async function dark() {
  assert((await settings()).appearance === "dark", "The service did not save dark appearance.");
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
  const change = await dark();
  await undo(change);
  await appearanceBack(change, original.appearance);
  const { item } = await route(notePath);
  const removal = await route(notePath, undefined, "DELETE");
  const seq = await deleted(item);
  assert.equal(removal.seq, seq, "The bin has a different deletion.");
  await undo(seq);
  return `Setting changed directly, not by asking. ${await restored(seq, item)}`;
}

async function openNote(page, note) {
  await ask(page, `Open my note "${note.title}"`);
  const result = action(page, new RegExp(RegExp.escape(note.title), "i"));
  const body = page.getByText(note.body.text.split("\n")[0]);
  await show(result.or(body), `the note "${note.title}"`);
  if (!await body.first().isVisible()) await result.click();
  await show(body, `the contents of "${note.title}"`);
}

export async function undoAndRestore({ page, photo, confirm }) {
  const original = await settings();
  assert(original.appearance !== "dark", "This fresh window already uses dark appearance.");
  await ask(page, "Make it dark");
  await answer(page, page.getByText(/(?:AkashOS|appearance) is (?:now )?dark\b|changed (?:appearance )?to dark/i),
    "a sentence confirming dark appearance");
  const change = await dark();
  await photo("dark");
  const shortcut = { key: "Alt+z", hint: /\bundo\b.*alt\s*\+?\s*z\b/i };
  await use(page, action(page, /^undo\b/i), "Undo appearance", shortcut);
  await show(page.getByText(/as before:.*(?:light|computer)|appearance (?:restored|undone)/i),
    "the original appearance restored");
  await appearanceBack(change, original.appearance);
  await photo("appearance-back");

  const { item } = await route(notePath);
  await openNote(page, item);
  await use(page, action(page, /^delete(?: (?:this )?note)?$/i), "Delete note");
  const title = RegExp.escape(item.title);
  await show(page.getByText(new RegExp(`deleted .*${title}|${title}.*(?:bin|deleted)`, "i")), "the note's deletion notice");
  const seq = await deleted(item);
  await photo("deleted");
  await use(page, action(page, /^(?:undo|bring it back|restore)\b/i), "Bring the note back", shortcut);
  await show(page.getByText(/\b(?:restored|brought back|back again|as before|undone)\b/i), "the note restored");
  await openNote(page, item);
  await confirm(() => restored(seq, item));
  await photo("restored");
  return `Asked for dark, undid it, deleted "${item.title}" and opened the recovered note.`;
}

// The runner has its own admitted window. Read just its first update, then
// close the subscription; never add a second stream to the person's page.
export async function serviceExplanation() {
  const response = await send("/api/stream", "POST", { machine: true });
  if (!response.ok) {
    const unsupported = response.status === 422 &&
      (await response.json()).message === "AkashOS did not understand that request.";
    if (!response.bodyUsed) await response.body?.cancel();
    if (response.status === 404 || unsupported) {
      throw new NotBuilt(`The stream does not accept machine readings in this build (${response.status}).`);
    }
    throw new ProtocolError(`/api/stream: HTTP ${response.status}`);
  }
  let buffer = "";
  for await (const chunk of response.body.pipeThrough(new TextDecoderStream())) {
    buffer += chunk;
    const end = buffer.indexOf("\n");
    if (end === -1) continue;
    const { source, current, why_slow } = JSON.parse(buffer.slice(0, end));
    assert(source === "machine" && current?.scope && Number.isSafeInteger(current.at_ms) &&
      typeof why_slow === "string" && why_slow.trim(), "The service sent no dated machine explanation.");
    return why_slow;
  }
  assert.fail("The stream ended without a machine reading.");
}

export async function whySlow({ page, photo, confirm }) {
  await ask(page, "Why is my computer slow?");
  await answer(page, page.getByText(/processor|memory|storage|slowdown|readings|disk space|CPU|computer load|container|measure/i),
    "an explanation of the computer's load or what AkashOS cannot measure");
  const explanation = await confirm();
  await show(page.getByText(explanation), "the explanation from the current machine reading");
  await photo("explanation");
  return explanation;
}
