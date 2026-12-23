import { pathToFileURL } from "node:url";
import { ask, glance, ProtocolError } from "./contract.mjs";
import { scripted, deckQuery } from "./requests.mjs";
import { practiceCases } from "./practice.mjs";

const bodyKind = {
  email: "email", metric: "metric", chart: "metric", media: "media",
  todo: "todo", note: "note", file: "file", agenda: "event",
};

// Choose the nearer 10:00 and keep that offset from planting through the last ask.
export function scoreOffset(now = new Date()) {
  const minutes = (10 - now.getUTCHours()) * 60 - now.getUTCMinutes();
  return minutes < -12 * 60 ? minutes + 24 * 60 : minutes;
}

function isScriptedCase(entry) {
  if (!Array.isArray(entry) || entry.length !== 2) return false;
  const [request, expected] = entry;
  if (typeof request !== "string" || !request.trim() || !expected || typeof expected !== "object") return false;
  const kinds = Object.entries(expected);
  return kinds.length > 0 && kinds.every(([kind, ids]) => Object.hasOwn(bodyKind, kind) &&
    Array.isArray(ids) && ids.length > 0 && ids.every(id => typeof id === "string" && id.length > 0));
}

async function loadExam(path) {
  // An import error can quote a line of the private module.
  const { exam2 } = await import(pathToFileURL(path).href).catch(() => {
    throw new Error("Could not load AKASH_EXAM; check the module path and syntax");
  });
  if (!Array.isArray(exam2) || !exam2.length || !exam2.every(isScriptedCase)) {
    throw new Error("AKASH_EXAM must export a nonempty exam2 in the scripted format");
  }
  return exam2;
}

export function judge(expected, { view, notice }) {
  if (notice) return "notice";
  if (view?.version !== 1 || !view.id || !Array.isArray(view.cards)) return "invalid_view";
  if (view.provenance?.by !== "local") return "provenance";
  const actual = new Map();
  for (const card of view.cards) {
    const items = card?.items ?? [];
    if (!Array.isArray(items)) return "invalid_view";
    if (card?.kind === "answer" && !items.length) continue;
    if (!Object.hasOwn(bodyKind, card?.kind)) return "invalid_card";
    if (!actual.has(card.kind)) actual.set(card.kind, new Set());
    for (const item of items) {
      if (!item?.id || item.body?.kind !== bodyKind[card.kind]) return "wrong_item_kind";
      actual.get(card.kind).add(item.id);
    }
  }
  if (actual.size !== Object.keys(expected).length) return "card_kinds";
  for (const [kind, ids] of Object.entries(expected)) {
    const found = actual.get(kind);
    if (!found) return "card_kinds";
    if (ids.some(id => !found.has(id))) return "missing_items";
    if (found.size !== ids.length) return "extra_items";
  }
  return null;
}

export async function scoreSet(cases, {
  utcOffsetMin = scoreOffset(), includeMisses = false, query = request => ask(request, true, utcOffsetMin),
} = {}) {
  const failures = {};
  const misses = [];
  let passed = 0;
  for (const [request, expected] of cases) {
    let reason;
    try {
      reason = judge(expected, await query(request));
    } catch (error) {
      if (error instanceof ProtocolError) reason = "protocol";
      else if (error.name === "TimeoutError") reason = "timeout";
      else if (error instanceof TypeError && error.cause) reason = "transport";
      else if (!includeMisses) throw new Error("Private set scoring failed unexpectedly");
      else throw error;
    }
    if (reason) {
      failures[reason] = (failures[reason] ?? 0) + 1;
      if (includeMisses) misses.push({ request, reason });
    } else {
      passed++;
    }
  }
  return { passed, total: cases.length, rate: passed / cases.length, failures,
    ...(includeMisses && { misses }) };
}

export async function score({ utcOffsetMin = scoreOffset() } = {}) {
  const path = process.env.AKASH_EXAM;
  const exam = path === undefined ? undefined : await loadExam(path);
  const top = await glance(deckQuery, 1, utcOffsetMin);
  const deckFirst = top.hits[0]?.item?.id === "file-tokyo-deck";
  const publicSet = await scoreSet(scripted, { utcOffsetMin, includeMisses: true });
  const practice = await scoreSet(practiceCases, { utcOffsetMin });
  const result = { deckFirst, publicSet, practice };
  let pass = deckFirst && publicSet.rate === 1 && practice.rate === 1;
  if (exam) {
    const { passed, total, failures } = await scoreSet(exam, { utcOffsetMin });
    result.exam2 = { passed, total, failures };
    pass &&= passed === total;
  }
  return { ...result, pass };
}
