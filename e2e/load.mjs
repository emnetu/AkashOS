import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { cpus, freemem } from "node:os";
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
    minFreeBytes: Math.min(...samples.map(s => s.freeBytes)),
  };
}

export function buildActivity(samples) {
  assert(samples.length, "No build checks");
  const busy = samples.filter(tools => tools.length);
  return { clean: !busy.length, checks: samples.length, busyChecks: busy.length,
    tools: [...new Set(busy.flat())].sort() };
}

// A low CPU average can hide a compiler or linker that overlapped one transition.
export async function withBuildMonitor(run) {
  const watcher = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `
    $owner = Get-Process -Id ${process.pid}
    while (-not $owner.HasExited) {
      $busy = Get-Process cargo,rustc,clippy-driver,trunk,wasm-bindgen,wasm-opt,rust-lld,link,lld-link,cl,msbuild,ninja -ErrorAction SilentlyContinue
      if ($busy) { [Console]::WriteLine(($busy.ProcessName | Sort-Object -Unique) -join ',') }
      else { [Console]::WriteLine('idle') }
      [Threading.Thread]::Sleep(250)
    }
  `], { windowsHide: true, stdio: ["ignore", "pipe", "inherit"] });
  const ready = Promise.withResolvers();
  watcher.once("error", ready.reject);
  const closed = new Promise(resolve => watcher.once("close", resolve));
  const samples = [];
  const lines = createInterface({ input: watcher.stdout });
  lines.on("line", line => {
    samples.push(line === "idle" ? [] : line.split(","));
    ready.resolve();
  });
  function check() {
    assert(samples.length && watcher.exitCode === null && watcher.signalCode === null, "Build monitor stopped");
  }
  try {
    await Promise.race([ready.promise, closed]);
    check();
    const result = await run(check);
    check();
    // Bracket the run with samples, even if the last one is still in the pipe.
    await Promise.race([once(lines, "line"), closed]);
    check();
    const builds = buildActivity(samples);
    return { ...result, builds, pass: builds.clean && result.pass };
  } finally {
    if (watcher.exitCode === null && watcher.signalCode === null) watcher.kill();
    await closed;
  }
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
      samples.push({ ms: Date.parse(timestamp), cpuPct: Math.round(busy * 1000) / 10, gpuPct: Number(gpu),
        freeBytes: freemem() });
    }
    previous = current;
  });
  try {
    await once(smi, "spawn");
    await delay(1200);
    start = Date.now();
    const before = load(samples);
    const between = (from, until) => load(samples.filter(s => from <= s.ms && s.ms < until));
    const result = await run(between);
    end = Date.now();
    await delay(1200);
    assert.equal(smi.exitCode, null, "GPU sampler stopped during the run");
    const during = between(start, end);
    const after = load(samples.filter(s => s.ms >= end));
    return { ...result, load: { before, during, after } };
  } finally {
    if (smi.exitCode === null && smi.signalCode === null) smi.kill();
    await closed;
    await writeFile(join(dir, "load.json"), JSON.stringify({ start, end, samples }, null, 2));
  }
}
