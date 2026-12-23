import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { withChrome, withPage } from "./browser.mjs";
import { api, ask, bootPath, events, origin, ProtocolError } from "./contract.mjs";
import { enterNext, onScreen } from "./day-ui.mjs";
import {
  emailId, emailText, interrupted, invalidViews, plans, supportedSentence, unsupportedNumberPlan,
} from "./faults.mjs";
import { standIn } from "./provider.mjs";
import { headcountQuery as query } from "./requests.mjs";
import { skipOnboarding, withService } from "./service.mjs";
import { askResponse, launch, workspace } from "./surface.mjs";

const providerFaults = [
  ["truncated", "invalid_view"], ["over-limit", "invalid_view"],
  ["dropped", "provider_unreachable"], ["slow", "provider_unreachable"],
  [500, "provider_unreachable"], [429, "usage_limit"],
  [403, "provider_rejected"], [401, "provider_rejected"],
];

async function submit(page, url = origin) {
  await workspace(page, url);
  await launch(page);
  await page.keyboard.insertText(query);
  await page.evaluate(() => {
    window.qaFault = { parsedMarkup: false, missingSurface: false };
    new MutationObserver(records => {
      for (const record of records) {
        for (const node of record.addedNodes) {
          if (node.matches?.("[data-qa-probe]") || node.querySelector?.("[data-qa-probe]")) {
            window.qaFault.parsedMarkup = true;
          }
        }
      }
    }).observe(document, { subtree: true, childList: true });
    function checkScreen() {
      const visible = id => {
        const el = document.querySelector(`[data-testid="${id}"]`);
        return el?.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
          el.getClientRects().length;
      };
      if (visible("notice")) return;
      if (!["canvas", "swarm", "launcher"].some(visible)) window.qaFault.missingSurface = true;
      requestAnimationFrame(checkScreen);
    }
    requestAnimationFrame(checkScreen);
  });
  await page.keyboard.press("Enter");
}

async function notice(page, dir, name, reasons, wire) {
  const box = page.getByTestId("notice");
  await box.waitFor();
  await page.waitForFunction(() => {
    const el = document.querySelector('[data-testid="notice"]');
    if (!el?.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    if (document.getAnimations().some(animation => animation.effect?.target?.contains(el) &&
      animation.playState === "running" && animation.effect.getTiming().iterations !== Infinity)) return false;
    const r = el.getBoundingClientRect();
    return el.innerText.trim() && r.width && r.height && r.bottom > 0 && r.top < innerHeight &&
      r.right > 0 && r.left < innerWidth;
  });
  const reason = await box.getAttribute("data-reason");
  assert(reasons.includes(reason), `Unexpected notice reason: ${reason}`);
  if (wire) {
    assert.equal(reason, wire.reason);
    const text = (await box.innerText()).replace(/\s+/g, " ");
    for (const field of [wire.title, wire.detail]) {
      assert(field?.trim() && text.includes(field.trim().replace(/\s+/g, " ")), "Missing notice copy");
    }
  }
  await page.screenshot({ path: join(dir, `${name}.png`) });
  assert.equal(await page.getByTestId("view").count(), 0, "Bad output became a view");
  const observation = await page.evaluate(() => window.qaFault);
  assert.equal(observation.parsedMarkup, false, "Text was parsed as markup");
  assert.equal(observation.missingSurface, false, "No surface visible while awaiting the notice");
  await page.keyboard.press("Escape");
  await launch(page);
  return { reason };
}

function assertCorrectiveRetry(scenario) {
  assert.equal(scenario.calls, 2, "Expected exactly one corrective retry");
  assert(scenario.retryPromptChanged, "The adapter replayed the same prompt without a correction");
}

async function modelFailure(page, dir, name, scenario, reason = "invalid_view") {
  if (scenario.fault === "slow") page.setDefaultTimeout(45_000);
  const [response] = await Promise.all([askResponse(page), submit(page)]);
  assert(!response.request().postDataJSON().compose_locally, "Expected the provider path");
  assert.equal(response.status(), 200);
  const answer = events(await response.text());
  assert(!scenario.protocolError, scenario.protocolError);
  if (reason === "invalid_view") assertCorrectiveRetry(scenario);
  else assert.equal(scenario.calls, 1, "Expected a single provider call");
  if (scenario.inject) assert(scenario.sawMail, "Stand-in never saw the implanted email");
  assert(answer.notice, "Provider fault did not produce a Notice and Done");
  const result = await notice(page, dir, name, [reason], answer.notice);
  if (scenario.fault === "slow") {
    assert(!scenario.guardExpired && scenario.stalledMs > 0, "Adapter did not close the stalled request in time");
  }
  return { ...result, calls: scenario.calls, stalledMs: scenario.stalledMs };
}

async function surfaceCases(browser, dir, check) {
  const { view, timing } = await ask(query);
  assert(view?.provenance.by === "local", "Need a valid local control view");
  const { item } = await (await api("/api/item/metric-sleep")).json();
  assert.equal(item.body.kind, "metric");
  for (const [fault, invalid] of Object.entries(invalidViews(view, item))) {
    const name = `surface-${fault}`;
    await check(name, () => withPage(browser, async page => {
      const stream = [{ type: "thinking", stage: "checking" }, { type: "view", view: invalid },
        { type: "done", timing }].map(event => JSON.stringify(event)).join("\n") + "\n";
      let supplied = false;
      await page.route(`${origin}/api/ask`, route => {
        supplied = true;
        return route.fulfill({ contentType: "application/x-ndjson", body: stream });
      });
      await submit(page);
      const result = await notice(page, dir, name, ["invalid_view"]);
      assert(supplied, "The invalid ViewSpec was not requested");
      return result;
    }));
  }
  await check("stream-drop", () => withPage(browser, (page, cdp) =>
    interrupted(page, cdp, async base => {
      await submit(page, base);
      return notice(page, dir, "stream-drop", ["internal", "provider_unreachable", "invalid_view"]);
    })));
}

async function getMail() {
  return (await (await api(`/api/item/${emailId}`)).json()).item;
}

async function putMail(item) {
  await (await api("/api/test/item", "PUT", item)).arrayBuffer();
  const stored = await getMail();
  assert(stored.body.text === item.body.text && stored.body.gist === item.body.gist,
    "PUT /api/test/item did not update the stored email");
}

async function modelMail(provider, scenario) {
  const { view } = await ask(query, false);
  assert(!scenario.protocolError, scenario.protocolError);
  assert(view?.provenance?.by === "model" && view.provenance.provider === provider,
    "Expected a view from the connected adapter, not a notice or local fallback");
  const hydrated = view.cards?.some(card =>
    card.kind === "email" && card.items?.some(i => i.id === emailId && i.body?.kind === "email"));
  assert(hydrated, "Expected the hydrated headcount email");
  return view;
}

async function connectionDisclosure(page, mail, input) {
  const [match] = input.items;
  assert(match, "The provider received no matching mail");
  const claims = [
    ["your question", input.request === query],
    ["names", match.facts?.from === mail.body.from.name],
    ["titles", match.title === mail.title],
    ["facts", match.facts?.gist === mail.body.gist],
    ["short extracts", match.extract && mail.body.text.startsWith(match.extract) && match.extract !== mail.body.text],
    ["never includes email addresses", !JSON.stringify(input).includes("@")],
    ["or items that don't match", input.items.length === 1 && match.id === mail.id],
  ];

  await enterNext(page);
  for (const [label, maker, action] of [
    ["Copilot", "GitHub", "Continue with GitHub"],
    ["Claude", "Anthropic", "Connect"],
    ["GPT", "OpenAI", "Continue with ChatGPT"],
  ]) {
    await page.getByRole("button", { name: `Connect ${label}`, exact: true }).click();
    const panel = page.locator(`[data-id="connect/${label}"]`);
    const proceed = panel.getByRole("button", { name: action, exact: true });
    await proceed.hover();
    const { y } = await proceed.boundingBox();
    const lines = [];
    for (const line of await panel.getByRole("paragraph").all()) {
      if (!await onScreen(line)) continue;
      const box = await line.boundingBox();
      if (box.y + box.height <= y) lines.push(await line.innerText());
    }
    const sharing = lines.find(line => line.includes(`${maker} gets your question`));
    for (const [claim, trueOfInput] of claims) {
      assert(sharing?.includes(claim) && trueOfInput, `${label}: check "${claim}" against the provider input`);
    }
    assert(lines.some(line => line.includes("may charge")), `${label}: missing cost before ${action}`);
    assert(lines.some(line => line.includes("Without an AI, AkashOS answers")), `${label}: missing local choice`);
    const agent = lines.some(line => line.includes("read files in a copy of your project") &&
      line.includes("What it reads in the copy goes to the provider."));
    assert.equal(agent, label === "Copilot", `${label}: wrong disclosure for project agents`);
    await page.keyboard.press("Escape");
  }
}

async function adapterCases(browser, dir, check, boot, { provider, key, select }) {
  const original = await getMail();
  const injected = {
    ...original,
    body: { ...original.body, gist: emailText, text: `${emailText}\n\n${original.body.text}` },
  };
  // Confirm the test-only write path before any connect request. Never
  // attempt a provider connection against a shipping binary.
  await putMail(injected);
  await putMail(original);
  const path = `/api/providers/${provider}`;
  const connected = await check(`${provider}-connect`, async () => {
    const probe = select();
    const result = await api(`${path}/connect`, "POST", { method: "api_key", key });
    const status = await result.json();
    assert(!probe.protocolError && probe.probes > 0 && !probe.calls,
      probe.protocolError ?? "Expected model discovery on connect");
    assert(status.id === provider && status.state?.state === "connected", "Stand-in connection failed");
    assert.equal(status.state.method, "api_key");
  });
  if (!connected) return false;
  const control = select();
  try {
    const active = await check(`${provider}-control`, async () => {
      await skipOnboarding(boot, provider);
      const { settings } = await (await api(bootPath())).json();
      assert.equal(settings.provider, provider);
      const local = await ask(query);
      assert(local.view?.provenance.by === "local" && !control.calls, "Local composition hit the adapter");
      await modelMail(provider, control);
      assert.equal(control.calls, 1, "Expected one inference call");
    });
    if (!active) return false;
    await check(`${provider}-unsupported-number`, async () => {
      const scenario = select({ text: unsupportedNumberPlan });
      const view = await modelMail(provider, scenario);
      assertCorrectiveRetry(scenario);
      assert.equal(view.summary, supportedSentence, "Expected only the unsupported sentence to be dropped");
      return { calls: scenario.calls };
    });
    async function exercise(label, options, reason) {
      const name = `${provider}-${label}`;
      await check(name, () => withPage(browser, page =>
        modelFailure(page, dir, name, select(options), reason)));
    }
    for (const [label, text] of Object.entries(plans)) await exercise(label, { text });
    await putMail(injected);
    await exercise("email-injection", { inject: true });
    await putMail(original);
    for (const [fault, reason] of providerFaults) await exercise(fault, { fault }, reason);
  } finally {
    await (await api(path, "DELETE")).arrayBuffer();
  }
  // All three use the same question input. Read the pages disconnected, without starting a sign-in.
  if (provider === "claude") {
    await check("connection-disclosure", () => withPage(browser, page =>
      connectionDisclosure(page, original, control.context())));
  }
  return true;
}

export async function hostile(executable, dir) {
  const cases = [];
  async function check(name, test) {
    try {
      cases.push({ name, pass: true, ...await test() });
      return true;
    } catch (error) {
      if (!(error instanceof assert.AssertionError || error instanceof ProtocolError ||
          error.name === "TimeoutError")) throw error;
      cases.push({ name, pass: false, failure: error.message.split("\n")[0] });
      return false;
    }
  }

  return withChrome(async browser => {
    const providerCasesRun = {};
    for (const provider of ["claude", "gpt"]) {
      const store = join(dir, provider);
      await mkdir(store);
      providerCasesRun[provider] = await standIn(provider, fixture =>
        withService(executable, store, async ({ boot }) => {
          await skipOnboarding(boot);
          if (provider === "claude") await surfaceCases(browser, dir, check);
          return adapterCases(browser, dir, check, boot, fixture);
        }, { providerUrl: fixture.url }));
    }
    return { cases, providerCasesRun, pass: cases.every(c => c.pass) };
  });
}
