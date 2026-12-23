import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { address, api, bootPath, origin } from "./contract.mjs";

async function ready(child) {
  const deadline = performance.now() + 30_000;
  while (performance.now() < deadline) {
    assert(child.exitCode === null && child.signalCode === null, "akashd exited during startup");
    try {
      return await (await api(bootPath())).json();
    } catch (error) {
      if (error.cause?.code !== "ECONNREFUSED") throw error;
      await delay(100);
    }
  }
  throw new Error("Timed out waiting for akashd");
}

// Never attach to an existing instance or issue writes against someone's store.
export async function withService(executable, dir, run, extra = {}) {
  const data = join(dir, "data");
  const keys = join(dir, "keys");
  await mkdir(data);
  await mkdir(keys);
  let child;
  async function stop() {
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    const exited = once(child, "exit");
    assert(child.kill(), "Could not stop the test service");
    await exited;
  }
  async function start() {
    const probe = createServer();
    probe.listen(Number(new URL(origin).port), "127.0.0.1");
    await once(probe, "listening");
    probe.close();
    await once(probe, "close");
    child = spawn(executable, [], {
      windowsHide: true,
      stdio: "ignore",
      env: {
        PATH: process.env.PATH, SystemRoot: process.env.SystemRoot,
        TEMP: process.env.TEMP, TMP: process.env.TMP,
        AKASH_ADDR: address, AKASH_DATA: data, AKASH_KEYS: keys, ...extra,
      },
    });
    await once(child, "spawn");
    return ready(child);
  }
  try {
    const boot = await start();
    assert(boot.settings?.provider === null && boot.settings.onboarded === false &&
      boot.canvas?.length === 0, "Expected a new, disconnected world");
    const restart = async () => {
      assert(child.exitCode === null && child.signalCode === null, "Service crashed before restart");
      await stop();
      return start();
    };
    const result = await run({ boot, restart });
    assert(child.exitCode === null && child.signalCode === null, "Service crashed");
    return result;
  } finally {
    await stop();
  }
}

export async function skipOnboarding(boot) {
  const response = await api("/api/settings", "PUT", {
    ...boot.settings, motion: "full", onboarded: true,
  });
  await response.arrayBuffer();
}
