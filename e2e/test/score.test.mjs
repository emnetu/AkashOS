import assert from "node:assert/strict";
import test from "node:test";
import { events, ProtocolError } from "../contract.mjs";
import { judge, scoreSet } from "../score.mjs";
import { scripted } from "../requests.mjs";
import { heldOut } from "../held-out.mjs";

const card = (kind, id, body) => ({ kind, items: [{ id, body: { kind: body } }] });
const view = (...cards) => ({ view: { version: 1, id: "v", provenance: { by: "local" }, cards } });

test("judge binds hydrated ids to their cards, not just the result as a whole", () => {
  const expected = { chart: ["metric-visits"], metric: ["metric-sleep"], agenda: ["event-dentist"] };
  const chart = card("chart", "metric-visits", "metric");
  const metric = card("metric", "metric-sleep", "metric");
  const agenda = card("agenda", "event-dentist", "event");
  assert.equal(judge(expected, view(agenda, chart, metric, { kind: "answer" })), null);
  assert.equal(judge(expected, view(agenda, { ...chart, kind: "metric" },
    { ...metric, kind: "chart" })), "missing_items");
  assert.equal(judge(expected, view(chart, metric, card("agenda", "event-dentist", "todo"))), "wrong_item_kind");
  assert.equal(judge(expected, view(agenda, chart, metric, card("metric", "metric-focus", "metric"))), "extra_items");
});

test("a stream must finish exactly once after exactly one result", () => {
  const notice = '{"type":"notice","notice":{"reason":"invalid_view"}}\n';
  const done = '{"type":"done","timing":{"gather_ms":1,"compose_ms":0,"check_ms":0,"total_ms":1}}\n';
  assert.equal(events(notice + done).notice.reason, "invalid_view");
  for (const bad of [notice, done, notice + notice + done, notice + done + done, notice + '{"type":']) {
    assert.throws(() => events(bad), ProtocolError);
  }
});

test("held-back failures cannot expose the request, answer or parser message", async () => {
  const cases = [["private query", { file: ["private-id"] }]];
  const query = async request => { throw new ProtocolError(request); };
  assert.deepEqual(await scoreSet(cases, { heldBack: true, query }), {
    passed: 0, total: 1, rate: 0, failures: { protocol: 1 },
  });
});

test("both independent sets cover the domains with unique requests and matching id types", () => {
  const prompts = new Set();
  for (const [cases, minimum] of [[scripted, 30], [heldOut, 20]]) {
    const kinds = new Set();
    assert(cases.length >= minimum);
    assert(cases.some(([, expected]) => Object.keys(expected).length > 1));
    for (const [request, expected] of cases) {
      const key = request.toLowerCase().replace(/\W/g, "");
      assert(key && !prompts.has(key));
      prompts.add(key);
      for (const [kind, ids] of Object.entries(expected)) {
        kinds.add(kind);
        const prefix = ({ chart: "metric", agenda: "event" })[kind] ?? kind;
        assert(ids.length > 0 && ids.every(id => id.startsWith(`${prefix}-`)));
      }
    }
    assert.equal(kinds.size, 8);
  }
});
