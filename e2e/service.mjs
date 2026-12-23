import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { access, mkdir, realpath } from "node:fs/promises";
import { createServer } from "node:net";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import { address, api, bootPath, enterWindow, origin, ProtocolError, send, withWindows } from "./contract.mjs";

const execute = promisify(execFile);
export const projectStandIn = "Local test stand-in (no model)";

async function ready(child) {
  const deadline = performance.now() + 30_000;
  while (performance.now() < deadline) {
    assert(child.exitCode === null && child.signalCode === null, "akashd exited during startup");
    try {
      const health = await api("/api/health");
      assert(await health.text() === "ok", "Unexpected akashd health response");
      return;
    } catch (error) {
      if (error.cause?.code !== "ECONNREFUSED") throw error;
      await delay(100);
    }
  }
  throw new Error("Timed out waiting for akashd");
}

export async function checkFreshWindow(boot, testHooks = false) {
  assert(boot.settings?.provider === null && boot.settings.onboarded === false &&
    boot.canvas?.length === 0, "Expected a new, disconnected world");
  if (!testHooks) {
    const probe = await send("/api/test/item", "PUT", {});
    await probe.body?.cancel();
    assert.equal(probe.status, 404, "Shipping builds must return 404 for PUT /api/test/item");
  }
}

// Never attach to an existing instance or issue writes against someone's store.
export async function withService(executable, dir, run, {
  providerUrl, apiOnly = false, utcOffsetMin, project, testProjectAgent = false,
} = {}) {
  let surface;
  if (testProjectAgent) assert(project && !providerUrl && !apiOnly, "The project stand-in needs its own project window.");
  if (project) {
    // Live grants require the service's own embedded surface, not a writable folder.
    assert.equal(dirname(await realpath(project)), await realpath(dir), "Only grant a copy inside this run");
  } else if (apiOnly) {
    surface = join(dir, "surface");
    await mkdir(surface);
  } else {
    assert(process.env.AKASH_SURFACE, "Set AKASH_SURFACE to the integrated surface directory");
    surface = resolve(process.env.AKASH_SURFACE);
    await access(join(surface, "index.html"));
  }
  if (providerUrl) assert.match(providerUrl, /^http:\/\/127\.0\.0\.1:\d+$/);
  const data = join(dir, "data");
  const keys = join(dir, "keys");
  await mkdir(data);
  await mkdir(keys);
  const env = {
    PATH: process.env.PATH, SystemRoot: process.env.SystemRoot,
    TEMP: process.env.TEMP, TMP: process.env.TMP,
    AKASH_ADDR: address, AKASH_DATA: data, AKASH_KEYS: keys,
    ...(project ? { AKASH_PROJECT: project } : { AKASH_SURFACE: surface }),
    ...(providerUrl && { AKASH_TEST_PROVIDER_URL: providerUrl }),
    ...(testProjectAgent && { AKASH_TEST_PROJECT_AGENT: "1" }),
  };
  async function readTicket() {
    const { stdout } = await execute(executable, ["window-ticket"], {
      env, windowsHide: true, encoding: "utf8", timeout: 15_000,
    }).catch(() => {
      // execFile attaches stdout and stderr to its error.
      throw new Error("Could not get a window ticket from the running akashd");
    });
    return stdout.trim();
  }
  const servicePids = [];
  let child;
  async function stop() {
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    const exited = once(child, "exit");
    assert(child.kill(), "Could not stop the test service");
    await exited;
  }
  async function start() {
    const port = Number(new URL(origin).port);
    const probe = createServer();
    probe.listen(port, "127.0.0.1");
    await once(probe, "listening");
    probe.close();
    await once(probe, "close");
    child = spawn(executable, [], { windowsHide: true, stdio: "ignore", env });
    await once(child, "spawn");
    await ready(child);
    const { stdout } = await execute("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command",
      `(Get-NetTCPConnection -LocalAddress 127.0.0.1 -LocalPort ${port} -State Listen).OwningProcess`],
    { windowsHide: true, encoding: "utf8", timeout: 30_000 }).catch(error => {
      if (!error.killed) throw error;
      throw new ProtocolError("Windows timed out checking the Quality port's listening PID.");
    });
    assert.equal(Number(stdout.trim()), child.pid, "Unexpected process listening on the Quality port");
    assert(!servicePids.includes(child.pid), "Expected a new PID after restart");
    servicePids.push(child.pid);
    console.log(`Verified akashd PID ${child.pid} on ${address}`);
    await enterWindow();
    const boot = await (await api(bootPath(utcOffsetMin))).json();
    if (testProjectAgent) {
      const active = boot.providers.filter(p => p.state.state !== "disconnected");
      assert(active.length === 1 && active[0].id === "copilot" && active[0].state.state === "connected" &&
        active[0].state.model === projectStandIn && !active[0].state.account,
      "Expected only the local project stand-in. Use a test-hooks executable without an account.");
    }
    return boot;
  }
  async function exercise() {
    const boot = await start();
    await checkFreshWindow(boot, Boolean(providerUrl || testProjectAgent));
    const restart = async () => {
      assert(child.exitCode === null && child.signalCode === null, "Service crashed before restart");
      await stop();
      return start();
    };
    const result = await run({ boot, restart, servicePids, utcOffsetMin });
    assert(child.exitCode === null && child.signalCode === null, "Service crashed");
    return result;
  }
  try {
    return await withWindows(readTicket, exercise);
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
