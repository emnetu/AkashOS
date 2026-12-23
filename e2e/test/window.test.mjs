import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import test from "node:test";
import { api, bootPath, enterWindow, origin, ProtocolError, withWindows } from "../contract.mjs";

const value = () => randomBytes(32).toString("base64url");

test("the runner re-enters on restart and each browser window consumes a separate ticket", async t => {
  let pending;
  let proof;
  const issue = () => {
    assert(!pending, "Previous ticket was not consumed");
    pending = value();
    return pending;
  };
  t.mock.method(globalThis, "fetch", async (url, { method, headers, body }) => {
    const sent = headers["X-Akash-Window"];
    if (url === `${origin}/api/health`) {
      assert(!sent);
      return new Response("ok");
    }
    if (url === `${origin}/api/enter`) {
      assert(!sent && method === "POST" && pending && JSON.parse(body).ticket === pending);
      pending = undefined;
      proof = value();
      return Response.json({ proof });
    }
    assert(proof && sent === proof, "Missing or stale runner proof");
    return new Response("ok");
  });

  await withWindows(issue, async () => {
    for (const base of [origin, "http://127.0.0.1:43210"]) {
      await api("/api/health");
      await enterWindow();
      await api(bootPath());
      const response = { url: () => `${base}/api/enter`, request: () => ({ method: () => "POST" }), ok: () => true };
      await enterWindow({
        async waitForResponse(matches) { assert(matches(response)); return response; },
        async goto(url) {
          assert(pending && url === `${base}/#enter=${pending}`);
          pending = undefined;
        },
        url: () => `${base}/`,
      }, base);
      assert(!pending);
      await api("/api/test/item", "PUT", {});
    }
  });
  await assert.rejects(api(bootPath()), /No admitted API window/);
});

test("entry failures do not repeat a navigation URL or a malformed proof response", async t => {
  const ticket = value();
  const proof = value();
  const safe = error => error instanceof ProtocolError &&
    !error.stack.includes(ticket) && !error.stack.includes(proof);
  await withWindows(() => ticket, async () => {
    await assert.rejects(enterWindow({
      async waitForResponse() {},
      async goto(url) { throw new Error(url); },
    }), safe);
  });

  t.mock.method(globalThis, "fetch", async () => new Response(proof));
  await withWindows(value, async () => {
    await assert.rejects(enterWindow(), safe);
    await assert.rejects(api(bootPath()), /No admitted API window/);
  });
});

test("the lab window and its live requests use the forwarded origin only within that run", async t => {
  let expected = origin;
  t.mock.method(globalThis, "fetch", async (url, { headers }) => {
    assert.equal(new URL(url).origin, expected);
    if (url.endsWith("/api/enter")) return Response.json({ proof: value() });
    assert.equal(headers.Origin, expected);
    return Response.json([]);
  });
  await withWindows(value, async () => {
    await enterWindow();
    expected = "http://127.0.0.1:7803";
    await withWindows(value, async () => {
      await enterWindow();
      await api("/api/live/list", "POST", {});
    }, { lab: true });
    expected = origin;
    await api("/api/live/list", "POST", {});
  });
});
