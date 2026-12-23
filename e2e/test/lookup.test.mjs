import assert from "node:assert/strict";
import test from "node:test";
import { prefixLookups } from "../performance.mjs";

test("typing includes spaces and shared prefixes but excludes final keystrokes from partial timings", async () => {
  const queries = [];
  const result = await prefixLookups(["A b", "A\u{1f4e7}?"], async prefix => {
    queries.push(prefix);
    const ms = queries.length % 3 ? queries.length : 100;
    return { serviceUs: ms * 1000, roundTripMs: ms, headline: null, hitCount: 0 };
  });
  assert.deepEqual(queries, ["A", "A ", "A b", "A", "A\u{1f4e7}", "A\u{1f4e7}?"]);
  assert.equal(result.serviceUs.n, 6);
  assert.equal(result.roundTripMs.max, 100);
  assert.deepEqual(result.unfinished.serviceUs, { n: 4, p50: 2000, p95: 5000, max: 5000 });
  assert.equal(result.unfinished.roundTripMs.max, 5);
});

test("count explicit negative headlines, not silent previews, mentions in prose or final answers", async () => {
  const headlines = [null, "Nothing.", "Nothing here mentions X.", "Nothing.",
    "No files from X.", "The note says nothing about that.", "Next up", "Nothing."];
  const { unfinished } = await prefixLookups(["abc?", "def?"], async () => {
    const headline = headlines.shift();
    return { serviceUs: 100, roundTripMs: 1, headline, hitCount: headline?.includes("mentions") ? 2 : 0 };
  });
  assert.equal(unfinished.noHits, 5);
  assert.equal(unfinished.claimsNothing, 3);
  assert.equal(unfinished.bareNothing, 1);
  assert.equal(unfinished.withHits, 1);
  assert.equal(unfinished.affectedRequests, 2);
});
