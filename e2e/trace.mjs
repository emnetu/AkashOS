import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { cadence, frameMs } from "./stats.mjs";

export async function trace(cdp, run) {
  const data = [];
  const collect = ({ value }) => data.push(...value);
  await cdp.send("Tracing.start", {
    categories: "blink.user_timing,disabled-by-default-devtools.timeline.frame",
    transferMode: "ReportEvents",
  });
  cdp.on("Tracing.dataCollected", collect);
  try {
    await run();
  } finally {
    const done = new Promise(resolve => cdp.once("Tracing.tracingComplete", resolve));
    await cdp.send("Tracing.end");
    const { dataLossOccurred } = await done;
    cdp.off("Tracing.dataCollected", collect);
    assert(!dataLossOccurred, "Chrome trace overflow");
  }
  return data;
}

export async function saveTrace(path, data) {
  const json = JSON.stringify(data);
  assert(!/#enter=|x-akash-window/i.test(json), "Refusing to save a trace containing window access data");
  await writeFile(path, json);
}

// PipelineReporter tracks are reused. Pair spans on their track first, then
// correlate a submitted frame to presentation using its BeginFrame sequence.
function presentations(events, layer) {
  const tracks = new Map();
  const presented = new Map();
  for (const e of events) {
    if (e.name !== "PipelineReporter") continue;
    const key = `${e.tid}:${e.id2.local}`;
    if (e.ph === "b") tracks.set(key, e.args.frame_reporter);
    if (e.ph !== "e") continue;
    const frame = tracks.get(key);
    tracks.delete(key);
    if (frame?.layer_tree_host_id !== layer || !frame.state.startsWith("STATE_PRESENTED_")) continue;
    if (!presented.has(frame.frame_sequence)) presented.set(frame.frame_sequence, e.ts);
  }
  return events.filter(e => e.name === "DrawFrame" && e.args.layerTreeId === layer)
    .map(draw => ({ draw: draw.ts, end: presented.get(draw.args.frameSeqId) }))
    .filter(frame => frame.end >= frame.draw);
}

export function presentationTimeline(data, first) {
  const start = data.find(e => e.name === `qa-${first}`);
  assert(start, `Missing ${first} input timestamp`);
  const events = data.filter(e => e.pid === start.pid).sort((a, b) => a.ts - b.ts);
  const marks = new Map(events.filter(e => e.name.startsWith("qa-")).map(e => [e.name, e.ts]));
  const mark = name => {
    const ts = marks.get(`qa-${name}`);
    assert(Number.isFinite(ts), `Missing ${name} marker`);
    return ts;
  };
  const main = events.filter(e => e.name === "BeginMainThreadFrame" && e.tid === start.tid);
  const layer = main.at(0)?.args.layerTreeId;
  assert(layer !== undefined, "No browser main-frame trace");
  const draws = presentations(events, layer);
  function painted(name) {
    const ts = mark(name);
    const frame = main.findLast(e => e.ts <= ts);
    assert(frame, `No main frame for ${name}`);
    const activation = events.find(e => e.name === "ActivateLayerTree" && e.ts >= ts &&
      e.args.layerTreeId === layer && e.args.frameId >= frame.args.data.frameId);
    const displayed = draws.find(e => e.draw >= activation?.ts);
    assert(displayed, `No presented frame for ${name}`);
    return displayed.end;
  }
  const stamps = [...new Set(draws.map(f => f.end))].sort((a, b) => a - b);
  function pacing(from, until, includePrevious = false) {
    const frames = stamps.filter(ts => ts >= from && ts <= until).map(ts => ts / 1000);
    const firstGapMs = frames[0] - from / 1000;
    const previous = stamps.findLast(ts => ts < from);
    if (includePrevious && previous !== undefined) frames.unshift(previous / 1000);
    const dropped = events.filter(e => e.name === "DroppedFrame" &&
      e.ts >= from && e.ts <= until && e.args.layerTreeId === layer).length;
    const pace = cadence(frames);
    return { ...pace, dropped, firstGapMs, worstStartMs: frames[pace.worstAfterFrame] - from / 1000 };
  }
  return { marks, mark, painted, pacing };
}

export function analyze(data) {
  const { marks, mark, painted, pacing: intervals } = presentationTimeline(data, "key");
  const start = mark("key");
  const launcher = painted("launcher");
  const glance = painted("glance");
  const submit = mark("submit");
  const moving = painted("dispersing");
  const forming = painted("forming");
  const settled = painted("settled");
  const generated = painted("view");
  const end = Math.max(settled, generated, painted("complete"));
  const phasesPresented = submit <= moving && moving < forming && forming < settled;
  const inputsSeparated = launcher <= mark("query") && glance <= submit;
  const timingsMs = {
    launcher: (launcher - start) / 1000,
    concise: (glance - mark("query")) / 1000,
    swarm: (moving - submit) / 1000,
    generated: (generated - submit) / 1000,
    settled: (settled - submit) / 1000,
    finished: (end - submit) / 1000,
  };
  const marksFromSubmitMs = Object.fromEntries([...marks].map(
    ([name, ts]) => [name.slice(3), (ts - submit) / 1000]));
  assert(Object.values(timingsMs).every(ms => ms >= 0), "Invalid presentation timeline");
  function pacing(from, until) {
    const pace = intervals(from, until, true);
    return { ...pace, worstStartFromSubmitMs: pace.worstStartMs + (from - submit) / 1000 };
  }
  const smooth = p => !p.missedSlots && !p.dropped &&
    p.firstGapMs < 1.5 * frameMs && Math.round(p.fps) >= 60;
  const transitions = pacing(start, end);
  const swarm = pacing(submit, end);
  const answerPass = phasesPresented && inputsSeparated &&
    timingsMs.launcher < 100 && timingsMs.concise < 300 && timingsMs.swarm < 100 &&
    smooth(transitions) && smooth(swarm);
  const answer = { timingsMs, marksFromSubmitMs, phasesPresented, inputsSeparated, transitions, swarm };
  // The original answer-only traces end here. Never include the dwell before a pin.
  if (!marks.has("qa-pin") && !marks.has("qa-pinned")) return { ...answer, pass: answerPass };

  const click = mark("pin");
  const pinned = painted("pinned");
  const pinEnd = painted("pin-complete");
  assert(end <= click && click <= pinned && pinned <= pinEnd, "Invalid pin presentation timeline");
  timingsMs.pinned = (pinned - click) / 1000;
  timingsMs.pinFinished = (pinEnd - click) / 1000;
  const pin = pacing(click, pinEnd);
  const pinPass = smooth(pin);
  return { ...answer, pin, answerPass, pinPass, pass: answerPass && pinPass };
}
