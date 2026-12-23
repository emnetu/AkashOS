import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const viewport = { width: 1920, height: 1080 };

async function graphics(browser) {
  const session = await browser.newBrowserCDPSession();
  const { gpu } = await session.send("SystemInfo.getInfo");
  const probe = await browser.newPage({ viewport });
  const renderer = await probe.evaluate(() => {
    const gl = document.createElement("canvas").getContext("webgl2");
    const info = gl?.getExtension("WEBGL_debug_renderer_info");
    return info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL);
  });
  await probe.close();
  const compositor = gpu.auxAttributes.glRenderer;
  const { gpu_compositing, webgl, rasterization } = gpu.featureStatus;
  for (const active of [renderer, compositor]) {
    assert.match(active, /NVIDIA.*RTX 3070/i, "Expected the RTX 3070 in the active renderer");
    assert.doesNotMatch(active, /swiftshader|software|llvmpipe|warp/i);
  }
  assert.equal(gpu_compositing, "enabled");
  assert.equal(webgl, "enabled");
  return { chrome: browser.version(), renderer, compositor, gpu_compositing, webgl, rasterization };
}

export async function withChrome(run) {
  const browser = await chromium.launch({
    executablePath: String.raw`C:\Program Files\Google\Chrome\Application\chrome.exe`,
    headless: true,
    args: ["--enable-gpu", "--use-angle=d3d11", "--force-high-performance-gpu"],
  });
  try {
    const gpu = await graphics(browser);
    return { gpu, ...await run(browser) };
  } finally {
    await browser.close();
  }
}

export async function withPage(browser, run, cpuRate = 1) {
  const page = await browser.newPage({ viewport, deviceScaleFactor: 1, reducedMotion: "no-preference" });
  const errors = [];
  page.on("crash", () => errors.push("renderer crashed"));
  page.on("pageerror", error => errors.push(error.name));
  page.on("dialog", async dialog => {
    errors.push(`unexpected ${dialog.type()}`);
    await dialog.dismiss();
  });
  page.setDefaultTimeout(12_000);
  try {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: cpuRate });
    const result = await run(page, cdp);
    assert.equal(errors.length, 0, `Browser errors: ${errors.join(", ")}`);
    return result;
  } finally {
    await page.close();
  }
}
