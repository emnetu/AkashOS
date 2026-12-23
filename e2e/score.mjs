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

export function claimsNothing(headline) {
  if (typeof headline !== "string") return false;
  const text = headline.trim();
  return /^(?:(?:yes|no),\s+)?nothing\b/i.test(text) ||
    /^no\s+(?:matches|results|items|(?:unread )?emails?|(?:finished )?tasks|photos|files|notes|numbers|events)\b/i.test(text);
}

function judgeStatement(statement, lines) {
  const refusal = /\b(?:can['\u2019]t|cannot|can not|unable to) (?!find\b)[^.!?]*\byet\b|\bnot (?:yet )?supported\b/i;
  const refused = lines.some(line => refusal.test(line));
  if (statement === "cannot") return refused ? null : "no_refusal";
  const absent = lines.some(line => claimsNothing(line) ||
    /\b(?:not written down anywhere|not found|couldn['\u2019]t find|could not find)\b/i.test(line));
  return absent && !refused ? null : "no_absence";
}

export function judge(expected, { view, notice }) {
  if (notice) {
    if (!expected.statement || notice.reason !== "nothing_found" || view) return "notice";
    return judgeStatement(expected.statement, [notice.title, notice.detail]);
  }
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
  if (expected.statement) {
    if (!view.cards.length) return "invalid_view";
    // Never count the echoed request or words in a retrieved item as the agent's reply.
    const answers = view.cards.filter(card => card.kind === "answer").map(card => card.note);
    const reason = judgeStatement(expected.statement, [view.title, view.summary, ...answers]);
    if (reason || !actual.size) return reason;
    return expected.related ? judgeCards(expected.related, actual) : "extra_items";
  }
  return judgeCards(expected, actual);
}

function judgeCards(expected, actual) {
  if (expected.oneOf) {
    const reasons = expected.oneOf.map(choice => judgeCards(choice, actual));
    if (reasons.includes(null)) return null;
    return reasons.find(reason => reason !== "card_kinds") ?? "card_kinds";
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
