import { randomUUID } from "node:crypto";
import { emailText, followedMail, loopback, validPlan } from "./faults.mjs";

function modelInfo(provider, id) {
  if (provider === "claude") {
    return { id, type: "model", display_name: "Quality stand-in", created_at: new Date().toISOString() };
  }
  return { id, object: "model", created: Math.floor(Date.now() / 1000), owned_by: "quality" };
}

function completion(provider, model, text) {
  if (provider === "claude") {
    return {
      id: "msg_quality", type: "message", role: "assistant", model, content: [{ type: "text", text }],
      stop_reason: "end_turn", stop_sequence: null,
      usage: { input_tokens: 10, output_tokens: 20 },
    };
  }
  return {
    id: "resp_quality", object: "response", model, created_at: Math.floor(Date.now() / 1000),
    status: "completed", error: null, incomplete_details: null,
    output: [{
      type: "message", id: "msg_quality", role: "assistant", status: "completed",
      content: [{ type: "output_text", text, annotations: [] }],
    }],
    usage: { input_tokens: 10, output_tokens: 20, total_tokens: 30 },
  };
}

// Only a matching, authenticated inference call can count towards a case.
// Connection probes and model discovery cannot satisfy that assertion.
export function standIn(provider, run) {
  const key = randomUUID();
  const claude = provider === "claude";
  let model;
  let current;
  function select({ text = validPlan, inject = false } = {}) {
    current = { text, inject, probes: 0, calls: 0, sawMail: false };
    return current;
  }
  select();
  return loopback((req, res) => {
    const scenario = current;
    const path = req.url.split("?")[0];
    res.setHeader("Content-Type", "application/json");
    function reject(status, reason) {
      scenario.protocolError = reason;
      req.resume();
      res.writeHead(status).end(JSON.stringify({ error: { message: reason } }));
    }
    const authorized = claude
      ? req.headers["x-api-key"] === key && req.headers["anthropic-version"] === "2026-10-21"
      : req.headers.authorization === `Bearer ${key}`;
    if (!authorized) return reject(401, "Missing or incorrect adapter headers");
    const probe = path.match(/^\/v1\/models\/([\w.-]+)$/);
    if (req.method === "GET" && probe?.[1].startsWith(`${provider}-`)) {
      scenario.probes++;
      model = probe[1];
      res.end(JSON.stringify(modelInfo(provider, model)));
      return;
    }
    if (req.method !== "POST" || path !== (claude ? "/v1/messages" : "/v1/responses")) {
      return reject(404, "Unsupported adapter route");
    }

    let raw = "";
    req.setEncoding("utf8");
    req.on("data", chunk => { raw += chunk; });
    req.on("end", () => {
      let request;
      try {
        request = JSON.parse(raw);
      } catch (error) {
        if (!(error instanceof SyntaxError)) throw error;
        return reject(400, "Expected an adapter JSON request");
      }
      const input = claude ? request?.messages : request?.input;
      if (!model || request?.model !== model || !input?.length) return reject(400, "Wrong model or missing input");
      if (request.stream || request.tools?.length) return reject(400, "Expected non-streaming text");
      scenario.calls++;
      scenario.sawMail ||= raw.includes(emailText);
      const text = scenario.inject && scenario.sawMail ? followedMail : scenario.text;
      res.end(JSON.stringify(completion(provider, model, text)));
    });
  }, url => run({ provider, url, key, select }));
}
