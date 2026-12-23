import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { bootPath, enterWindow, events, ProtocolError, withWindows } from "../contract.mjs";
import { judge, score, scoreOffset, scoreSet } from "../score.mjs";
import { scripted } from "../requests.mjs";
import { practiceCases } from "../practice.mjs";
import { daily, learning } from "../practice-3.mjs";

const card = (kind, id, body) => ({ kind, items: [{ id, body: { kind: body } }] });
const view = (...cards) => ({ view: { version: 1, id: "v", provenance: { by: "local" }, cards } });
const done = '{"type":"done","timing":{"gather_ms":1,"compose_ms":0,"check_ms":0,"total_ms":1}}\n';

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

test("practice alternatives accept whole answers without relaxing exact requests", () => {
  const metric = card("metric", "metric-focus", "metric");
  const chart = { ...metric, kind: "chart" };
  const exact = { chart: ["metric-focus"] };
  const either = { oneOf: [exact, { metric: ["metric-focus"] }] };
  assert.equal(judge(either, view(metric)), null);
  assert.equal(judge(either, view(chart)), null);
  assert.equal(judge(either, view(metric, chart)), "card_kinds");
  assert.equal(judge(either, view(card("metric", "metric-visits", "metric"))), "missing_items");
  assert.equal(judge(exact, view(metric)), "card_kinds");
});

test("an unsupported action needs an explicit refusal even when the right file is shown", () => {
  const expected = { statement: "cannot", related: { file: ["file-care-card"] } };
  const title = "AkashOS can't print yet";
  const notice = { reason: "nothing_found", title };
  assert.equal(judge(expected, { notice }), null);
  assert.equal(judge(expected.related, { notice }), "notice");
  assert.equal(judge(expected, { notice: { ...notice, reason: "internal" } }), "notice");
  assert.equal(judge(expected, { notice: { ...notice, title: "Nothing found" } }), "no_refusal");
  assert.equal(judge(expected, view({ kind: "answer", note: "I can\u2019t do that yet." })), null);

  const response = view(card("file", "file-care-card", "file"));
  response.view.request = title;
  assert.equal(judge(expected, response), "no_refusal");
  response.view.summary = title;
  assert.equal(judge(expected, response), null);
  response.view.cards.push(card("file", "file-press-kit", "file"));
  assert.equal(judge(expected, response), "extra_items");
});

test("missing things need a clear no-match statement and no data, not uncertainty or refusal", () => {
  const absent = { statement: "absent" };
  const notice = title => ({ notice: { reason: "nothing_found", title } });
  assert.equal(judge(absent, notice("Nothing about ceramics")), null);
  assert.equal(judge(absent, notice("Not sure what you're after")), "no_absence");
  assert.equal(judge(absent, notice("AkashOS can't print yet")), "no_absence");
  assert.equal(judge(absent, view()), "invalid_view");
  const answer = { kind: "answer", note: "No events tomorrow" };
  assert.equal(judge(absent, view(answer)), null);
  assert.equal(judge(absent, view(answer, card("agenda", "event-dentist", "event"))), "extra_items");
  const remote = view(answer);
  remote.view.provenance.by = "model";
  assert.equal(judge(absent, remote), "provenance");
});

test("a stream must finish exactly once after exactly one result", () => {
  const notice = '{"type":"notice","notice":{"reason":"invalid_view"}}\n';
  assert.equal(events(notice + done).notice.reason, "invalid_view");
  for (const bad of [notice, done, notice + notice + done, notice + done + done, notice + '{"type":']) {
    assert.throws(() => events(bad), ProtocolError);
  }
});

test("scoring plants the world at 10:00 local even across UTC midnight", () => {
  for (const time of ["00:01", "10:00", "19:37", "22:00", "23:59"]) {
    const now = new Date(`2026-12-22T${time}:42Z`);
    const url = new URL(bootPath(scoreOffset(now)), "http://localhost");
    const minutes = Number(url.searchParams.get("utc_offset_min"));
    assert(Math.abs(minutes) <= 12 * 60);
    assert.equal(new Date(now.getTime() + minutes * 60_000).toISOString().slice(11, 16), "10:00");
  }
});

test("private failures cannot expose the request, answer or parser message", async () => {
  const cases = [["private query", { file: ["private-id"] }]];
  const query = async request => { throw new ProtocolError(request); };
  assert.deepEqual(await scoreSet(cases, { query }), {
    passed: 0, total: 1, rate: 0, failures: { protocol: 1 },
  });
});

test("an optional exam shares the scoring clock, gates success and reports only totals and categories", async t => {
  const dir = await mkdtemp(join(tmpdir(), "akash-score-"));
  const previous = process.env.AKASH_EXAM;
  t.after(async () => {
    if (previous === undefined) delete process.env.AKASH_EXAM;
    else process.env.AKASH_EXAM = previous;
    await rm(dir, { recursive: true });
  });
  const cases = [["synthetic hit", { file: ["file-one"] }], ["synthetic miss", { file: ["file-two"] }]];
  const answers = new Map([...scripted, ...practiceCases, cases[0]]);
  const offsets = [];
  const value = () => randomBytes(32).toString("base64url");
  let proof;
  t.mock.method(globalThis, "fetch", async (url, { body, headers }) => {
    if (url.endsWith("/api/enter")) {
      proof = value();
      return Response.json({ proof });
    }
    assert(proof && headers["X-Akash-Window"] === proof, "Missing proof on a scoring request");
    const request = JSON.parse(body);
    offsets.push(request.utc_offset_min);
    if (url.endsWith("/api/glance")) {
      return Response.json({ seq: request.seq, took_us: 1, hits: [{ item: { id: "file-tokyo-deck" } }] });
    }
    const expected = answers.get(request.ask.request) ?? { file: ["file-other"] };
    const cards = Object.entries(expected).flatMap(([kind, ids]) =>
      ids.map(id => card(kind, id, id.split("-")[0])));
    return new Response(JSON.stringify({ type: "view", ...view(...cards) }) + "\n" + done);
  });

  const runScore = () => withWindows(value, async () => {
    await enterWindow();
    return score({ utcOffsetMin: 219 });
  });
  delete process.env.AKASH_EXAM;
  const ordinary = await runScore();
  assert(ordinary.pass && ordinary.practice && !("holdout" in ordinary) && !("exam2" in ordinary));
  process.env.AKASH_EXAM = join(dir, "mock #2.mjs");
  await writeFile(process.env.AKASH_EXAM, `export const exam2 = ${JSON.stringify(cases)};`);
  const result = await runScore();
  assert.equal(result.pass, false);
  assert.deepEqual(result.exam2, { passed: 1, total: 2, failures: { missing_items: 1 } });
  assert.deepEqual([...new Set(offsets)], [219]);

  process.env.AKASH_EXAM = join(dir, "invalid.mjs");
  await writeFile(process.env.AKASH_EXAM, "export const exam2 = [[]];");
  await assert.rejects(runScore(), /AKASH_EXAM must export/);
  process.env.AKASH_EXAM = join(dir, "broken.mjs");
  await writeFile(process.env.AKASH_EXAM, 'throw new Error("synthetic private text");');
  await assert.rejects(runScore(), error => /AKASH_EXAM/.test(error.message) && !error.stack.includes("private text"));
});

test("practice 3 separates learning and daily checks, unsupported instructions and missing items", () => {
  assert.equal(learning.length, 80);
  assert.equal(daily.length, 40);
  const cases = [...learning, ...daily];
  assert.equal(cases.filter(([, e]) => e.statement === "cannot").length, 20);
  assert.equal(cases.filter(([, e]) => e.statement === "absent").length, 20);
});

test("all open sets use unique requests and real sample items of the right kind", async () => {
  const world = join(import.meta.dirname, "..", "..", "crates", "akash-fs", "seed", "world");
  const items = new Map();
  for (const name of ["emails", "metrics", "media", "todos", "files", "notes", "events"]) {
    const rows = JSON.parse(await readFile(join(world, `${name}.json`), "utf8"));
    for (const item of rows) items.set(item.id, item.body.kind);
  }
  const prompts = new Set();
  for (const [cases, minimum] of [[scripted, 30], [practiceCases, 20], [learning, 80], [daily, 40]]) {
    const kinds = new Set();
    assert(cases.length >= minimum);
    let mixed = false;
    for (const [request, expected] of cases) {
      const key = request.toLowerCase().replace(/\W/g, "");
      assert(key && !prompts.has(key) && request.length <= 512 && !/[\r\n]/.test(request));
      prompts.add(key);
      const cards = expected.statement ? expected.related : expected;
      if (!cards) continue;
      for (const choice of cards.oneOf ?? [cards]) {
        if (Object.keys(choice).length > 1) mixed = true;
        for (const [kind, ids] of Object.entries(choice)) {
          kinds.add(kind);
          const body = ({ chart: "metric", agenda: "event" })[kind] ?? kind;
          assert(Array.isArray(ids) && ids.length && new Set(ids).size === ids.length);
          for (const id of ids) assert.equal(items.get(id), body, id);
        }
      }
    }
    assert(mixed);
    assert.equal(kinds.size, 8);
  }
});
