import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdir } from "node:fs/promises";
import { createServer } from "node:net";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { address, api, bootPath, origin, send } from "./contract.mjs";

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
export async function withService(executable, dir, run, providerUrl) {
  assert(process.env.AKASH_SURFACE, "Set AKASH_SURFACE to the integrated surface directory");
  const surface = resolve(process.env.AKASH_SURFACE);
  await access(join(surface, "index.html"));
  if (providerUrl) assert.match(providerUrl, /^http:\/\/127\.0\.0\.1:\d+$/);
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
        AKASH_ADDR: address, AKASH_DATA: data, AKASH_KEYS: keys, AKASH_SURFACE: surface,
        ...(providerUrl && { AKASH_TEST_PROVIDER_URL: providerUrl }),
      },
    });
    await once(child, "spawn");
    return ready(child);
  }
  try {
    const boot = await start();
    assert(boot.settings?.provider === null && boot.settings.onboarded === false &&
      boot.canvas?.length === 0, "Expected a new, disconnected world");
    if (!providerUrl) {
      const probe = await send("/api/test/item", "PUT", {});
      await probe.body?.cancel();
      assert([404, 405].includes(probe.status), "Headline runs require akashd without test-hooks");
    }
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

export async function skipOnboarding(boot, provider = null) {
  const response = await api("/api/settings", "PUT", {
    ...boot.settings, motion: "full", onboarded: true, provider,
  });
  await response.arrayBuffer();
}
