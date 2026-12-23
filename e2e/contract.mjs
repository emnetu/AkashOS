import { AsyncLocalStorage } from "node:async_hooks";

export const address = "127.0.0.1:7805";
export const origin = `http://${address}`;
export const offset = () => -new Date().getTimezoneOffset();
export const bootPath = (utcOffsetMin = offset()) => `/api/boot?utc_offset_min=${utcOffsetMin}`;

export class ProtocolError extends Error {}

const windows = new AsyncLocalStorage();
const isWindowValue = value => typeof value === "string" && /^[A-Za-z0-9_-]{43}$/.test(value);

export function withWindows(readTicket, run, { lab = false } = {}) {
  return windows.run({ readTicket, lab }, run);
}

// Only the explicitly selected, emulated Docker day uses the lab's forwarded port.
export const windowOrigin = () => windows.getStore()?.lab ? "http://127.0.0.1:7803" : origin;
export const windowTimeout = ms => windows.getStore()?.lab ? ms * 10 : ms;

// Each page exchanges its own ticket. The runner is a separate window, renewed on restart.
export async function enterWindow(page, base = windowOrigin()) {
  const session = windows.getStore();
  if (!session) throw new ProtocolError("No active Quality service");
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(base)) throw new ProtocolError("Expected a loopback window");
  if (!page) session.proof = undefined;
  const ticket = await session.readTicket();
  if (!isWindowValue(ticket)) throw new ProtocolError("Invalid window ticket");

  if (page) {
    let response;
    try {
      [response] = await Promise.all([
        page.waitForResponse(r => r.url() === `${base}/api/enter` && r.request().method() === "POST"),
        page.goto(`${base}/#enter=${ticket}`),
      ]);
    } catch {
      // Playwright navigation errors include the full URL.
      throw new ProtocolError("Could not open the AkashOS window");
    }
    if (!response.ok()) throw new ProtocolError(`Window entry returned HTTP ${response.status()}`);
    if (page.url().includes("#enter=")) throw new ProtocolError("Window did not clear its ticket");
    return;
  }

  const response = await api("/api/enter", "POST", { ticket });
  const entry = await response.json().catch(() => {
    throw new ProtocolError("Unreadable window entry response");
  });
  if (!isWindowValue(entry?.proof)) throw new ProtocolError("Invalid window proof");
  session.proof = entry.proof;
}

export function send(path, method = "GET", body) {
  if (!path.startsWith("/api/")) throw new ProtocolError("Expected an AkashOS API path");
  const base = windowOrigin();
  const headers = body ? { "Content-Type": "application/json" } : {};
  if (path.startsWith("/api/live/") || path.startsWith("/api/run/") || path === "/api/stream") {
    headers.Origin = base;
  }
  const health = path === "/api/health" && (method === "GET" || method === "HEAD");
  if (!health && !(path === "/api/enter" && method === "POST")) {
    const proof = windows.getStore()?.proof;
    if (!proof) throw new ProtocolError("No admitted API window");
    headers["X-Akash-Window"] = proof;
  }
  return fetch(base + path, {
    method,
    redirect: "error",
    signal: AbortSignal.timeout(windowTimeout(20_000)),
    headers,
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
