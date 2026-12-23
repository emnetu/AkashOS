import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { withPage } from "./browser.mjs";
import { cadence, frameMs } from "./stats.mjs";

function media(program, args) {
  return execFileSync(program, ["-v", "error", ...args], {
    maxBuffer: 32 * 1024 * 1024, windowsHide: true,
  });
}

export function decodeCounters(strip) {
  const pixels = 256 * 16;
  assert.equal(strip.length % pixels, 0, "Partial counter strip");
  const counters = [];
  for (let i = 0; i < strip.length; i += pixels) {
    let value = 0;
    for (let bit = 0; bit < 16; bit++) {
      const level = strip[i + 8 * 256 + bit * 16 + 8];
      assert(level < 40 || level > 215, "Indeterminate counter bit");
      if (level > 215) value |= 1 << bit;
    }
    counters.push(value);
  }
  return counters;
}

function inspectMovie(file, count) {
  const { streams: [video], frames } = JSON.parse(media("ffprobe", [
    "-select_streams", "v:0", "-show_entries",
    "stream=codec_name,width,height,pix_fmt,duration_ts,avg_frame_rate,time_base:frame=best_effort_timestamp",
    "-of", "json", file,
  ]));
  const hashes = media("ffmpeg", ["-i", file, "-fps_mode", "passthrough", "-f", "framehash", "-"])
    .toString().trim().split(/\r?\n/).filter(line => !line.startsWith("#"))
    .map(line => line.split(",").at(-1).trim());
  const duplicatePairs = hashes.filter((hash, i) => hash === hashes[i - 1]).length;
  const timingErrors = frames.filter((f, i) => f.best_effort_timestamp !== i * 1000).length;
  const pass = video.codec_name === "h264" && video.width === 1920 && video.height === 1080 &&
    video.pix_fmt === "yuv420p" && video.avg_frame_rate === "60/1" &&
    video.time_base === "1/60000" && video.duration_ts === count * 1000 &&
    count === frames.length && count === hashes.length && !timingErrors && !duplicatePairs;
  return { ...video, decoded: hashes.length, duplicatePairs, timingErrors, pass };
}

function inspectProof(file, ticks) {
  const pixels = media("ffmpeg", [
    "-i", file, "-vf", "crop=256:16:0:0,format=gray", "-fps_mode", "passthrough", "-f", "rawvideo", "-",
  ]);
  const ids = decodeCounters(pixels);
  const sequenceErrors = ids.slice(1).filter((id, i) => id !== ids[i] + 1).length;
  const draws = cadence(ids.map(id => ticks[id]));
  const pass = ids.length === 240 && !sequenceErrors && onTime(draws);
  return { first: ids[0], last: ids.at(-1), sequenceErrors, draws, pass };
}

function onTime(stats) {
  return !stats.missedSlots && !stats.shortIntervals && stats.maxDriftMs < frameMs / 2;
}

export function auditSource(frames, start, end) {
  const outOfOrder = frames.filter((f, i) => i && f.ms < frames[i - 1].ms).length;
  // A late JPEG can distort two adjacent gaps. Diagnose the clock in time
  // order, but never accept or encode a take delivered out of order.
  const timeline = outOfOrder ? frames.toSorted((a, b) => a.ms - b.ms) : frames;
  const source = cadence(timeline.map(f => f.ms));
  source.startGapMs = timeline[0].ms - start;
  source.endGapMs = end - timeline.at(-1).ms;
  source.outOfOrder = outOfOrder;
  source.duplicatePairs = timeline.filter((f, i) => i && f.jpeg.equals(timeline[i - 1].jpeg)).length;
  source.pass = !outOfOrder && onTime(source) && !source.duplicatePairs &&
    Math.max(source.startGapMs, source.endGapMs) < 1.5 * frameMs;
  return source;
}

export async function screencast(cdp, drive) {
  const incoming = [];
  const acks = [];
  let ackError;
  const receive = ({ sessionId, metadata, data }) => {
    acks.push(cdp.send("Page.screencastFrameAck", { sessionId }).catch(error => {
      ackError ??= error;
    }));
    incoming.push({ ms: metadata.timestamp * 1000, jpeg: Buffer.from(data, "base64") });
  };
  let interval;
  cdp.on("Page.screencastFrame", receive);
  try {
    await cdp.send("Page.startScreencast", {
      format: "jpeg", quality: 95, everyNthFrame: 1, maxWidth: 1920, maxHeight: 1080,
    });
    try {
      interval = await drive();
    } finally {
      await cdp.send("Page.stopScreencast");
    }
  } finally {
    // Chrome can deliver another queued frame after stop. No new ACKs may
    // escape the drain and race with closing the page.
    cdp.off("Page.screencastFrame", receive);
    await Promise.all(acks);
  }
  if (ackError) throw ackError;
  return { incoming, ...interval };
}

// Chrome emits compositor frames, not a constant-rate movie. Only assign a
// 60 Hz time base after proving one real frame per slot for the entire take.
export async function record(page, cdp, dir, drive) {
  await mkdir(dir);
  const { incoming, start, end, stills, steps, ticks } = await screencast(cdp, () => drive(page));
  const frames = incoming.filter(f => f.ms >= start && f.ms < end);
  const stamps = frames.map(f => f.ms);
  const source = auditSource(frames, start, end);
  await writeFile(join(dir, "source.json"), JSON.stringify({ start, end, stamps, stills, steps, source }));
  if (!source.pass) return { source, pass: false };

  const raw = join(dir, "source.mjpeg");
  const movie = join(dir, "candidate.mp4");
  await writeFile(raw, frames.map(f => f.jpeg));
  media("ffmpeg", [
    "-nostdin", "-f", "mjpeg", "-framerate", "60", "-i", raw, "-fps_mode", "passthrough",
    "-vf", "scale=in_range=pc:out_range=tv:in_color_matrix=bt601:out_color_matrix=bt709",
    "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
    "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "15", "-pix_fmt", "yuv420p",
    "-video_track_timescale", "60000", "-movflags", "+faststart", movie,
  ]);
  const output = inspectMovie(movie, frames.length);
  const counter = ticks && inspectProof(movie, ticks);
  const pass = output.pass && (!ticks || counter.pass);
  const indices = {};
  if (pass) {
    for (const [name, time] of Object.entries(stills)) {
      const i = stamps.findIndex(stamp => stamp >= time);
      assert(i >= 0 && stamps[i] - time < 2 * frameMs, `No frame for ${name}`);
      indices[name] = i;
      await writeFile(join(dir, `${name}.jpg`), frames[i].jpeg);
    }
    await rename(movie, join(dir, ticks ? "proof.mp4" : "akash.mp4"));
  }
  return { source, output, counter, indices, pass };
}

async function motion(page) {
  await page.goto(new URL("./motion.html", import.meta.url).href);
  // Fixed warmup, then four uninterrupted seconds. Never hunt for a clean span.
  await page.waitForFunction(() => window.ticks.length >= 340);
  const ticks = await page.evaluate(() => window.ticks);
  return {
    start: ticks[90] - frameMs / 2, end: ticks[330] - frameMs / 2, ticks,
    stills: { start: ticks[90], middle: ticks[210], end: ticks[328] },
  };
}

export async function proof(browser, dir) {
  const runs = [];
  for (const rate of [1, 4]) {
    const take = await withPage(browser, (page, cdp) =>
      record(page, cdp, join(dir, `${rate}x`), motion), rate);
    runs.push({ cpuSlowdown: rate, ...take });
  }
  return { instrument: "animated test page, not AkashOS", runs, pass: runs.every(r => r.pass) };
}
