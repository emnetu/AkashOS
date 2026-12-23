import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import test from "node:test";
import { auditSource, decodeCounters, screencast } from "../capture.mjs";
import { cadence } from "../stats.mjs";

test("one gap and one duplicate cannot hide behind an average of 60 fps", () => {
  const pace = cadence([0, 16.666, 50, 50, 66.666, 83.333, 100]);
  assert.equal(pace.fps, 60);
  assert.equal(pace.missedSlots, 1);
  assert.equal(pace.shortIntervals, 1);
  assert.equal(pace.worstAfterFrame, 1);
  assert(pace.gapsMs.max > 33);
});

test("late delivery rejects a take without inventing dropped frames or reordering the evidence", () => {
  const frames = [0, 2, 1, 3].map(id => ({ ms: id * 1000 / 60, jpeg: Buffer.from([id]) }));
  const result = auditSource(frames, 0, 65);
  assert.equal(result.outOfOrder, 1);
  assert.equal(result.missedSlots, 0);
  assert.equal(result.pass, false);
  assert.deepEqual(frames.map(f => f.jpeg[0]), [0, 2, 1, 3]);
});

test("read nonconsecutive frame counters from the movie and reject ambiguous bits", () => {
  const strip = Buffer.alloc(2 * 256 * 16);
  strip[8 * 256 + 8] = 240;
  strip[24 * 256 + 8 + 2 * 16] = 220;
  assert.deepEqual(decodeCounters(strip), [1, 4]);
  strip[8 * 256 + 8] = 120;
  assert.throws(() => decodeCounters(strip), /Indeterminate/);
});

test("screencast drains ACK failures and ignores queued frames after stop", async () => {
  const cdp = new EventEmitter();
  let acks = 0;
  const deliver = () => cdp.emit("Page.screencastFrame", { sessionId: 1, metadata: { timestamp: 1 }, data: "" });
  cdp.send = async method => {
    if (method === "Page.screencastFrameAck") {
      acks++;
      throw new Error("ACK failed");
    }
    if (method === "Page.stopScreencast") deliver();
  };
  await assert.rejects(screencast(cdp, async () => ({})), /ACK failed/);
  deliver();
  assert.equal(acks, 1);
  await assert.rejects(screencast(cdp, async () => { throw new Error("drive failed"); }), /drive failed/);
  deliver();
  assert.equal(acks, 2);
});
