import assert from "node:assert/strict";
import test from "node:test";
import { analyze } from "../trace.mjs";

function sample(firstPresentation) {
  const data = [];
  const add = (ts, name, args = {}, extra = {}) =>
    data.push({ ts, name, pid: 1, tid: 1, args, ...extra });
  add(0, "qa-key");
  add(firstPresentation, "qa-query");
  add(firstPresentation + 16_667, "qa-submit");
  const marks = ["launcher", "glance", "dispersing", "forming", "view", "settled"];
  marks.forEach((name, i) => {
    const end = firstPresentation + i * 16_667;
    const track = { tid: 2, id2: { local: "reused" } };
    add(end - 16_000, "PipelineReporter", {
      frame_reporter: { frame_sequence: i, layer_tree_host_id: 2, state: "STATE_PRESENTED_ALL" },
    }, { ...track, ph: "b" });
    add(end - 15_000, "BeginMainThreadFrame", { data: { frameId: i }, layerTreeId: 2 });
    add(end - 14_000, `qa-${name}`);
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
  assert.equal(atLimit.pass, false);
  assert.equal(analyze(sample(99_999)).pass, true);
});

test("absent presentation feedback cannot be reported as a fast frame", () => {
  const trace = sample(50_000);
  trace.pop();
  assert.throws(() => analyze(trace), /No presented frame for settled/);
});
