import assert from "node:assert/strict";
import test from "node:test";
import { emailText, plans, validPlan } from "../faults.mjs";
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
  }));
