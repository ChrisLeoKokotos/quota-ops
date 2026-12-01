import type { CollectorAccountResult, CollectorConnectionState } from "./collector-client";
import { getAccountStatus, type AccountStatus, type QuotaAccount, type QuotaWindow } from "./quota.ts";
import { addTokenTotals, emptyTokenTotals, localDayKey, tokenPanelState, tokenTotalsAreSafe, type TokenAnalyticsSnapshot, type TokenScanStatus, type TokenTotals } from "./token-analytics.ts";

const PREVIEW_LIMIT = 6;
const RESET_LIMIT = 5;
// Match the existing Smart Advisor freshness policy.
const COLLECTOR_MAX_AGE = 35 * 60_000;
const MANUAL_MAX_AGE = 24 * 60 * 60_000;

export interface OverviewAccount {
  id: string;
  label: string;
  status: AccountStatus;
  window: QuotaWindow | null;
  message: string | null;
}

export function buildOverviewCapacity(
  accounts: readonly QuotaAccount[],
  statusOnly: readonly CollectorAccountResult[],
  freshIds: readonly string[],
  collector: CollectorConnectionState,
  nowMs: number,
) {
  const fresh = new Set(freshIds);
  const knownIds = new Set(accounts.map(account => account.id));
  const rows: OverviewAccount[] = [];
  const resets: { accountId: string; label: string; windowId: string; windowLabel: string; resetAt: string; at: number }[] = [];
  for (const account of accounts) {
    const row: OverviewAccount = { id: account.id, label: account.label, status: "refresh_required", window: null, message: null };
    const age = nowMs - Date.parse(account.updatedAt);
    const automatic = account.source === "collector";
    const current = Number.isFinite(age) && age >= 0 && age <= (automatic ? COLLECTOR_MAX_AGE : MANUAL_MAX_AGE)
      && (!automatic || (collector === "connected" && fresh.has(account.id)));
    if (!current) {
      row.message = "Current reading unavailable";
    } else if (!account.windows.length || account.windows.some(w => !Number.isFinite(w.usedPercent) || w.usedPercent < 0 || w.usedPercent > 100)) {
      row.status = "needs_setup";
      row.message = "Incomplete quota data";
    } else if (account.windows.some(w => w.resetAt !== null && Number.isFinite(Date.parse(w.resetAt)) && Date.parse(w.resetAt) <= nowMs)) {
      row.message = "Reset reached — refresh required";
    } else if (account.windows.some(w => w.resetAt === null ? !(automatic && w.usedPercent === 0) : !Number.isFinite(Date.parse(w.resetAt)))) {
      row.status = "needs_setup";
      row.message = "Unknown reset";
    } else {
      row.status = getAccountStatus(account, nowMs);
      // A quota window is a separate constraint, not a component of a mean.
      row.window = [...account.windows].sort((a,b) => b.usedPercent - a.usedPercent || a.id.localeCompare(b.id))[0] ?? null;
      for (const w of account.windows) {
        if (w.resetAt === null) continue;
        const at = Date.parse(w.resetAt);
        if (Number.isFinite(at) && at > nowMs) resets.push({accountId: account.id, label: account.label, windowId: w.id, windowLabel: w.label, resetAt: w.resetAt, at});
      }
    }
    rows.push(row);
  }
  for (const item of statusOnly) {
    if (knownIds.has(item.id)) continue;
    knownIds.add(item.id);
    rows.push({id: item.id, label: item.label, status: "needs_setup", window: null, message: item.status === "configured" ? "Not checked yet" : "No current reading"});
  }
  const counts = {available: 0, low: 0, limited: 0, attention: 0};
  for (const row of rows) {
    if (!row.window) counts.attention++;
    else if (row.status === "limited" || row.status === "exhausted") counts.limited++;
    else if (row.status === "low") counts.low++;
    else if (row.status === "available") counts.available++;
    else counts.attention++;
  }
  // Surface actionable/limited accounts first. Keep the preview bounded.
  rows.sort((a,b) => Number(a.window !== null) - Number(b.window !== null) ||
    (b.window?.usedPercent ?? 0) - (a.window?.usedPercent ?? 0) || a.label.localeCompare(b.label) || a.id.localeCompare(b.id));
  resets.sort((a,b) => a.at-b.at || a.label.localeCompare(b.label) || a.accountId.localeCompare(b.accountId) || a.windowId.localeCompare(b.windowId));
  return {counts, total: rows.length, rows: rows.slice(0,PREVIEW_LIMIT), resetCount: resets.length, resets: resets.slice(0,RESET_LIMIT)};
}

export function buildOverviewTokens(
  analytics: TokenAnalyticsSnapshot | null,
  status: TokenScanStatus | null,
  collector: CollectorConnectionState,
  nowMs: number,
): { label: string; totals: TokenTotals | null; partial: boolean; scannedAt: string | null } {
  const state = tokenPanelState(analytics, status, collector);
  const unavailable = (label: string, partial = false) => ({label, totals: null, partial, scannedAt: null});
  if (state === "disabled") return unavailable("Token analytics is off.");
  if (state === "offline") return unavailable("Collector offline");
  if (state === "checking") return unavailable("Connecting");
  if (state === "unavailable") return unavailable("Usage unavailable");
  if (state === "scanning" || !analytics) return unavailable("Reading local history");
  const sources = analytics.sources.filter(source => source.state !== "disabled");
  if (!sources.length) return unavailable("No opted-in sources");
  if (sources.every(source => source.state === "not_found")) return unavailable("No local history found");
  const partial = state === "partial" || status?.state === "scanning" || sources.some(source => source.state === "not_found") || (analytics.ledger?.corrupt ?? 0) > 0;
  const scannedAt = status?.scannedAt ?? analytics.generatedAt;
  const scanTime = Date.parse(scannedAt);
  const day = localDayKey(new Date(nowMs));
  if (!Number.isFinite(scanTime) || scanTime > nowMs || localDayKey(new Date(scanTime)) !== day) return unavailable("Awaiting today's scan", partial);
  const today = analytics.daily.filter(bucket => bucket.date === day);
  if (!today.length) return unavailable(partial ? "No records yet — incomplete coverage" : "No observed records today", partial);
  const totals = today.reduce((sum, bucket) => addTokenTotals(sum,bucket), emptyTokenTotals());
  if (!today.every(tokenTotalsAreSafe) || !tokenTotalsAreSafe(totals) || totals.outputTokens > totals.totalTokens) return unavailable("Usage unavailable");
  return {label: partial ? "Partial local coverage" : "Locally observed", totals, partial, scannedAt};
}
