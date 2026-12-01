"use client";

import { localizedCountdown, localizedNumber, localizedWindowLabel, localizedPercent } from "@/lib/i18n/format";
import { useLocale } from "./locale-provider";
import { formatExactTokens, formatTokenCount } from "@/lib/token-analytics";
import type { buildOverviewCapacity, buildOverviewTokens } from "@/lib/workspace-overview";

type Capacity = ReturnType<typeof buildOverviewCapacity>;
type Tokens = ReturnType<typeof buildOverviewTokens>;

export function OverviewTokens({ tokens }: { tokens: Tokens }) {
  const { locale, t } = useLocale();
  return (
    <article className="workspace-summary-card overview-token-card" aria-label={t("Today's token usage")}>
      <div className="overview-card-heading">
        <h2>{t("Token Analytics")}</h2>
        <span className="overview-meta">{t("Today · local")}</span>
      </div>
      {tokens.totals ? <>
        <div className="overview-token-values">
          <div>
            <span>{t("Generated tokens")}</span>
            <strong data-testid="overview-generated" title={formatExactTokens(tokens.totals.outputTokens,locale==="en"?undefined:locale)}>{formatTokenCount(tokens.totals.outputTokens,locale==="en"?undefined:locale)}</strong>
          </div>
          <div>
            <span>{t("Total processed")}</span>
            <strong data-testid="overview-processed" title={formatExactTokens(tokens.totals.totalTokens,locale==="en"?undefined:locale)}>{formatTokenCount(tokens.totals.totalTokens,locale==="en"?undefined:locale)}</strong>
          </div>
        </div>
        <p>{t(tokens.label)}. {t("Only usage observed on this PC.")} {tokens.scannedAt ? t("Last scan: {time}.",{time:new Date(tokens.scannedAt).toLocaleTimeString(locale==="en"?undefined:locale,{hour:"2-digit",minute:"2-digit"})}) : ""}</p>
      </> : <div className="overview-empty">
        <strong>{t(tokens.label)}</strong>
        <p>{t("Generated and processed tokens are reported separately when local data is available.")}</p>
      </div>}
      <a className="workspace-link" href="#analytics">{t("Open Token Analytics")}</a>
    </article>
  );
}

export function OverviewCapacity({ capacity, nowMs }: { capacity: Capacity; nowMs: number }) {
  const { locale, t } = useLocale();
  return (
    <>
      <article className="workspace-summary-card overview-wide" aria-label={t("Account capacity")}>
        <div className="overview-card-heading">
          <h2>{t("Account capacity")}</h2>
          <span className="overview-meta">{t("{count} tracked",{count:localizedNumber(capacity.total,locale)})}</span>
        </div>
        <p>{t("Most-used quota window for each account. A single exhausted window can limit the account.")}</p>
        {capacity.rows.length ? <ul className="overview-capacity-list">
          {capacity.rows.map(row => (
            <li className="overview-capacity-row" key={row.id} data-status={row.status}>
              <div className="overview-account-name"><strong><bdi>{row.label}</bdi></strong><span>{row.window ? localizedWindowLabel(row.window.label,locale) : t(row.message ?? "Unknown")}</span></div>
              {row.window ? <>
                <div className="overview-meter" role="progressbar" aria-label={t("{account} · {window} used",{account:row.label,window:localizedWindowLabel(row.window.label,locale)})} aria-valuemin={0} aria-valuemax={100} aria-valuenow={row.window.usedPercent}>
                  <span style={{width:row.window.usedPercent + "%"}} />
                </div>
                <span className="overview-percentage">{localizedPercent(row.window.usedPercent,locale)}</span>
              </> : <span className="overview-unknown">{t("Unknown")}</span>}
            </li>
          ))}
        </ul> : <p className="overview-empty">{t("No accounts to display. Add an account to see capacity.")}</p>}
        {capacity.total > capacity.rows.length ? <p>{t("Showing {shown} of {total} accounts, prioritizing those needing attention.",{shown:localizedNumber(capacity.rows.length,locale),total:localizedNumber(capacity.total,locale)})}</p> : null}
        <a className="workspace-link" href="#usage">{t("View all quota windows")}</a>
      </article>
      <article className="workspace-summary-card overview-wide" aria-label={t("Upcoming quota resets")}>
        <div className="overview-card-heading">
          <h2>{t("Upcoming quota resets")}</h2>
          <span className="overview-meta">{t("Next {count} known",{count:localizedNumber(Math.min(5,capacity.resetCount),locale)})}</span>
        </div>
        {capacity.resets.length ? <ol className="overview-reset-list">
          {capacity.resets.map(reset => (
            <li key={JSON.stringify([reset.accountId,reset.windowId])} className="overview-reset-row">
              <span className="overview-reset-dot" aria-hidden="true"/>
              <div className="overview-account-name"><strong><bdi>{reset.label}</bdi></strong><span>{localizedWindowLabel(reset.windowLabel,locale)}</span></div>
              <div className="overview-reset-time"><strong>{localizedCountdown(reset.resetAt,nowMs,locale)}</strong><time dateTime={reset.resetAt}>{new Date(reset.at).toLocaleString(locale==="en"?undefined:locale,{month:"short",day:"numeric",hour:"2-digit",minute:"2-digit"})}</time></div>
            </li>
          ))}
        </ol> : <p className="overview-empty">{t("No upcoming resets from current readings.")}</p>}
        <p>{t("Scheduled resets are not confirmation of renewed capacity. Refresh after a reset before relying on it.")}</p>
        <a className="workspace-link" href="#usage">{t("View reset times")}</a>
      </article>
    </>
  );
}
