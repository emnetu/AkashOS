import assert from "node:assert/strict";
import test from "node:test";
import { decodeCounters } from "../capture.mjs";
import { cadence } from "../stats.mjs";

test("one gap and one duplicate cannot hide behind an average of 60 fps", () => {
  const pace = cadence([0, 16.666, 50, 50, 66.666, 83.333, 100]);
  assert.equal(pace.fps, 60);
  assert.equal(pace.missedSlots, 1);
  assert.equal(pace.shortIntervals, 1);
  assert.equal(pace.worstAfterFrame, 1);
  assert(pace.gapsMs.max > 33);
});

test("read nonconsecutive frame counters from the movie and reject ambiguous bits", () => {
  const strip = Buffer.alloc(2 * 256 * 16);
  strip[8 * 256 + 8] = 240;
  strip[24 * 256 + 8 + 2 * 16] = 220;
  assert.deepEqual(decodeCounters(strip), [1, 4]);
  strip[8 * 256 + 8] = 120;
  assert.throws(() => decodeCounters(strip), /Indeterminate/);
});
