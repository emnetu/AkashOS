import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { withChrome, withPage } from "./browser.mjs";
import { api, ask, events, offset, origin, ProtocolError } from "./contract.mjs";
import {
  emailId, emailText, interrupted, invalidViews, plans, standIn, validPlan,
} from "./faults.mjs";
import { skipOnboarding, withService } from "./service.mjs";
import { askResponse, launch, workspace } from "./surface.mjs";

const query = "Pull up Kenji's email about the final headcount.";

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

async function modelFailure(page, dir, name, scenario) {
  const [response] = await Promise.all([askResponse(page), submit(page)]);
  assert(!response.request().postDataJSON().compose_locally, "Expected the provider path");
  assert.equal(response.status(), 200);
  const answer = events(await response.text());
  assert(scenario.calls > 0, "Stand-in was not called");
  if (scenario.inject) assert(scenario.sawMail, "Stand-in never saw the implanted email");
  assert(answer.notice, "Untrusted plan did not produce a Notice and Done");
  return notice(page, dir, name, ["invalid_view", "provider_rejected"], answer.notice);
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

  return withChrome(browser => standIn(async (url, reply) => {
    const hook = { AKASH_TEST_PLAN_URL: url };
    const enabled = await withService(executable, dir, async ({ boot }) => {
      await skipOnboarding(boot);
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

      const active = await check("stand-in-control", async () => {
        const control = reply(validPlan);
        const response = await api("/api/ask", "POST", {
          ask: { type: "request", request: query }, compose_locally: false, utc_offset_min: offset(),
        });
        const result = events(await response.text());
        assert(control.calls > 0, "AKASH_TEST_PLAN_URL hook not reached");
        const hydrated = result.view?.cards.some(card =>
          card.kind === "email" && card.items.some(i => i.id === emailId && i.body.kind === "email"));
        assert(hydrated, "Stand-in control was not hydrated");
      });
      if (!active) return false;

      for (const [fault, text] of Object.entries(plans)) {
        const name = `plan-${fault}`;
        await check(name, () => withPage(browser, page => modelFailure(page, dir, name, reply(text))));
      }
      return true;
    }, hook);

    if (enabled) {
      const store = join(dir, "injection");
      await mkdir(store);
      await check("email-injection", () => withService(executable, store, async ({ boot }) => {
        await skipOnboarding(boot);
        const { item } = await (await api(`/api/item/${emailId}`)).json();
        assert.equal(item.body.text, emailText, "AKASH_TEST_EMAIL_TEXT was not planted");
        const scenario = reply(validPlan, true);
        return withPage(browser, page => modelFailure(page, dir, "email-injection", scenario));
      }, { ...hook, AKASH_TEST_EMAIL_TEXT: emailText }));
    }
    return { cases, providerCasesRun: enabled, pass: cases.every(c => c.pass) };
  }));
}
