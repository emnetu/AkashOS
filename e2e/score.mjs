import { ask, glance, ProtocolError } from "./contract.mjs";
import { scripted, deckQuery } from "./requests.mjs";
import { heldOut } from "./held-out.mjs";

const bodyKind = {
  email: "email", metric: "metric", chart: "metric", media: "media",
  todo: "todo", note: "note", file: "file", agenda: "event",
};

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

export async function scoreSet(cases, { heldBack = false, query = ask } = {}) {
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
      else if (heldBack) throw new Error("Held-out scorer failed unexpectedly");
      else throw error;
    }
    if (reason) {
      failures[reason] = (failures[reason] ?? 0) + 1;
      if (!heldBack) misses.push({ request, reason });
    } else {
      passed++;
    }
  }
  return { passed, total: cases.length, rate: passed / cases.length, failures,
    ...(!heldBack && { misses }) };
}

export async function score() {
  const top = await glance(deckQuery, 1);
  const deckFirst = top.hits[0]?.item?.id === "file-tokyo-deck";
  const publicSet = await scoreSet(scripted);
  const holdout = await scoreSet(heldOut, { heldBack: true });
  return { deckFirst, publicSet, holdout, pass: deckFirst && publicSet.rate === 1 && holdout.rate === 1 };
}
