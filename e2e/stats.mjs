import assert from "node:assert/strict";

export const frameMs = 1000 / 60;

export function summary(values) {
  assert(values.length && values.every(Number.isFinite), "Missing or invalid samples");
  const sorted = values.toSorted((a, b) => a - b);
  const rank = p => sorted[Math.ceil(p * sorted.length) - 1];
  return { n: sorted.length, p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1) };
}

export function cadence(stamps) {
  assert(stamps.length >= 2, "Not enough frames to measure cadence");
  const gaps = stamps.slice(1).map((time, i) => time - stamps[i]);
  const spanMs = stamps.at(-1) - stamps[0];
  assert(spanMs > 0, "Frame timestamps did not advance");
  const drift = stamps.map((t, i) => Math.abs(t - stamps[0] - i * frameMs));
  return {
    frames: stamps.length,
    spanMs,
    fps: 1000 * gaps.length / spanMs,
    gapsMs: summary(gaps),
    worstAfterFrame: gaps.indexOf(Math.max(...gaps)),
    missedSlots: gaps.reduce((n, ms) => n + Math.max(0, Math.round(ms / frameMs) - 1), 0),
    shortIntervals: gaps.filter(ms => ms < frameMs / 2).length,
    maxDriftMs: Math.max(...drift),
  };
}

export function pacingSummary(periods) {
  const sum = key => periods.reduce((n, p) => n + p[key], 0);
  const worstFrameMs = Math.max(...periods.map(p => p.gapsMs.max));
  return {
    // A trial with N frames contributes N-1 intervals, never a gap to the next trial.
    fps: 1000 * (sum("frames") - periods.length) / sum("spanMs"),
    missedSlots: sum("missedSlots"),
    dropped: sum("dropped"),
    worstFrameMs,
    worstTrial: periods.findIndex(p => p.gapsMs.max === worstFrameMs) + 1,
  };
}
