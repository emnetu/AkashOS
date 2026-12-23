export const address = "127.0.0.1:7805";
export const origin = `http://${address}`;
export const offset = () => -new Date().getTimezoneOffset();
export const bootPath = (utcOffsetMin = offset()) => `/api/boot?utc_offset_min=${utcOffsetMin}`;

export class ProtocolError extends Error {}

export function send(path, method = "GET", body) {
  return fetch(origin + path, {
    method,
    redirect: "error",
    signal: AbortSignal.timeout(20_000),
    headers: body && { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

export async function api(path, method, body) {
  const response = await send(path, method, body);
  if (!response.ok) throw new ProtocolError(`${method ?? "GET"} ${path}: HTTP ${response.status}`);
  return response;
}

export async function glance(query, seq, utcOffsetMin = offset()) {
  const response = await api("/api/glance", "POST", { query, seq, utc_offset_min: utcOffsetMin });
  const result = await response.json();
  if (result.seq !== seq || !Array.isArray(result.hits) ||
      !Number.isSafeInteger(result.took_us) || result.took_us < 0) {
    throw new ProtocolError("Invalid Glance or stale sequence");
  }
  return result;
}

export async function ask(request, composeLocally = true, utcOffsetMin = offset()) {
  const response = await api("/api/ask", "POST", {
    ask: { type: "request", request },
    utc_offset_min: utcOffsetMin,
    compose_locally: composeLocally,
  });
  return events(await response.text());
}

// Don't stop at the first View: a second result or missing Done is a failure.
export function events(text) {
  let result;
  let timing;
  for (const line of text.trimEnd().split(/\r?\n/)) {
    if (timing) throw new ProtocolError("Data after Done");
    let event;
    try {
      event = JSON.parse(line);
    } catch (error) {
      if (!(error instanceof SyntaxError)) throw error;
      throw new ProtocolError("Malformed NDJSON");
    }
    if (!result && event?.type === "thinking" &&
        ["listening", "gathering", "composing", "checking"].includes(event.stage)) continue;
    if (!result && event?.type === "view" && event.view) {
      result = { view: event.view };
    } else if (!result && event?.type === "notice" && event.notice?.reason) {
      result = { notice: event.notice };
    } else if (result && event?.type === "done" &&
               ["gather_ms", "compose_ms", "check_ms", "total_ms"].every(
                 key => Number.isFinite(event.timing?.[key]) && event.timing[key] >= 0)) {
      timing = event.timing;
    } else {
      throw new ProtocolError("Unexpected AgentEvent or ordering");
    }
  }
  if (!timing) throw new ProtocolError("Incomplete answer");
  return { ...result, timing };
}
