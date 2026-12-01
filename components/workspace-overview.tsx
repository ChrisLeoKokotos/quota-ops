"use client";

import { formatCountdown } from "@/lib/quota";
import { formatExactTokens, formatTokenCount } from "@/lib/token-analytics";
import type { buildOverviewCapacity, buildOverviewTokens } from "@/lib/workspace-overview";

type Capacity = ReturnType<typeof buildOverviewCapacity>;
type Tokens = ReturnType<typeof buildOverviewTokens>;

export function OverviewTokens({ tokens }: { tokens: Tokens }) {
  return (
    <article className="workspace-summary-card overview-token-card" aria-label="Today's token usage">
      <div className="overview-card-heading">
        <h2>Token Analytics</h2>
        <span className="overview-meta">Today · local</span>
      </div>
      {tokens.totals ? <>
        <div className="overview-token-values">
          <div>
            <span>Generated tokens</span>
            <strong data-testid="overview-generated" title={formatExactTokens(tokens.totals.outputTokens)}>{formatTokenCount(tokens.totals.outputTokens)}</strong>
          </div>
          <div>
            <span>Total processed</span>
            <strong data-testid="overview-processed" title={formatExactTokens(tokens.totals.totalTokens)}>{formatTokenCount(tokens.totals.totalTokens)}</strong>
          </div>
        </div>
        <p>{tokens.label}. Only usage observed on this PC.{tokens.scannedAt ? " Last scan: " + new Date(tokens.scannedAt).toLocaleTimeString(undefined,{hour:"2-digit",minute:"2-digit"}) + "." : ""}</p>
      </> : <div className="overview-empty">
        <strong>{tokens.label}</strong>
        <p>Generated and processed tokens are reported separately when local data is available.</p>
      </div>}
      <a className="workspace-link" href="#analytics">Open Token Analytics</a>
    </article>
  );
}

export function OverviewCapacity({ capacity, nowMs }: { capacity: Capacity; nowMs: number }) {
  return (
    <>
      <article className="workspace-summary-card overview-wide" aria-label="Account capacity">
        <div className="overview-card-heading">
          <h2>Account capacity</h2>
          <span className="overview-meta">{capacity.total} tracked</span>
        </div>
        <p>Most-used quota window for each account. A single exhausted window can limit the account.</p>
        {capacity.rows.length ? <ul className="overview-capacity-list">
          {capacity.rows.map(row => (
            <li className="overview-capacity-row" key={row.id} data-status={row.status}>
              <div className="overview-account-name"><strong>{row.label}</strong><span>{row.window?.label ?? row.message}</span></div>
              {row.window ? <>
                <div className="overview-meter" role="progressbar" aria-label={row.label + " · " + row.window.label + " used"} aria-valuemin={0} aria-valuemax={100} aria-valuenow={row.window.usedPercent}>
                  <span style={{width:row.window.usedPercent + "%"}} />
                </div>
                <span className="overview-percentage">{row.window.usedPercent}%</span>
              </> : <span className="overview-unknown">Unknown</span>}
            </li>
          ))}
        </ul> : <p className="overview-empty">No accounts to display. Add an account to see capacity.</p>}
        {capacity.total > capacity.rows.length ? <p>Showing {capacity.rows.length} of {capacity.total} accounts, prioritizing those needing attention.</p> : null}
        <a className="workspace-link" href="#usage">View all quota windows</a>
      </article>
      <article className="workspace-summary-card overview-wide" aria-label="Upcoming quota resets">
        <div className="overview-card-heading">
          <h2>Upcoming quota resets</h2>
          <span className="overview-meta">Next {Math.min(5,capacity.resetCount)} known</span>
        </div>
        {capacity.resets.length ? <ol className="overview-reset-list">
          {capacity.resets.map(reset => (
            <li key={JSON.stringify([reset.accountId,reset.windowId])} className="overview-reset-row">
              <span className="overview-reset-dot" aria-hidden="true"/>
              <div className="overview-account-name"><strong>{reset.label}</strong><span>{reset.windowLabel}</span></div>
              <div className="overview-reset-time"><strong>{formatCountdown(reset.resetAt,nowMs)}</strong><time dateTime={reset.resetAt}>{new Date(reset.at).toLocaleString(undefined,{month:"short",day:"numeric",hour:"2-digit",minute:"2-digit"})}</time></div>
            </li>
          ))}
        </ol> : <p className="overview-empty">No upcoming resets from current readings.</p>}
        <p>Scheduled resets are not confirmation of renewed capacity. Refresh after a reset before relying on it.</p>
        <a className="workspace-link" href="#usage">View reset times</a>
      </article>
    </>
  );
}
