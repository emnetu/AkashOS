import assert from "node:assert/strict";
import test from "node:test";
import { cadence, pacingSummary } from "../stats.mjs";
import { analyze } from "../trace.mjs";

function sample(firstPresentation, withPin = false) {
  const data = [];
  const add = (ts, name, args = {}, extra = {}) =>
    data.push({ ts, name, pid: 1, tid: 1, args, ...extra });
  add(0, "qa-key");
  add(firstPresentation, "qa-query");
  add(firstPresentation + 16_667, "qa-submit");
  const marks = [...Array(5).fill(null), "launcher", "glance", "dispersing", "forming", "view", "settled", "complete"];
  if (withPin) {
    add(firstPresentation + 8 * 16_667, "qa-pin");
    marks.push(null, null, "pinned", null, "pin-complete");
  }
  marks.forEach((name, i) => {
    const end = firstPresentation + (i - 5) * 16_667;
    const track = { tid: 2, id2: { local: "reused" } };
    add(end - 16_000, "PipelineReporter", {
      frame_reporter: { frame_sequence: i, layer_tree_host_id: 2, state: "STATE_PRESENTED_ALL" },
    }, { ...track, ph: "b" });
    add(end - 15_000, "BeginMainThreadFrame", { data: { frameId: i }, layerTreeId: 2 });
    if (name) add(end - 14_000, `qa-${name}`);
    add(end - 13_000, "ActivateLayerTree", { frameId: i, layerTreeId: 2 });
    add(end - 12_000, "DrawFrame", { frameSeqId: i, layerTreeId: 2 });
    add(end, "PipelineReporter", {}, { ...track, ph: "e" });
  });
  return data;
}

test("timing ends at presentation, not the much earlier DOM mark or compositor submit", () => {
  const atLimit = analyze(sample(100_000));
  assert.equal(atLimit.timingsMs.launcher, 100);
  assert.equal(atLimit.timingsMs.concise, 16.667);
  assert.equal(atLimit.timingsMs.swarm, 16.667);
  assert.equal(atLimit.timingsMs.generated, 50.001);
  assert.equal(atLimit.timingsMs.finished, 83.335);
  assert.equal(atLimit.pass, false);
  assert.equal(analyze(sample(99_999)).pass, true);
});

test("absent presentation feedback cannot be reported as a fast frame", () => {
  const trace = sample(50_000);
  trace.pop();
  assert.throws(() => analyze(trace), /No presented frame for complete/);
});

test("a dropped dispersal frame cannot pass just because both draw markers fired", () => {
  const trace = sample(50_000);
  const dispersal = trace.find(e => e.name === "qa-dispersing");
  const lost = trace.find(e => e.name === "DrawFrame" && e.ts > dispersal.ts);
  const result = analyze(trace.filter(e => e !== lost));
  assert.equal(result.phasesPresented, false);
  assert.equal(result.swarm.missedSlots, 1);
  assert.equal(result.pass, false);
});

test("pin pacing starts at click and cannot hide a missed frame behind a smooth answer", () => {
  const trace = sample(50_000, true);
  const clean = analyze(trace);
  assert.equal(clean.timingsMs.pinned, 16.667);
  assert.equal(clean.timingsMs.pinFinished, 50.001);
  assert.equal(clean.pass, true);
  const click = trace.find(e => e.name === "qa-pin").ts;
  const lost = trace.find(e => e.name === "DrawFrame" && e.ts > click);
  const result = analyze(trace.filter(e => e !== lost));
  assert.equal(result.timingsMs.pinned, 33.334);
  assert.equal(result.answerPass, true);
  assert.equal(result.transitions.missedSlots, 0);
  assert.equal(result.pin.missedSlots, 1);
  assert.equal(result.pin.worstStartMs, 0);
  assert.equal(result.pinPass, false);
  assert.equal(result.pass, false);
});

test("a saved pin without final presentation feedback cannot count as finished", () => {
  const trace = sample(50_000, true);
  trace.pop();
  assert.throws(() => analyze(trace), /No presented frame for pin-complete/);
});

test("combined fps weights by elapsed time and excludes gaps between trials", () => {
  const runs = [{ ...cadence([0, 20]), dropped: 0 }, { ...cadence([1000, 1040, 1080]), dropped: 2 }];
  const pacing = pacingSummary(runs);
  assert.equal(pacing.fps, 30);
  assert.equal(pacing.worstTrial, 2);
  assert.equal(pacing.dropped, 2);
});
