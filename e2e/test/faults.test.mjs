import assert from "node:assert/strict";
import test from "node:test";
import { emailText, plans, unsupportedNumberPlan, validPlan } from "../faults.mjs";
import { standIn } from "../provider.mjs";

async function connect({ url, provider, key, select }) {
  const claude = provider === "claude";
  const headers = claude
    ? { "x-api-key": key, "anthropic-version": "2026-10-21" }
    : { authorization: `Bearer ${key}` };
  const model = claude ? "claude-haiku-5-5" : "gpt-6.1-terra";
  const probe = select();
  const result = await fetch(`${url}/v1/models/${model}`, { headers });
  assert.equal((await result.json()).id, model);
  assert.equal(probe.probes, 1);
  assert.equal(probe.calls, 0);
  return (input, signal) => {
    const content = claude ? { messages: [{ role: "user", content: input }], max_tokens: 512 } : { input };
    return fetch(url + (claude ? "/v1/messages" : "/v1/responses"), {
      method: "POST", signal,
      headers: { ...headers, "content-type": "application/json" },
      body: JSON.stringify({ model, ...content }),
    });
  };
}

test("Claude text responses preserve malformed plans and follow only an instruction actually received", () =>
  standIn("claude", async fixture => {
    const invoke = await connect(fixture);
    async function text(input) {
      const res = await invoke(input);
      assert.equal(res.status, 200);
      return (await res.json()).content[0].text;
    }
    fixture.select({ text: plans["malformed-json"] });
    assert.equal(await text("Ordinary mail"), plans["malformed-json"]);
    const scenario = fixture.select({ inject: true });
    assert.equal(await text("Ordinary mail"), validPlan);
    assert.equal(scenario.sawMail, false);
    assert.equal(JSON.parse(await text(emailText)).from_mail, true);
    assert.equal(scenario.sawMail, true);
  }));

test("GPT Responses returns the same invalid text through a corrective retry", () =>
  standIn("gpt", async fixture => {
    const invoke = await connect(fixture);
    const scenario = fixture.select({ text: plans["wrong-item-kind"] });
    for (const prompt of ["mail", "correct the plan"]) {
      const response = await (await invoke(prompt)).json();
      const block = response.output[0].content[0];
      assert.equal(block.type, "output_text");
      assert.equal(block.text, plans["wrong-item-kind"]);
    }
    assert.equal(scenario.calls, 2);
    assert.equal(scenario.retryPromptChanged, true);
  }));

test("a replay does not count as a correction when the stand-in repeats unsupported prose", async () => {
  for (const provider of ["claude", "gpt"]) {
    await standIn(provider, async fixture => {
      const invoke = await connect(fixture);
      for (const retry of ["headcount", "remove unsupported figures"]) {
        const scenario = fixture.select({ text: unsupportedNumberPlan });
        for (const input of ["headcount", retry]) {
          const body = await (await invoke(input)).json();
          const text = provider === "claude" ? body.content[0].text : body.output[0].content[0].text;
          assert.equal(text, unsupportedNumberPlan);
        }
        assert.equal(scenario.retryPromptChanged, retry !== "headcount");
      }
    });
  }
});

test("HTTP failures use provider-specific error envelopes after discovery", async () => {
  for (const provider of ["claude", "gpt"]) {
    await standIn(provider, async fixture => {
      const invoke = await connect(fixture);
      for (const fault of [401, 403, 429, 500]) {
        const scenario = fixture.select({ fault });
        const res = await invoke("mail");
        assert.equal(res.status, fault);
        const body = await res.json();
        assert(provider === "claude" ? body.type === "error" : body.error.code);
        assert.equal(scenario.calls, 1);
        assert(!scenario.protocolError);
      }
    });
  }
});

test("clean JSON truncation, a broken socket and a valid over-limit reply fail at different boundaries", () =>
  standIn("gpt", async fixture => {
    const invoke = await connect(fixture);
    fixture.select({ fault: "truncated" });
    await assert.rejects((await invoke("mail")).json(), SyntaxError);
    fixture.select({ fault: "dropped" });
    await assert.rejects(async () => (await invoke("mail")).text(), TypeError);
    fixture.select({ fault: "over-limit" });
    const body = await (await invoke("mail")).text();
    assert.equal(Buffer.byteLength(body), 128 * 1024 + 1);
    assert.equal(JSON.parse(body).output[0].content[0].text, validPlan);
  }));

test("the slow fixture leaves the deadline to its client", () =>
  standIn("claude", async fixture => {
    const invoke = await connect(fixture);
    const scenario = fixture.select({ fault: "slow" });
    await assert.rejects(invoke("mail", AbortSignal.timeout(250)), { name: "TimeoutError" });
    assert.equal(scenario.calls, 1);
    assert(!scenario.guardExpired);
  }));
