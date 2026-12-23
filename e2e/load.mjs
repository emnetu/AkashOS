import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { cpus } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { summary } from "./stats.mjs";

function cpuTimes() {
  let total = 0;
  let idle = 0;
  for (const { times } of cpus()) {
    total += times.user + times.nice + times.sys + times.irq + times.idle;
    idle += times.idle;
  }
  return { total, idle };
}

function load(samples) {
  return {
    cpuPct: summary(samples.map(s => s.cpuPct)),
    gpuPct: summary(samples.map(s => s.gpuPct)),
  };
}

// One low-frequency sampler, not a process launch on every frame. Include
// bookends without Chrome to distinguish other GPU users from the test itself.
export async function withLoad(dir, run) {
  const smi = spawn("nvidia-smi", ["--id=0", "--query-gpu=timestamp,utilization.gpu",
    "--format=csv,noheader,nounits", "--loop-ms=500"], {
    windowsHide: true, stdio: ["ignore", "pipe", "inherit"],
  });
  const closed = new Promise(resolve => smi.once("close", resolve));
  const samples = [];
  let previous;
  let start;
  let end;
  createInterface({ input: smi.stdout }).on("line", line => {
    const [timestamp, gpu] = line.split(",");
    const current = cpuTimes();
    if (previous && current.total > previous.total) {
      const busy = 1 - (current.idle - previous.idle) / (current.total - previous.total);
      samples.push({ ms: Date.parse(timestamp), cpuPct: Math.round(busy * 1000) / 10, gpuPct: Number(gpu) });
    }
    previous = current;
  });
  try {
    await once(smi, "spawn");
    await delay(1200);
    start = Date.now();
    const before = load(samples);
    const result = await run();
    end = Date.now();
    await delay(1200);
    assert.equal(smi.exitCode, null, "GPU sampler stopped during the run");
    const during = load(samples.filter(s => start <= s.ms && s.ms < end));
    const after = load(samples.filter(s => s.ms >= end));
    return { ...result, load: { before, during, after } };
  } finally {
    if (smi.exitCode === null && smi.signalCode === null) smi.kill();
    await closed;
    await writeFile(join(dir, "load.json"), JSON.stringify({ start, end, samples }, null, 2));
  }
}
