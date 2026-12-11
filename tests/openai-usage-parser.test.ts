import assert from "node:assert/strict";
import test from "node:test";

import { parseOpenAIUsagePayload } from "../collector/openai-usage-parser.ts";

test("parses ChatGPT Codex primary and secondary rate-limit windows", () => {
  const parsed = parseOpenAIUsagePayload({
    plan_type: "pro",
    rate_limit: {
      primary_window: {
        used_percent: 27,
        limit_window_seconds: 18_000,
        reset_at: 1791390000,
      },
      secondary_window: {
        used_percent: 61.5,
        limit_window_seconds: 604_800,
        reset_at: 1791817200,
      },
    },
  });

  assert.equal(parsed?.plan, "pro");
  assert.deepEqual(parsed?.windows.map((window) => ({
    id: window.id,
    label: window.label,
    usedPercent: window.usedPercent,
  })), [
    { id: "five-hour", label: "5-hour", usedPercent: 27 },
    { id: "weekly", label: "Weekly", usedPercent: 61.5 },
  ]);
  assert.equal(parsed?.windows[0]?.resetAt, "2026-10-07T16:20:00.000Z");
});

test("accepts camelCase window names", () => {
  const parsed = parseOpenAIUsagePayload({
    plan: "team",
    rateLimit: {
      primaryWindow: {
        usedPercent: 10,
        resetAt: 1791390000000,
        limitWindowSeconds: 18_000,
      },
    },
  });

  assert.equal(parsed?.plan, "team");
  assert.equal(parsed?.windows[0]?.usedPercent, 10);
});

test("rejects payloads without recognized rate-limit windows", () => {
  assert.equal(parseOpenAIUsagePayload({ plan_type: "pro" }), null);
});

test("labels limits by duration rather than primary/secondary position", () => {
  const parsed = parseOpenAIUsagePayload({rate_limit: {
    primary_window: { used_percent: 100, limit_window_seconds: 604_800, reset_at: 1791817200 },
    secondary_window: { used_percent: 5, limit_window_seconds: 18_000, reset_at: 1791390000 },
  }});
  assert.deepEqual(parsed?.windows.map(({id, usedPercent}) => [id, usedPercent]), [
    ["weekly", 100], ["five-hour", 5],
  ]);
});

test("handles single-window plans without guessing the duration", () => {
  const window = { used_percent: 30, reset_at: 1791390000 };
  const secondary = parseOpenAIUsagePayload({rate_limit: {
    secondary_window: {...window, limit_window_seconds: 18_000},
  }});
  assert.equal(secondary?.windows[0]?.label, "5-hour");
  const short = parseOpenAIUsagePayload({rate_limit: {
    primary_window: {...window, limit_window_seconds: 3600},
  }});
  assert.equal(short?.windows[0]?.label, "1-hour");
  const unknown = parseOpenAIUsagePayload({rate_limit: {primary_window: window}});
  assert.equal(unknown?.windows[0]?.label, "Primary");
});

test("rejects malformed, contradictory, or duplicate duration data without dropping just the bad window", () => {
  const valid = {used_percent: 2, limit_window_seconds: 18_000, reset_at: 1791390000};
  for (const bad of [
    valid,
    {...valid, limit_window_seconds: -1},
    {...valid, limitWindowSeconds: 604_800},
    {...valid, limit_window_seconds: 604_800, used_percent: -1},
    {...valid, limit_window_seconds: 604_800, reset_at: "invalid"},
  ]) {
    assert.equal(parseOpenAIUsagePayload({rate_limit: {
      primary_window: valid, secondary_window: bad,
    }}), null);
  }
});
