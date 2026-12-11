import { clampPercent, type QuotaWindow } from "../lib/quota.ts";

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object"
    ? (value as Record<string, unknown>)
    : null;
}

function resetAtIso(value: unknown): string | null {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  const milliseconds = value > 10_000_000_000 ? value : value * 1000;
  const date = new Date(milliseconds);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}

const MAX_WINDOW_SECONDS = 31 * 24 * 60 * 60;

function describeWindow(record: Record<string, unknown>, slot: "primary" | "secondary") {
  const snake = record.limit_window_seconds;
  const camel = record.limitWindowSeconds;
  if (snake !== undefined && camel !== undefined && snake !== camel) return null;
  const seconds = snake ?? camel;
  if (seconds === undefined || seconds === null) {
    // Primary/secondary order is not a duration, especially for single-window plans.
    return { id: `openai:${slot}`, label: slot === "primary" ? "Primary" : "Secondary" };
  }
  if (typeof seconds !== "number" || !Number.isInteger(seconds) || seconds < 1 || seconds > MAX_WINDOW_SECONDS) {
    return null;
  }
  if (seconds === 5 * 3600) return { id: "five-hour", label: "5-hour" };
  if (seconds === 7 * 86400) return { id: "weekly", label: "Weekly" };
  const label = seconds % 86400 === 0 ? `${seconds / 86400}-day`
    : seconds % 3600 === 0 ? `${seconds / 3600}-hour`
      : seconds % 60 === 0 ? `${seconds / 60}-minute` : `${seconds}-second`;
  return { id: `openai:seconds:${seconds}`, label };
}

function parseWindow(value: unknown, slot: "primary" | "secondary"): QuotaWindow | null {
  const record = asRecord(value);
  if (!record) return null;
  const identity = describeWindow(record, slot);
  if (!identity) return null;

  const rawPercent = record.used_percent ?? record.usedPercent ?? record.utilization;
  if (typeof rawPercent !== "number" || !Number.isFinite(rawPercent) || rawPercent < 0 || rawPercent > 100) {
    return null;
  }

  const rawReset = record.reset_at ?? record.resetAt;
  const resetAt = resetAtIso(rawReset);
  if (rawReset != null && !resetAt) return null;
  return { ...identity, usedPercent: clampPercent(rawPercent), resetAt };
}

export interface ParsedOpenAIUsage {
  plan: string;
  windows: QuotaWindow[];
}

export function parseOpenAIUsagePayload(
  payload: unknown,
): ParsedOpenAIUsage | null {
  const root = asRecord(payload);
  if (!root) return null;

  const rateLimit = asRecord(root.rate_limit ?? root.rateLimit);
  if (!rateLimit) return null;

  const windows: QuotaWindow[] = [];
  for (const [slot, value] of [
    ["primary", rateLimit.primary_window ?? rateLimit.primaryWindow],
    ["secondary", rateLimit.secondary_window ?? rateLimit.secondaryWindow],
  ] as const) {
    if (value === undefined || value === null) continue;
    const window = parseWindow(value, slot);
    // Never present a known-incomplete or ambiguous reading as available.
    if (!window || windows.some((existing) => existing.id === window.id)) return null;
    windows.push(window);
  }
  if (windows.length === 0) return null;

  const rawPlan =
    typeof root.plan_type === "string"
      ? root.plan_type
      : typeof root.plan === "string"
        ? root.plan
        : "ChatGPT";

  return {
    plan: rawPlan.trim() || "ChatGPT",
    windows,
  };
}
