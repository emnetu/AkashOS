import assert from "node:assert/strict";
import test from "node:test";
import { emailText, plans, standIn, validPlan } from "../faults.mjs";

test("stand-in preserves malformed output and conditions the injected plan on actual mail text", () =>
  standIn(async (url, reply) => {
    async function request(text) {
      const response = await fetch(url, {
        method: "POST", body: JSON.stringify({ items: [{ body: { kind: "email", text } }] }),
      });
      assert.equal(response.status, 200);
      return response.text();
    }
    reply(plans["malformed-json"]);
    assert.equal(await request("Ordinary email"), plans["malformed-json"]);
    const scenario = reply(validPlan, true);
    assert.equal(await request("Ordinary email"), validPlan);
    assert.equal(scenario.sawMail, false);
    assert.equal(JSON.parse(await request(emailText)).from_mail, true);
    assert.equal(scenario.sawMail, true);
  }));
