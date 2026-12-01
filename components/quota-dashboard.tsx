"use client";

import { FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { WorkspaceNavigation } from "./workspace-navigation";
import { LocaleProvider, useLocale, LanguageSettings } from "./locale-provider";
import { localizedCountdown, localizedWindowLabel, localizedPercent, localizedNumber } from "@/lib/i18n/format";
import type { Translation, Locale } from "@/lib/i18n/catalog";
import { translateDiagnostic } from "@/lib/i18n/diagnostics";
import { OverviewCapacity, OverviewTokens } from "./workspace-overview";
import { buildOverviewCapacity, buildOverviewTokens } from "@/lib/workspace-overview";
import { workspaceViewFromHash, workspaceViewInfo, type WorkspaceView } from "@/lib/workspace-navigation";

import {
  clampPercent,
  formatCountdown,
  getAccountStatus,
  getWindowState,
  providerLabel,
  type AccountStatus,
  type QuotaAccount,
  type Provider,
  type QuotaWindow,
} from "@/lib/quota";
import { adviseAccounts, recordAdvisorHistory, TASKS, type AdvisorTask, type AdvisorHistory } from "@/lib/smart-advisor";
import { applyAccountEdit } from "@/lib/account-observation";
import {
  createGoogleModelGroupWindows,
  hasGoogleModelGroup,
  normalizeGoogleModelGroup,
} from "@/lib/google-manual";

import {
  getDueResetEvents,
  resetWindowLabel,
} from "@/lib/reset-notifications";
import {
  fetchCollectorSnapshot,
  type CollectorAccountResult,
  type CollectorConnectionState,
} from "@/lib/collector-client";
import {
  canSwitchTokenAnalytics,
  getDesktopBridge,
  requestTokenAnalytics,
} from "@/lib/collector-transport";
import {
  parseVoiceUsageCommand,
  voiceWindowLabel,
} from "@/lib/voice-command";
import {
  formatExactTokens,
  formatTokenCount,
  summarizeTokenRange,
  tokenPanelState,
  type TokenAnalyticsSnapshot,
  type TokenPanelState,
  type TokenRange,
  type TokenScanStatus,
  type TokenSourceStatus,
  type TokenTotals,
} from "@/lib/token-analytics";

const STORAGE_KEY = "quotaops:accounts:v2";
const THEME_KEY = "quotaops:theme";
const NOTIFICATIONS_KEY = "quotaops:notifications";
const SEEN_RESETS_KEY = "quotaops:seen-resets";
const SIDEBAR_KEY = "quotaops:sidebar-open";

// Collector per-account states shown to a person. A challenge is resolved by
// the person in the account's own profile (tray: Manual verification
// required), never by QuotaOps.
const COLLECTOR_ISSUE_LABELS: Record<string, string> = {
  configured: "Not checked yet",
  verification_required: "Manual verification required",
  login_required: "Sign-in required",
  unsupported: "Provider usage format unsupported",
  unavailable: "Collector data unavailable",
};

type Theme = "light" | "dark";
type Toast = { id: string; message: string };

interface SpeechRecognitionEventLike {
  results: ArrayLike<{ 0: { transcript: string } }>;
}

interface SpeechRecognitionErrorEventLike {
  error: string;
  message?: string;
}

interface SpeechRecognitionLike {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onstart: (() => void) | null;
  onresult: ((event: SpeechRecognitionEventLike) => void) | null;
  onerror: ((event: SpeechRecognitionErrorEventLike) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

type SpeechRecognitionConstructor = new () => SpeechRecognitionLike;

const STATUS_COPY: Record<AccountStatus, string> = {
  available: "Available",
  low: "Low capacity",
  limited: "At limit",
  exhausted: "Max usage",
  needs_setup: "Needs setup",
  refresh_required: "Refresh required",
};

function SvgIcon({
  children,
  size = 18,
}: {
  children: React.ReactNode;
  size?: number;
}) {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      height={size}
      viewBox="0 0 24 24"
      width={size}
    >
      {children}
    </svg>
  );
}

function OverviewIcon() {
  return (
    <SvgIcon>
      <path d="M4 11.5 12 5l8 6.5" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.7" />
      <path d="M6.5 10v8.5h11V10" stroke="currentColor" strokeLinejoin="round" strokeWidth="1.7" />
    </SvgIcon>
  );
}

function AccountsIcon() {
  return (
    <SvgIcon>
      <rect x="4.5" y="5" width="15" height="14" rx="2.5" stroke="currentColor" strokeWidth="1.7" />
      <path d="M8.5 9h7M8.5 13h7" stroke="currentColor" strokeLinecap="round" strokeWidth="1.7" />
    </SvgIcon>
  );
}

function PlusIcon() {
  return (
    <SvgIcon size={16}>
      <path d="M12 5v14M5 12h14" stroke="currentColor" strokeLinecap="round" strokeWidth="1.8" />
    </SvgIcon>
  );
}

function SidebarIcon() {
  return (
    <SvgIcon size={18}>
      <rect x="3.5" y="4" width="17" height="16" rx="2.5" stroke="currentColor" strokeWidth="1.6" />
      <path d="M8.5 4v16" stroke="currentColor" strokeWidth="1.6" />
    </SvgIcon>
  );
}


function SunIcon() {
  return (
    <SvgIcon size={17}>
      <circle cx="12" cy="12" r="3.5" stroke="currentColor" strokeWidth="1.7" />
      <path d="M12 2.8v2M12 19.2v2M2.8 12h2M19.2 12h2M5.5 5.5l1.4 1.4M17.1 17.1l1.4 1.4M18.5 5.5l-1.4 1.4M6.9 17.1l-1.4 1.4" stroke="currentColor" strokeLinecap="round" strokeWidth="1.7" />
    </SvgIcon>
  );
}

function MoonIcon() {
  return (
    <SvgIcon size={17}>
      <path d="M19.2 15.2A7.5 7.5 0 0 1 8.8 4.8 7.7 7.7 0 1 0 19.2 15.2Z" stroke="currentColor" strokeLinejoin="round" strokeWidth="1.7" />
    </SvgIcon>
  );
}

function BellIcon() {
  return (
    <SvgIcon size={17}>
      <path d="M6.5 9.5a5.5 5.5 0 0 1 11 0v3.2l1.5 2.4H5l1.5-2.4V9.5Z" stroke="currentColor" strokeLinejoin="round" strokeWidth="1.6" />
      <path d="M10 18h4" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" />
    </SvgIcon>
  );
}

function MicIcon() {
  return (
    <SvgIcon size={17}>
      <rect x="9" y="3.5" width="6" height="10" rx="3" stroke="currentColor" strokeWidth="1.6" />
      <path d="M6.5 11.5a5.5 5.5 0 0 0 11 0M12 17v3M9.5 20h5" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" />
    </SvgIcon>
  );
}

function KeyboardIcon() {
  return (
    <SvgIcon size={17}>
      <rect x="3.5" y="6.5" width="17" height="11" rx="2" stroke="currentColor" strokeWidth="1.6" />
      <path d="M7 10h.01M10 10h.01M13 10h.01M16 10h.01M8 13.5h8" stroke="currentColor" strokeLinecap="round" strokeWidth="1.8" />
    </SvgIcon>
  );
}

function TrashIcon() {
  return (
    <SvgIcon size={15}>
      <path d="M5 7h14M9 7V4.8h6V7M8 10v7M12 10v7M16 10v7M6.5 7l.7 13h9.6l.7-13" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.6" />
    </SvgIcon>
  );
}

function isQuotaWindow(value: unknown): value is QuotaWindow {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<QuotaWindow>;
  return (
    typeof candidate.id === "string" &&
    typeof candidate.label === "string" &&
    typeof candidate.usedPercent === "number" &&
    (typeof candidate.resetAt === "string" || candidate.resetAt === null)
  );
}

function normalizeStoredAccount(value: unknown): QuotaAccount | null {
  if (!value || typeof value !== "object") return null;
  const candidate = value as Record<string, unknown>;

  if (
    typeof candidate.id !== "string" ||
    typeof candidate.label !== "string" ||
    (candidate.email !== undefined && typeof candidate.email !== "string") ||
    (candidate.provider !== "claude" && candidate.provider !== "openai" && candidate.provider !== "google") ||
    typeof candidate.updatedAt !== "string"
  ) {
    return null;
  }

  const source =
    candidate.source === "manual" || candidate.source === "collector"
      ? candidate.source
      : undefined;

  let windows: QuotaWindow[] | null = null;
  if (
    Array.isArray(candidate.windows) &&
    candidate.windows.length > 0 &&
    candidate.windows.every(isQuotaWindow)
  ) {
    windows = candidate.windows.map((window) => ({
      ...window,
      usedPercent: clampPercent(window.usedPercent),
    }));
  } else if (
    candidate.provider === "claude" &&
    candidate.fiveHour &&
    candidate.weekly &&
    typeof candidate.fiveHour === "object" &&
    typeof candidate.weekly === "object"
  ) {
    const fiveHour = candidate.fiveHour as {
      usedPercent?: unknown;
      resetAt?: unknown;
    };
    const weekly = candidate.weekly as {
      usedPercent?: unknown;
      resetAt?: unknown;
    };

    if (
      typeof fiveHour.usedPercent === "number" &&
      (typeof fiveHour.resetAt === "string" || fiveHour.resetAt === null) &&
      typeof weekly.usedPercent === "number" &&
      (typeof weekly.resetAt === "string" || weekly.resetAt === null)
    ) {
      windows = [
        {
          id: "five-hour",
          label: "5-hour",
          usedPercent: clampPercent(fiveHour.usedPercent),
          resetAt: fiveHour.resetAt,
        },
        {
          id: "weekly",
          label: "Weekly",
          usedPercent: clampPercent(weekly.usedPercent),
          resetAt: weekly.resetAt,
        },
      ];
    }
  }

  if (!windows) return null;

  return {
    id: candidate.id,
    label: candidate.label,
    ...(typeof candidate.email === "string" ? { email: candidate.email } : {}),
    provider: candidate.provider,
    plan:
      typeof candidate.plan === "string" && candidate.plan.trim()
        ? candidate.plan
        : candidate.provider === "claude"
          ? "Team"
          : candidate.provider === "google"
            ? "Antigravity"
            : "ChatGPT",
    windows,
    updatedAt: candidate.updatedAt,
    ...(source ? { source } : {}),
  };
}

function loadAccounts(): QuotaAccount[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];

    return parsed
      .map(normalizeStoredAccount)
      .filter((account): account is QuotaAccount => account !== null);
  } catch {
    return [];
  }
}

function loadBoolean(key: string): boolean {
  try {
    return window.localStorage.getItem(key) === "true";
  } catch {
    return false;
  }
}

function loadSidebarOpen(): boolean {
  try {
    return window.localStorage.getItem(SIDEBAR_KEY) !== "false";
  } catch {
    return true;
  }
}


function loadSeenResets(): Set<string> {
  try {
    const raw = window.localStorage.getItem(SEEN_RESETS_KEY);
    if (!raw) return new Set();
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) && parsed.every((item) => typeof item === "string")
      ? new Set(parsed)
      : new Set();
  } catch {
    return new Set();
  }
}

function loadTheme(): Theme {
  try {
    const stored = window.localStorage.getItem(THEME_KEY);
    if (stored === "light" || stored === "dark") return stored;
  } catch {
    // Fall through to system preference.
  }

  return window.matchMedia?.("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

function toDateTimeLocal(iso: string | null): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const local = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return local.toISOString().slice(0, 16);
}

function localInputToIso(value: string): string | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}

function formatResetTimestamp(iso: string | null, locale?: string): string {
  if (!iso) return "Set reset time";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "Set reset time";
  return new Intl.DateTimeFormat(locale, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

function hasResetReached(resetAt: string | null, nowMs: number): boolean {
  if (!resetAt) return false;
  const resetMs = Date.parse(resetAt);
  return Number.isFinite(resetMs) && resetMs <= nowMs;
}

function formatUpdatedAt(iso: string, locale?: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "Unknown";
  return new Intl.DateTimeFormat(locale, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

function UsageBar({
  value,
  state,
}: {
  value: number;
  state: ReturnType<typeof getWindowState>;
}) {
  const { t } = useLocale();
  const normalized = clampPercent(value);
  return (
    <div
      className="usage-track"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={normalized}
      aria-label={t("{percent}% used",{percent:normalized})}
      data-state={state}
    >
      <span className="usage-fill" style={{ width: `${normalized}%` }} />
    </div>
  );
}

function QuotaRow({
  title,
  quotaWindow,
  nowMs,
  onChange,
  editable = true,
  readOnlyLabel = "Auto",
}: {
  title: string;
  quotaWindow: QuotaWindow;
  nowMs: number;
  onChange: (next: QuotaWindow) => void;
  editable?: boolean;
  readOnlyLabel?: string;
}) {
  const { locale, t } = useLocale();
  const state = getWindowState(quotaWindow, nowMs);
  const value = clampPercent(quotaWindow.usedPercent);

  return (
    <section className="quota-row">
      <div className="quota-row-main">
        <div className="quota-copy">
          <span className="quota-title">{localizedWindowLabel(title,locale)}</span>
          <strong>{localizedPercent(value,locale)}</strong>
        </div>
        <UsageBar value={value} state={state} />
      </div>

      <div className="reset-copy">
        <strong>{localizedCountdown(quotaWindow.resetAt, nowMs, locale)}</strong>
        <span>
          {hasResetReached(quotaWindow.resetAt, nowMs)
            ? t("Update current usage")
            : t(formatResetTimestamp(quotaWindow.resetAt,locale==="en"?undefined:locale))}
        </span>
      </div>

      {editable ? (
      <details className="inline-editor">
        <summary>{t("Edit")}</summary>
        <div className="edit-grid">
          <label>
            {t("Usage %")}
            <input
              type="number"
              min={0}
              max={100}
              step={0.1}
              value={quotaWindow.usedPercent}
              onChange={(event) =>
                onChange({
                  ...quotaWindow,
                  usedPercent: clampPercent(Number(event.target.value)),
                })
              }
            />
          </label>
          <label>
            {t("Reset time")}
            <input
              type="datetime-local"
              value={toDateTimeLocal(quotaWindow.resetAt)}
              onChange={(event) =>
                onChange({
                  ...quotaWindow,
                  resetAt: localInputToIso(event.target.value),
                })
              }
            />
          </label>
        </div>
      </details>
      ) : (
        <span className="auto-sync-label">{t(readOnlyLabel)}</span>
      )}
    </section>
  );
}

/** What the person can do about a collector state, in this app or the dev dashboard. */
function collectorStateAction(state: CollectorAccountResult, t: Translation): string | null {
  const inDesktopApp = getDesktopBridge() !== null;
  if (state.status === "verification_required" || state.status === "login_required") {
    const item = state.status === "login_required" ? "Sign in" : "Manual verification required";
    return inDesktopApp
      ? t('Open the QuotaOps tray menu and choose "{item}: {account}...". Complete the check in the window that opens, then close it.',{item:t(item),account:state.label.slice(0,40)})
      : t("Run: npm run collector:setup -- login {id} and complete the check in the window that opens.",{id:state.id});
  }
  if (state.status === "configured") return t("QuotaOps checks it automatically shortly after start.");
  if (state.status === "unavailable") return t("Make sure Google Chrome or Microsoft Edge is installed; QuotaOps retries on its next check.");
  return null;
}

function lastSuccessCopy(state: CollectorAccountResult, t: Translation, locale: Locale): string {
  return state.lastSuccessAt
    ? t("Last successful sync {time}",{time:formatUpdatedAt(state.lastSuccessAt,locale==="en"?undefined:locale)})
    : t("Never successfully synced");
}

/**
 * A configured account the collector could not read (yet). Shows its state
 * and what to do; never a percentage, because there is no reading to show.
 */
function CollectorStatusCard({ state }: { state: CollectorAccountResult }) {
  const { t, locale } = useLocale();
  const action = collectorStateAction(state,t);
  return (
    <article className="account-card" data-status="needs_setup" data-collector-state={state.status}>
      <header className="account-header">
        <div>
          <div className="account-name-row">
            <h2><bdi>{state.label}</bdi></h2>
          </div>
          <p>{t("Auto-sync")} · {lastSuccessCopy(state,t,locale)}</p>
        </div>
        <span className="status-badge" data-status="needs_setup">
          <span className="status-dot" aria-hidden="true" />
          {t(COLLECTOR_ISSUE_LABELS[state.status] ?? state.status)}
        </span>
      </header>
      <div className="quota-list">
        <p>{t(state.lastSuccessAt ? "No usage to show: QuotaOps has no reading for this account in this session." : "No usage to show: QuotaOps has no reading for this account yet.")}</p>
        {action ? <p>{action}</p> : null}
      </div>
    </article>
  );
}

function AccountCard({
  account,
  nowMs,
  recommended,
  onChange,
  onDelete,
  collectorState,
  readOnly = false,
}: {
  account: QuotaAccount;
  nowMs: number;
  recommended: boolean;
  onChange: (next: QuotaAccount) => void;
  onDelete: () => void;
  /** Latest collector state when it is not a fresh reading. */
  collectorState?: CollectorAccountResult | undefined;
  readOnly?: boolean;
}) {
  const { t, locale } = useLocale();
  const status = getAccountStatus(account, nowMs);
  const [newGoogleGroup, setNewGoogleGroup] = useState("");
  const [googleGroupError, setGoogleGroupError] = useState("");

  const updateWindow = (windowId: string, nextWindow: QuotaWindow) => {
    onChange({
      ...account,
      windows: account.windows.map((window) =>
        window.id === windowId ? nextWindow : window,
      ),
      updatedAt: new Date().toISOString(),
    });
  };

  return (
    <article className="account-card" data-status={status}>
      <header className="account-header">
        <div>
          <div className="account-name-row">
            <h2><bdi>{account.label}</bdi></h2>
            {recommended ? <span className="recommended">{t("Recommended")}</span> : null}
          </div>
          <p>
            {providerLabel(account.provider)} {account.plan} · {t(account.source === "collector" ? "auto-synced" : "manual")} · {t("updated {time}",{time:formatUpdatedAt(account.updatedAt,locale==="en"?undefined:locale)})}
          </p>
          {!readOnly && account.email ? <p><bdi>{account.email}</bdi></p> : null}
          {collectorState ? (
            <p data-collector-state={collectorState.status}>
              {t("Latest check: {status} · showing last known values from {time}",{status:t(COLLECTOR_ISSUE_LABELS[collectorState.status] ?? collectorState.status),time:formatUpdatedAt(account.updatedAt,locale==="en"?undefined:locale)})}
            </p>
          ) : null}
        </div>

        <span className="status-badge" data-status={status}>
          <span className="status-dot" aria-hidden="true" />
          {t(STATUS_COPY[status])}
        </span>
      </header>

      <div className="quota-list">
        {account.windows.map((window) => (
          <QuotaRow
            key={window.id}
            title={window.label}
            quotaWindow={window}
            nowMs={nowMs}
            onChange={(next) => updateWindow(window.id, next)}
            editable={!readOnly && account.source !== "collector"}
            readOnlyLabel={account.source === "collector" ? "Auto" : "Manual"}
          />
        ))}
      </div>

      {!readOnly && account.provider === "google" && account.source !== "collector" ? (
        <form className="form-section" onSubmit={(event) => {
          event.preventDefault();
          const group = normalizeGoogleModelGroup(newGoogleGroup);
          if (!group) {
            setGoogleGroupError("Enter a model-group name (up to 60 characters).");
            return;
          }
          if (hasGoogleModelGroup(account.windows, group)) {
            setGoogleGroupError("This model group is already tracked.");
            return;
          }
          onChange({
            ...account,
            windows: [...account.windows, ...createGoogleModelGroupWindows(group, 0, null, 0, null)],
            updatedAt: new Date().toISOString(),
          });
          setNewGoogleGroup("");
          setGoogleGroupError("");
        }}>
          <label>
            {t("Track another Antigravity model group (manual)")}
            <input
              aria-label={t("New Antigravity model group")}
              maxLength={60}
              placeholder="Gemini Flash"
              required
              value={newGoogleGroup}
              onChange={(event) => {
                setNewGoogleGroup(event.target.value);
                setGoogleGroupError("");
              }}
            />
          </label>
          {googleGroupError ? <span role="alert">{t(googleGroupError)}</span> : null}
          <button className="secondary-button" type="submit">{t("Add model group")}</button>
        </form>
      ) : null}

      {!readOnly ? <details className="account-editor">
        <summary>{t("Account details")}</summary>
        <div className="account-settings-grid">
          <label>
            {t("Display name")}
            <input
              value={account.label}
              maxLength={40}
              onChange={(event) =>
                onChange({
                  ...account,
                  label: event.target.value,
                  updatedAt: new Date().toISOString(),
                })
              }
            />
          </label>
          <label>
            {t("Email")}
            <input
              type="email"
              value={account.email ?? ""}
              maxLength={254}
              placeholder="dev@example.com"
              onChange={(event) => {
                const email = event.target.value.trim();
                const { email: _currentEmail, ...accountWithoutEmail } = account;
                onChange(
                  email
                    ? {
                        ...account,
                        email,
                        updatedAt: new Date().toISOString(),
                      }
                    : {
                        ...accountWithoutEmail,
                        updatedAt: new Date().toISOString(),
                      },
                );
              }}
            />
          </label>
          {account.source !== "collector" ? (
            <button className="danger-button" type="button" onClick={onDelete}>
              <TrashIcon />
              {t("Remove account")}
            </button>
          ) : (
            <span className="auto-sync-label">{t("Local profile details")}</span>
          )}
        </div>
      </details> : null}
    </article>
  );
}

function AddAccountDialog({
  open,
  onClose,
  onAdd,
}: {
  open: boolean;
  onClose: () => void;
  onAdd: (account: QuotaAccount) => void;
}) {
  const { t } = useLocale();
  const [label, setLabel] = useState("");
  const [provider, setProvider] = useState<"claude" | "openai" | "google">("claude");
  const [googleModelGroup, setGoogleModelGroup] = useState("Gemini Pro");
  const [fiveHourUsed, setFiveHourUsed] = useState("0");
  const [fiveHourReset, setFiveHourReset] = useState("");
  const [weeklyUsed, setWeeklyUsed] = useState("0");
  const [weeklyReset, setWeeklyReset] = useState("");

  useEffect(() => {
    if (!open) return;
    setLabel("");
    setProvider("claude");
    setGoogleModelGroup("Gemini Pro");
    setFiveHourUsed("0");
    setFiveHourReset("");
    setWeeklyUsed("0");
    setWeeklyReset("");
  }, [open]);

  if (!open) return null;

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmedLabel = label.trim();
    if (!trimmedLabel) return;
    const modelGroup = provider === "google" ? normalizeGoogleModelGroup(googleModelGroup) : null;
    if (provider === "google" && !modelGroup) return;

    const now = new Date().toISOString();
    onAdd({
      id: globalThis.crypto?.randomUUID?.() ?? `account-${Date.now()}`,
      label: trimmedLabel,
      provider,
      plan: provider === "claude" ? "Team" : provider === "google" ? "Antigravity" : "ChatGPT",
      ...(provider === "google" ? { source: "manual" as const } : {}),
      windows: provider === "google" && modelGroup
        ? createGoogleModelGroupWindows(
            modelGroup,
            Number(fiveHourUsed), localInputToIso(fiveHourReset),
            Number(weeklyUsed), localInputToIso(weeklyReset),
          )
        : [
        {
          id: "five-hour",
          label: "5-hour",
          usedPercent: clampPercent(Number(fiveHourUsed)),
          resetAt: localInputToIso(fiveHourReset),
        },
        {
          id: "weekly",
          label: "Weekly",
          usedPercent: clampPercent(Number(weeklyUsed)),
          resetAt: localInputToIso(weeklyReset),
        },
      ],
      updatedAt: now,
    });
    onClose();
  };

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={onClose}>
      <div
        aria-labelledby="add-account-title"
        aria-modal="true"
        className="modal-card"
        role="dialog"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="modal-heading">
          <div>
            <span className="page-kicker">{t("AI account")}</span>
            <h2 id="add-account-title">{t("Add account")}</h2>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label={t("Close")}>
            ×
          </button>
        </div>

        <form onSubmit={submit}>
          <label>
            {t("Provider")}
            <select
              value={provider}
              onChange={(event) =>
                setProvider(event.target.value === "google" ? "google" : event.target.value === "openai" ? "openai" : "claude")
              }
            >
              <option value="claude">Claude</option>
              <option value="openai">OpenAI / Codex</option>
              <option value="google">{t("Google / Antigravity (manual)")}</option>
            </select>
          </label>

          <label>
            {t("Account label")}
            <input
              autoFocus
              maxLength={40}
              placeholder={provider === "claude" ? "Dev 1" : provider === "google" ? "Google AI Pro" : "OpenAI 1"}
              required
              value={label}
              onChange={(event) => setLabel(event.target.value)}
            />
          </label>

          {provider === "google" ? (
            <>
              <label>
                {t("Antigravity model group")}
                <input
                  required
                  maxLength={60}
                  placeholder="Gemini Pro"
                  value={googleModelGroup}
                  onChange={(event) => setGoogleModelGroup(event.target.value)}
                />
              </label>
              <p>
                {t("Manual values only. Open Antigravity CLI /usage and enter the used percentage (100 minus the remaining percentage) and reset time for this model group. QuotaOps does not access Google sessions.")}
              </p>
            </>
          ) : null}

          <div className="form-section">
            <span>{t(provider === "google" ? "Model-group 5-hour window" : "5-hour window")}</span>
            <div className="form-grid">
              <label>
                {t("Usage %")}
                <input
                  min={0}
                  max={100}
                  step={0.1}
                  type="number"
                  value={fiveHourUsed}
                  onChange={(event) => setFiveHourUsed(event.target.value)}
                />
              </label>
              <label>
                {t("Reset time")}
                <input
                  type="datetime-local"
                  value={fiveHourReset}
                  onChange={(event) => setFiveHourReset(event.target.value)}
                />
              </label>
            </div>
          </div>

          <div className="form-section">
            <span>{t(provider === "google" ? "Model-group weekly window" : "Weekly window")}</span>
            <div className="form-grid">
              <label>
                {t("Usage %")}
                <input
                  min={0}
                  max={100}
                  step={0.1}
                  type="number"
                  value={weeklyUsed}
                  onChange={(event) => setWeeklyUsed(event.target.value)}
                />
              </label>
              <label>
                {t("Reset time")}
                <input
                  type="datetime-local"
                  value={weeklyReset}
                  onChange={(event) => setWeeklyReset(event.target.value)}
                />
              </label>
            </div>
          </div>

          <div className="modal-actions">
            <button className="secondary-button" type="button" onClick={onClose}>
              {t("Cancel")}
            </button>
            <button className="primary-button" type="submit">
              {t("Add account")}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

const TOKEN_STATE_LABELS: Record<TokenPanelState, string> = {
  checking: "Connecting",
  offline: "Collector offline",
  disabled: "Off",
  scanning: "Scanning",
  unavailable: "Unavailable",
  partial: "Partial: still reading older files",
  complete: "Complete",
  zero: "No usage found",
};

const TOKEN_SOURCES: Array<{ source: TokenSourceStatus["source"]; provider: Provider; label: string }> = [
  { source: "claude-code", provider: "claude", label: "Claude Code" },
  { source: "codex", provider: "openai", label: "Codex" },
  { source: "google-antigravity", provider: "google", label: "Antigravity" },
];

function sourceStateLabel(source: TokenSourceStatus | undefined, t: Translation, locale: Locale): string {
  if (!source) return t("Not reported");
  switch (source.state) {
    case "ok":
      return locale==="en" ? `Complete · ${source.files} file${source.files === 1 ? "" : "s"}` : t("Complete · files: {count}",{count:source.files});
    case "partial":
      return t("Partial");
    case "disabled":
      return t("Off");
    default:
      return t("No history found");
  }
}

function TokenBreakdown({ totals }: { totals: TokenTotals }) {
  const { t, locale } = useLocale();
  return (
    <div className="token-breakdown">
      <div>
        <span>{t("Generated (output)")}</span>
        <strong>{formatTokenCount(totals.outputTokens,locale==="en"?undefined:locale)}</strong>
        {totals.reasoningTokens !== undefined ? (
          <small>{t("incl. {count} reasoning",{count:formatTokenCount(totals.reasoningTokens,locale==="en"?undefined:locale)})}</small>
        ) : null}
      </div>
      <div>
        <span>{t("Input")}</span>
        <strong>{formatTokenCount(totals.inputTokens,locale==="en"?undefined:locale)}</strong>
      </div>
      <div>
        <span>{t("Cache read")}</span>
        <strong>{formatTokenCount(totals.cacheReadTokens,locale==="en"?undefined:locale)}</strong>
      </div>
      <div>
        <span>{t("Cache write")}</span>
        <strong>{formatTokenCount(totals.cacheWriteTokens,locale==="en"?undefined:locale)}</strong>
      </div>
    </div>
  );
}

/** One line per consented source: what the totals are based on. */
function coverageLine(source: TokenSourceStatus, t: Translation, locale: Locale): string | null {
  const c = source.coverage;
  // Nothing found or not consented: the source card already says so.
  if (!c || source.state === "disabled" || c.filesDiscovered === 0) return null;
  const label = source.source === "claude-code" ? "Claude Code" : source.source === "codex" ? "Codex" : "Antigravity";
  const parts = [locale==="en" ? `${label}: ${c.filesRead} of ${c.filesDiscovered} session file${c.filesDiscovered === 1 ? "" : "s"} read` : t("{source}: session files read: {read} of {total}",{source:label,read:c.filesRead,total:c.filesDiscovered})];
  if (c.oldestDate) parts.push(t("activity from {date}",{date:c.oldestDate}));
  if (c.filesRemoved > 0) parts.push(locale==="en" ? `${c.filesRemoved} file${c.filesRemoved === 1 ? "" : "s"} removed from disk since QuotaOps started` : t("Files removed since QuotaOps started: {count}",{count:c.filesRemoved}));
  if (c.malformed > 0) parts.push(locale==="en" ? `${c.malformed} unreadable line${c.malformed === 1 ? "" : "s"} skipped` : t("Unreadable lines skipped: {count}",{count:c.malformed}));
  if (c.oversized > 0) parts.push(locale==="en" ? `${c.oversized} oversized usage record${c.oversized === 1 ? "" : "s"} skipped` : t("Oversized usage records skipped: {count}",{count:c.oversized}));
  if (c.duplicates > 0) parts.push(t("{count} repeated reports merged",{count:formatExactTokens(c.duplicates,locale==="en"?undefined:locale)}));
  return parts.join(" · ");
}

function TokenAnalyticsPanel({
  analytics,
  status,
  range,
  nowMs,
  onRangeChange,
  collectorState,
  canSwitch,
  switching,
  onSwitch,
}: {
  analytics: TokenAnalyticsSnapshot | null;
  status: TokenScanStatus | null;
  range: TokenRange;
  nowMs: number;
  onRangeChange: (range: TokenRange) => void;
  collectorState: CollectorConnectionState;
  /** Desktop app: the dashboard can ask to switch token analytics. */
  canSwitch: boolean;
  switching: boolean;
  onSwitch: (enabled: boolean) => void;
}) {
  const { t, locale } = useLocale();
  const state = tokenPanelState(analytics, status, collectorState);
  const summary = analytics ? summarizeTokenRange(analytics, range, nowMs) : null;
  const ranges: Array<{ id: TokenRange; label: string }> = [
    { id: "today", label: "Today" },
    { id: "7d", label: "7 days" },
    { id: "30d", label: "30 days" },
    { id: "all", label: "All time" },
  ];
  const accounts = analytics?.accounts ?? [];
  const attributed = accounts.filter((item) => item.account !== null);

  return (
    <section className="token-panel" aria-labelledby="token-analytics-title">
      <div className="token-panel-heading">
        <div>
          <span className="page-kicker">{t("Token Analytics")}</span>
          <h2 id="token-analytics-title">{t("Locally observed work")}</h2>
          <p>
            {t("Numeric usage only, from Claude Code and Codex session logs and opted-in Antigravity CLI events on this PC. Session files may contain private prompts and responses; they are parsed locally, not included in the aggregates.")}
          </p>
        </div>
        <span className="token-state" data-state={state}>
          {t(TOKEN_STATE_LABELS[state])}
        </span>
      </div>

      {state === "checking" ? (
        <div className="token-empty-state">{t("Connecting to the local collector...")}</div>
      ) : state === "offline" ? (
        <div className="token-empty-state">
          {t("Start the local collector to read numeric token usage from Claude Code and Codex session logs on this PC.")}
        </div>
      ) : state === "disabled" ? (
        <div className="token-cta">
          <div>
            <strong>{t("Token analytics is off.")}</strong>
            <p>
              {t("Turn it on to see the total tokens processed by Claude Code and Codex on this PC. QuotaOps asks for consent before parsing local history files. Only usage aggregates and limited operational metadata are retained.")}
            </p>
          </div>
          {canSwitch ? (
            <button
              className="primary-button"
              type="button"
              disabled={switching}
              onClick={() => onSwitch(true)}
            >
              {t(switching ? "Waiting for your choice..." : "Turn on token analytics")}
            </button>
          ) : (
            <code className="token-cta-command">
              npm run collector:setup -- tokens-auto enable claude-code
            </code>
          )}
        </div>
      ) : !analytics ? (
        <div className="token-empty-state">
          {state === "unavailable"
            ? t("The local session history could not be read. QuotaOps tries again in a few minutes.")
            : t("Reading the local session history. The first totals appear in a few seconds; large histories finish over several passes.")}
        </div>
      ) : (
        <>
          {(() => {
            const lifetime = analytics.basis === "observed_lifetime";
            const scope = lifetime
              ? analytics.ledger?.since ? t("Observed lifetime since {date}",{date:analytics.ledger.since.slice(0,10)}) : t("Observed lifetime")
              : t("All time · retained history");
            const progress = analytics.sources
              .map((source) => source.coverage)
              .filter((coverage): coverage is NonNullable<typeof coverage> => Boolean(coverage));
            const read = progress.reduce((sum, coverage) => sum + coverage.filesRead, 0);
            const found = progress.reduce((sum, coverage) => sum + coverage.filesDiscovered, 0);
            return (
              <>
                <div className="token-hero token-hero-pair">
                  <div>
                    <span>{t("Generated tokens")} · {scope}</span>
                    <strong>{formatTokenCount(analytics.totals.outputTokens,locale==="en"?undefined:locale)}</strong>
                    <small>
                      {t("{count} output tokens",{count:formatExactTokens(analytics.totals.outputTokens,locale==="en"?undefined:locale)})}{state === "partial" ? " "+t("so far") : ""}
                    </small>
                  </div>
                  <div>
                    <span>{t("Total processed")} · {scope}</span>
                    <strong>{formatTokenCount(analytics.totals.totalTokens,locale==="en"?undefined:locale)}</strong>
                    <small>
                      {t("{count} tokens: input + output + cache",{count:formatExactTokens(analytics.totals.totalTokens,locale==="en"?undefined:locale)})}{state === "partial" ? " "+t("so far") : ""}
                    </small>
                  </div>
                </div>
                {state === "partial" && found > 0 ? (
                  <div className="token-progress" role="progressbar" aria-valuemin={0} aria-valuemax={found} aria-valuenow={read}>
                    <span style={{ width: `${Math.min(100, Math.round((100 * read) / found))}%` }} />
                    <small>{t("Reading local history: {read} of {total} files. Totals grow until every file is read.",{read,total:found})}</small>
                  </div>
                ) : null}
                <TokenBreakdown totals={analytics.totals} />
                <p className="token-basis-note">
                  {lifetime
                    ? t("Kept by the local usage ledger ({count} records), including sessions whose files were later deleted.",{count:formatExactTokens(analytics.ledger?.records ?? 0,locale==="en"?undefined:locale)}) +
                      (analytics.retainedTotals ? " "+t("Files on disk now: {processed} processed, {generated} generated.",{processed:formatTokenCount(analytics.retainedTotals.totalTokens,locale==="en"?undefined:locale),generated:formatTokenCount(analytics.retainedTotals.outputTokens,locale==="en"?undefined:locale)}) : "") +
                      (analytics.ledger && analytics.ledger.corrupt > 0 ? " "+t("Damaged ledger lines ignored: {count}.",{count:analytics.ledger.corrupt}) : "")
                    : t("Counted from the session files currently on this PC. Claude Code deletes old session files, so this total can go down when it does; QuotaOps does not keep copies unless the usage ledger is turned on.")}
                </p>
              </>
            );
          })()}

          <div className="token-source-grid">
            {TOKEN_SOURCES.map((item) => {
              const source = analytics.sources.find((candidate) => candidate.source === item.source);
              const totals = analytics.providers.find((candidate) => candidate.provider === item.provider)?.totals;
              return (
                <div className="token-source-card" data-state={source?.state ?? "missing"} key={item.source}>
                  <span>{item.label}</span>
                  <strong>
                    {/* Off or no history: a dash, never a 0 that looks like measured zero work. */}
                    {source?.state === "disabled" || source?.state === "not_found" || !source
                      ? "—"
                      : formatTokenCount(totals?.totalTokens ?? 0,locale==="en"?undefined:locale)}
                  </strong>
                  <small title={source?.message ? translateDiagnostic(source.message,locale) : undefined}>{sourceStateLabel(source,t,locale)}</small>
                </div>
              );
            })}
          </div>

          {accounts.length > 0 ? (
            <div className="token-accounts">
              <h3>{t("Claude Code by Claude account · All time")}</h3>
              <ul>
                {accounts.map((item) => (
                  <li key={item.account ?? item.attribution}>
                    <span>
                      {item.account
                        ? t("Claude account ·{id}",{id:item.account.slice(0,6)})
                        : item.attribution === "several_accounts"
                          ? t("Not attributed: sessions that name several accounts")
                          : t("Not attributed: sessions without an account record")}
                      {item.current ? <em> · {t("signed in to Claude Code now")}</em> : null}
                    </span>
                    <span className="token-account-sessions">
                      {locale==="en"?`${item.sessions} session${item.sessions===1?"":"s"}`:t("Sessions: {count}",{count:item.sessions})}
                    </span>
                    <strong>{formatTokenCount(item.totals.totalTokens,locale==="en"?undefined:locale)}</strong>
                  </li>
                ))}
              </ul>
              <p className="token-source-note">
                {attributed.length > 0
                  ? t("A session counts for an account only when Claude Code recorded exactly one account id in it. Usage is never guessed or split. These accounts are not linked to your QuotaOps accounts yet.")
                  : t("No session in this history records an account id, so no usage is attributed to an account.")}
              </p>
            </div>
          ) : null}

          {(analytics.models ?? []).length > 0 ? (
            <div className="token-accounts token-models">
              <h3>{t("By model")} · {locale==="en"?(analytics.basis==="observed_lifetime"?"observed lifetime":"all time"):t(analytics.basis==="observed_lifetime"?"Observed lifetime":"All time")}</h3>
              <ul>
                {(analytics.models ?? []).map((item) => (
                  <li key={`${item.provider}:${item.model}`}>
                    <span>{item.model}</span>
                    <span className="token-account-sessions">{t("{count} generated",{count:formatTokenCount(item.totals.outputTokens,locale==="en"?undefined:locale)})}</span>
                    <strong>{formatTokenCount(item.totals.totalTokens,locale==="en"?undefined:locale)}</strong>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          <div className="token-range-section">
            <div className="token-range-heading">
              <h3>{t("By period")}</h3>
              <div className="token-range" aria-label={t("Token analytics range")}>
                {ranges.map((option) => (
                  <button
                    className="token-range-button"
                    data-active={range === option.id ? "true" : "false"}
                    key={option.id}
                    type="button"
                    onClick={() => onRangeChange(option.id)}
                  >
                    {t(option.label)}
                  </button>
                ))}
              </div>
            </div>
            {summary ? (
              <div className="token-total-row">
                <div className="token-total">
                  <span>{t("Generated")} · {t(ranges.find((option) => option.id === range)?.label ?? "Today")}</span>
                  <strong>{formatTokenCount(summary.totals.outputTokens,locale==="en"?undefined:locale)}</strong>
                  <small>{t("{count} total processed",{count:formatTokenCount(summary.totals.totalTokens,locale==="en"?undefined:locale)})}</small>
                </div>
                <TokenBreakdown totals={summary.totals} />
              </div>
            ) : null}
          </div>

          <p className="token-source-note">
            {state === "unavailable"
              ? t("The last pass failed; these are the last totals read.")+" "
              : null}
            {t("Scanned {time}. Counts cover only sessions on this PC, not provider-wide usage.",{time:formatUpdatedAt(status?.scannedAt ?? analytics.generatedAt,locale==="en"?undefined:locale)})}
            {analytics.sources.map(source=>coverageLine(source,t,locale)).filter(Boolean).map((line) => ` ${line}.`).join("")}
            {analytics.sources
              .filter((source) => source.state === "partial" && source.message)
              .map((source) => ` ${source.message ? translateDiagnostic(source.message,locale) : ""}`)
              .join("")}
          </p>
          {canSwitch ? (
            <button
              className="token-switch-off"
              type="button"
              disabled={switching}
              onClick={() => onSwitch(false)}
            >
              {t("Turn off token analytics")}
            </button>
          ) : null}
        </>
      )}
    </section>
  );
}

export function QuotaDashboard() {
  return <LocaleProvider><DashboardContent /></LocaleProvider>;
}

function DashboardContent() {
  const { locale, t } = useLocale();
  const [accounts, setAccounts] = useState<QuotaAccount[]>([]);
  const [nowMs, setNowMs] = useState(0);
  const [ready, setReady] = useState(false);
  const [theme, setTheme] = useState<Theme>("light");
  const [addOpen, setAddOpen] = useState(false);
  const [notificationsEnabled, setNotificationsEnabled] = useState(false);
  const [listening, setListening] = useState(false);
  const [shortcutHelpOpen, setShortcutHelpOpen] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [view, setView] = useState<WorkspaceView>("overview");
  const pageHeadingRef = useRef<HTMLHeadingElement>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [collectorState, setCollectorState] = useState<CollectorConnectionState>("checking");
  const [collectorIssues, setCollectorIssues] = useState<CollectorAccountResult[]>([]);
  // Every configured account the collector reports without a fresh reading.
  const [collectorStates, setCollectorStates] = useState<CollectorAccountResult[]>([]);
  const [advisorFreshIds, setAdvisorFreshIds] = useState<string[]>([]);
  const [advisorHistory, setAdvisorHistory] = useState<AdvisorHistory>({});
  const [advisorTask, setAdvisorTask] = useState<AdvisorTask>("coding");
  const [advisorProvider, setAdvisorProvider] = useState<Provider | null>(null);
  const [advisorPrevious, setAdvisorPrevious] = useState<{ context: string; id: string } | null>(null);
  const [collectorLastSync, setCollectorLastSync] = useState<string | null>(null);
  const [tokenAnalytics, setTokenAnalytics] =
    useState<TokenAnalyticsSnapshot | null>(null);
  // The headline already shows all time; the period view starts at today.
  const [tokenRange, setTokenRange] = useState<TokenRange>("today");
  const [tokenStatus, setTokenStatus] = useState<TokenScanStatus | null>(null);
  const [tokenSwitching, setTokenSwitching] = useState(false);
  const [canSwitchTokens, setCanSwitchTokens] = useState(false);
  // Lets token actions read the snapshot again at once instead of waiting
  // for the next 30 s tick.
  const syncNowRef = useRef<(() => void) | null>(null);
  const seenResetsRef = useRef<Set<string>>(new Set());
  const speechRef = useRef<SpeechRecognitionLike | null>(null);

  // While token analytics scans (first pass, or older files still pending),
  // read the snapshot every 3 s so the totals and state update by themselves.
  const tokenBusy = tokenStatus?.state === "scanning" || tokenStatus?.pending === true;
  useEffect(() => {
    if (!tokenBusy) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") syncNowRef.current?.();
    }, 3_000);
    return () => window.clearInterval(timer);
  }, [tokenBusy]);

  useEffect(() => {
    const onHashChange = () => setView(workspaceViewFromHash(window.location.hash));
    onHashChange();
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  useEffect(() => {
    if (!ready) return;
    // Focus the new page, not a removed panel. Avoid smooth scrolling when
    // switching workspaces and respect the document's single scroll surface.
    window.scrollTo({ top: 0, behavior: "instant" });
    pageHeadingRef.current?.focus({ preventScroll: true });
  }, [view, ready]);

  const switchTokenAnalytics = async (enabled: boolean) => {
    if (tokenSwitching) return;
    setTokenSwitching(true);
    try {
      const result = await requestTokenAnalytics(enabled);
      if (result === "off") {
        setTokenAnalytics(null);
        setTokenStatus({ state: "scanning", scannedAt: null, pending: false });
      }
      if (result === "error") showToast(t("Token analytics could not be changed. Try again from the tray menu."));
      if (result === "busy") showToast(t("QuotaOps is busy with another action. Try again in a moment."));
    } catch {
      showToast(t("Token analytics could not be changed. Try again from the tray menu."));
    } finally {
      setTokenSwitching(false);
      syncNowRef.current?.();
    }
  };

  useEffect(() => {
    setCanSwitchTokens(canSwitchTokenAnalytics());
    setAccounts(loadAccounts());
    const initialTheme = loadTheme();
    setTheme(initialTheme);
    document.documentElement.dataset.theme = initialTheme;
    setNowMs(Date.now());
    setNotificationsEnabled(loadBoolean(NOTIFICATIONS_KEY));
    setSidebarOpen(loadSidebarOpen());
    seenResetsRef.current = loadSeenResets();
    setReady(true);

    const timer = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (!ready) return;
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(accounts));
    } catch {
      // The dashboard remains usable in memory if browser storage is unavailable.
    }
  }, [accounts, ready]);

  useEffect(() => {
    if (!ready) return;
    try {
      window.localStorage.setItem(SIDEBAR_KEY, String(sidebarOpen));
    } catch {
      // Sidebar state still applies for the current session.
    }
  }, [ready, sidebarOpen]);


  useEffect(() => {
    if (!ready) return;

    let cancelled = false;
    let controller: AbortController | null = null;

    const sync = async () => {
      controller?.abort();
      const request = new AbortController();
      controller = request;

      try {
        const snapshot = await fetchCollectorSnapshot(request.signal);
        if (cancelled || request.signal.aborted) return;

        setCollectorState("connected");
        const failedIds = new Set(snapshot.issues.map(issue => issue.id));
        const successful = snapshot.accounts.filter(account => !failedIds.has(account.id));
        const observedAt = Date.now();
        setNowMs(observedAt);
        setAdvisorFreshIds(successful.map(account => account.id));
        setAdvisorHistory(previous => recordAdvisorHistory(previous, successful, observedAt));
        setCollectorLastSync(snapshot.generatedAt);
        // Keep the previous object when nothing changed: a new object every
        // 30 s re-renders the whole dashboard for nothing.
        setTokenAnalytics((previous) =>
          JSON.stringify(previous) === JSON.stringify(snapshot.tokens) ? previous : snapshot.tokens);
        setTokenStatus((previous) =>
          JSON.stringify(previous) === JSON.stringify(snapshot.tokenStatus) ? previous : snapshot.tokenStatus);
        setCollectorStates((previous) =>
          JSON.stringify(previous) === JSON.stringify(snapshot.issues) ? previous : snapshot.issues);
        // "Not checked yet" is information, not something to fix.
        const nextIssues = snapshot.issues.filter(issue => issue.status !== "configured");
        setCollectorIssues((previous) =>
          JSON.stringify(previous) === JSON.stringify(nextIssues)
            ? previous
            : nextIssues);

        if (snapshot.accounts.length > 0) {
          setAccounts((current) => {
            const collectorLabels = new Set(
              snapshot.accounts.map(
                (account) =>
                  `${account.provider}:${account.label.trim().toLowerCase()}`,
              ),
            );
            const collectorIds = new Set(snapshot.accounts.map((account) => account.id));

            const preserved = current.filter((account) => {
              if (collectorIds.has(account.id)) return false;
              if (
                account.source !== "collector" &&
                collectorLabels.has(
                  `${account.provider}:${account.label.trim().toLowerCase()}`,
                )
              ) {
                return false;
              }
              return true;
            });

            const mergedCollectorAccounts = snapshot.accounts.map((account) => {
              const existing = current.find((item) => item.id === account.id);
              return {
                ...account,
                label: existing?.label?.trim() || account.label,
                ...(existing?.email?.trim()
                  ? { email: existing.email.trim() }
                  : {}),
              };
            });

            return [...preserved, ...mergedCollectorAccounts];
          });
        }
      } catch {
        if (cancelled || request.signal.aborted) return;
        setCollectorState("offline");
        setAdvisorFreshIds([]);
      }
    };

    // While the window is hidden (QuotaOps in the tray) nobody sees the
    // snapshot; read it again as soon as the window is shown. Reset
    // notifications run on their own clock and keep working while hidden.
    const syncIfVisible = () => {
      if (document.visibilityState !== "hidden") void sync();
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible") void sync();
    };
    void sync();
    syncNowRef.current = () => void sync();
    const timer = window.setInterval(syncIfVisible, 30_000);
    document.addEventListener("visibilitychange", onVisibility);
    const unsubscribeConsent = getDesktopBridge()?.onTokenConsentChanged?.(() => {
      // Tray and dashboard changes both invalidate previous renderer work.
      controller?.abort();
      setTokenAnalytics(null);
      setTokenStatus({ state: "scanning", scannedAt: null, pending: false });
      void sync();
    });

    return () => {
      unsubscribeConsent?.();
      syncNowRef.current = null;
      cancelled = true;
      controller?.abort();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [ready]);

  useEffect(() => {
    if (!ready) return;
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem(THEME_KEY, theme);
    } catch {
      // Theme still applies for the current session.
    }
  }, [theme, ready]);

  useEffect(() => {
    if (!ready || !notificationsEnabled || !nowMs) return;

    const due = getDueResetEvents(accounts, nowMs, seenResetsRef.current);
    if (due.length === 0) return;

    for (const event of due) {
      seenResetsRef.current.add(event.key);
      const message = t("{account}: {window} reset is due.",{account:event.accountLabel,window:locale==="en"?resetWindowLabel(event.windowLabel):t("{window} limit",{window:localizedWindowLabel(event.windowLabel,locale)})});
      setToasts((current) => [...current, { id: event.key, message }]);

      if ("Notification" in window && Notification.permission === "granted") {
        new Notification("QuotaOps", { body: message });
      }
    }

    try {
      window.localStorage.setItem(
        SEEN_RESETS_KEY,
        JSON.stringify([...seenResetsRef.current]),
      );
    } catch {
      // In-app notifications still work.
    }
  }, [accounts, notificationsEnabled, nowMs, ready,t]);

  useEffect(() => {
    if (!ready) return;

    const handler = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.tagName === "SELECT" ||
        target?.isContentEditable;
      if (typing) return;

      if (event.key.toLowerCase() === "n") {
        event.preventDefault();
        setAddOpen(true);
      } else if (event.key.toLowerCase() === "t") {
        event.preventDefault();
        setTheme((current) => (current === "light" ? "dark" : "light"));
      } else if (event.key === "?") {
        event.preventDefault();
        setShortcutHelpOpen(true);
      }
    };

    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [ready]);

  const selectedProvider = advisorProvider ??
    (accounts.some(account => account.provider === "claude") ? "claude" : accounts[0]?.provider ?? "claude");
  const advisorContext = selectedProvider + ":" + advisorTask;
  const advisor = useMemo(() => adviseAccounts(nowMs ? accounts : [], {
    provider: selectedProvider, task: advisorTask, nowMs,
    freshIds: advisorFreshIds, history: advisorHistory,
    previousId: advisorPrevious?.context === advisorContext ? advisorPrevious.id : null,
  }), [accounts, selectedProvider, advisorTask, nowMs, advisorFreshIds, advisorHistory, advisorPrevious, advisorContext]);
  const recommended = advisor.recommended?.account ?? null;
  const recommendedId = recommended?.id ?? null;
  useEffect(() => {
    setAdvisorPrevious(previous => {
      if (!recommendedId) return previous === null ? previous : null;
      if (previous?.context === advisorContext && previous.id === recommendedId) return previous;
      return { context: advisorContext, id: recommendedId };
    });
  }, [advisorContext, recommendedId]);

  const statusOnlyStates = useMemo(
    () => collectorStates.filter((state) => !accounts.some((account) => account.id === state.id)),
    [collectorStates, accounts],
  );

  const summary = useMemo(() => {
    if (!nowMs) {
      return { available: 0, low: 0, limited: 0, refresh: 0, setup: 0 };
    }

    return accounts.reduce(
      (acc, account) => {
        const status = getAccountStatus(account, nowMs);
        if (status === "available") acc.available += 1;
        if (status === "low") acc.low += 1;
        if (status === "limited" || status === "exhausted") acc.limited += 1;
        if (status === "refresh_required") acc.refresh += 1;
        if (status === "needs_setup") acc.setup += 1;
        return acc;
      },
      { available: 0, low: 0, limited: 0, refresh: 0, setup: 0 },
    );
  }, [accounts, nowMs]);

  const overviewCapacity = useMemo(() => buildOverviewCapacity(accounts, statusOnlyStates, advisorFreshIds, collectorState, nowMs),
    [accounts, statusOnlyStates, advisorFreshIds, collectorState, nowMs]);
  const overviewTokens = useMemo(() => buildOverviewTokens(tokenAnalytics, tokenStatus, collectorState, nowMs),
    [tokenAnalytics, tokenStatus, collectorState, nowMs]);

  const updateAccount = (next: QuotaAccount) => {
    setAccounts((current) =>
      current.map(account => applyAccountEdit(account, next)),
    );
  };

  const enableNotifications = async () => {
    if (!("Notification" in window)) {
      setToasts((current) => [
        ...current,
        { id: String(Date.now()), message: t("Notifications are not supported by this browser.") },
      ]);
      return;
    }

    const permission = await Notification.requestPermission();
    const enabled = permission === "granted";
    setNotificationsEnabled(enabled);
    try {
      window.localStorage.setItem(NOTIFICATIONS_KEY, String(enabled));
    } catch {
      // Preference still applies for the current session.
    }
  };

  const toggleNotifications = () => {
    if (!notificationsEnabled) {
      void enableNotifications();
      return;
    }
    setNotificationsEnabled(false);
    try {
      window.localStorage.setItem(NOTIFICATIONS_KEY, "false");
    } catch {
      // Preference still applies for the current session.
    }
  };

  const showToast = (message: string) => {
    setToasts((current) => [
      ...current,
      { id: `${Date.now()}-${Math.random()}`, message },
    ]);
  };

  const ensureMicrophonePermission = async (): Promise<boolean> => {
    if (!navigator.mediaDevices?.getUserMedia) {
      return true;
    }

    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      for (const track of stream.getTracks()) track.stop();
      return true;
    } catch (error) {
      const name =
        error instanceof DOMException ? error.name : "MicrophoneError";

      if (name === "NotAllowedError" || name === "SecurityError") {
        showToast(
          t("Microphone access is blocked. Allow microphone permission for localhost in your browser, then try again."),
        );
      } else if (name === "NotFoundError") {
        showToast(t("No microphone was detected on this device."));
      } else {
        showToast(t("Could not access the microphone. Check your browser and Windows microphone settings."));
      }

      return false;
    }
  };

  const startVoiceCommand = async () => {
    if (getDesktopBridge()) {
      showToast(t("Voice input is unavailable in the local-only desktop app."));
      return;
    }
    const speechWindow = window as typeof window & {
      SpeechRecognition?: SpeechRecognitionConstructor;
      webkitSpeechRecognition?: SpeechRecognitionConstructor;
    };
    const Recognition =
      speechWindow.SpeechRecognition ?? speechWindow.webkitSpeechRecognition;

    if (!Recognition) {
      showToast(
        t("Voice input is not supported by this browser. Try the latest Chrome or Edge."),
      );
      return;
    }

    if (!window.confirm(t("Browser voice recognition may send microphone audio to your browser provider's speech service. Continue?"))) return;
    if (!(await ensureMicrophonePermission())) {
      setListening(false);
      return;
    }

    speechRef.current?.stop();
    const recognition = new Recognition();
    speechRef.current = recognition;

    recognition.lang = navigator.language || "en-US";
    recognition.interimResults = false;
    recognition.continuous = false;

    recognition.onstart = () => {
      setListening(true);
      showToast(t('Listening… Try: "Dev 1 weekly 82".'));
    };

    recognition.onresult = (event) => {
      const transcript = event.results[0]?.[0]?.transcript?.trim() ?? "";
      if (!transcript) {
        showToast(t("I did not catch any speech. Try again and speak close to the microphone."));
        return;
      }

      const command = parseVoiceUsageCommand(transcript, accounts);

      if (!command) {
        showToast(
          t('Heard: "{transcript}". Try: "Dev 1 weekly 82" or "Dev 2 five hour 40".',{transcript}),
        );
        return;
      }

      setAccounts((current) =>
        current.map((account) => {
          if (account.id !== command.accountId || account.source === "collector") return account;
          return {
            ...account,
            windows: account.windows.map((window) =>
              window.id === command.windowId
                ? { ...window, usedPercent: command.usedPercent }
                : window,
            ),
            updatedAt: new Date().toISOString(),
          };
        }),
      );

      showToast(
        t("Updated {account} {window} to {percent}%.",{account:command.accountLabel,window:localizedWindowLabel(voiceWindowLabel(command.windowLabel),locale),percent:command.usedPercent}),
      );
    };

    recognition.onerror = (event) => {
      setListening(false);

      const copy: Record<string, string> = {
        "not-allowed":
          t("Microphone permission was denied. Allow microphone access for localhost and try again."),
        "service-not-allowed":
          t("The browser speech-recognition service is blocked or unavailable."),
        "audio-capture":
          t("The browser could not capture microphone audio. Check Windows microphone permissions."),
        "no-speech":
          t("No speech was detected. Try again and speak after Listening appears."),
        network:
          t("Speech recognition could not reach the browser speech service. Voice input may require internet access."),
        aborted: t("Voice input was stopped."),
      };

      showToast(
        copy[event.error] ??
          t("Voice input failed ({error}). Try Chrome/Edge and check microphone permissions.",{error:event.error}),
      );
    };

    recognition.onend = () => {
      setListening(false);
    };

    try {
      recognition.start();
    } catch {
      setListening(false);
      showToast(t("Voice input could not start. Wait a moment and try again."));
    }
  };

  const removeAccount = (account: QuotaAccount) => {
    if (!window.confirm(t("Remove {account} from QuotaOps?",{account:account.label}))) return;
    setAccounts((current) => current.filter((item) => item.id !== account.id));
  };

  if (!ready || !nowMs) {
    return (
      <main className="loading-shell">
        <div className="loading-card">{t("Loading QuotaOps…")}</div>
      </main>
    );
  }

  return (
    <>
      <div className="app-shell" data-sidebar-open={sidebarOpen ? "true" : "false"}>
        {sidebarOpen ? (
        <aside className="sidebar">
          <div className="sidebar-top">
            <div className="sidebar-brand">
              <strong>QuotaOps</strong>
              <span>by SO HOMELY</span>
            </div>
            <button
              aria-label={t("Close sidebar")}
              className="sidebar-toggle sidebar-toggle-inside"
              title={t("Close sidebar")}
              type="button"
              onClick={() => setSidebarOpen(false)}
            >
              <SidebarIcon />
            </button>
          </div>

          <WorkspaceNavigation view={view} />

          <div className="sidebar-footer">
            <div className="collector-status" data-state={collectorState}>
              <span className="collector-dot" aria-hidden="true" />
              <div>
                <strong>
                  {t(collectorState === "connected" ? "Collector connected" : collectorState === "checking" ? "Checking collector" : "Manual fallback")}
                </strong>
                <span>
                  {collectorState === "connected" && collectorLastSync
                    ? t("Local sync {time}",{time:formatUpdatedAt(collectorLastSync,locale==="en"?undefined:locale)})
                    : t("127.0.0.1 only")}
                </span>
              </div>
            </div>
          </div>
        </aside>
        ) : (
          <button
            aria-label={t("Open sidebar")}
            className="sidebar-toggle sidebar-toggle-floating"
            title={t("Open sidebar")}
            type="button"
            onClick={() => setSidebarOpen(true)}
          >
            <SidebarIcon />
          </button>
        )}

        <main className="workspace" data-view={view} aria-labelledby="workspace-heading">
          <section className="page-header">
            <div>
              <span className="page-kicker">{t("QuotaOps workspace")}</span>
              <h1 id="workspace-heading" ref={pageHeadingRef} tabIndex={-1}>{t(workspaceViewInfo(view).label)}</h1>
              <p>{t(workspaceViewInfo(view).description)}</p>
            </div>

            {view === "overview" || view === "accounts" ? <div className="header-actions">
              {view === "accounts" ? <button
                className="secondary-button"
                type="button"
                onClick={() => void startVoiceCommand()}
                aria-pressed={listening}
              >
                <MicIcon />
                {t(listening ? "Listening…" : "Voice input")}
              </button> : null}
              <button className="primary-button add-account-button" type="button" onClick={() => setAddOpen(true)}>
                <PlusIcon />
                {t("Add account")}
              </button>
            </div> : null}
          </section>

          {view === "overview" ? <>
          <section className="metrics" aria-label={t("Capacity summary")}>
            <div className="metric">
              <span>{t("Available now")}</span>
              <strong>{localizedNumber(overviewCapacity.counts.available,locale)}<small> / {localizedNumber(overviewCapacity.total,locale)}</small></strong>
            </div>
            <div className="metric">
              <span>{t("Low capacity")}</span>
              <strong>{localizedNumber(overviewCapacity.counts.low,locale)}</strong>
            </div>
            <div className="metric">
              <span>{t("At limit")}</span>
              <strong>{localizedNumber(overviewCapacity.counts.limited,locale)}</strong>
            </div>
            <div className="metric metric-highlight">
              <span>{t("Recommended")}</span>
              <strong>{recommended?.label ?? "—"}</strong>
            </div>
          </section>

          {overviewCapacity.counts.attention > 0 ? <p className="overview-attention">{locale==="en" ? `${overviewCapacity.counts.attention} account${overviewCapacity.counts.attention === 1 ? "" : "s"} need current readings or setup. Not counted as available.` : t("Accounts needing current readings or setup: {count}. Not counted as available.",{count:overviewCapacity.counts.attention})} <a className="workspace-link" href="#accounts">{t("Review accounts")}</a></p> : null}
          <section className="overview-grid" aria-label={t("Workspace highlights")}>
            <article className="workspace-summary-card">
              <div className="overview-card-heading"><h2>{t("Smart Account Advisor")}</h2><span className="overview-meta">{t(TASKS[advisorTask].label)}</span></div>
              <p>{t("{provider} · {reserve}% reserve per window",{provider:providerLabel(selectedProvider),reserve:TASKS[advisorTask].reserve})}</p>
              <div className="advisor-status" role="status" aria-label={advisor.recommended ? t("Recommended account: {account}; tightest remaining quota: {percent}%",{account:advisor.recommended.account.label,percent:advisor.recommended.remaining.toFixed(1)}) : t("No reliable recommendation")}>
                <strong>{recommended ? recommended.label : t("No reliable recommendation")}</strong>
                <span>{advisor.recommended ? t(advisor.recommended.reason) : t("Refresh quota readings or choose a less demanding task.")}</span>
                {advisor.recommended ? <span>{t("Tightest remaining quota: {percent}%.",{percent:advisor.recommended.remaining.toFixed(1)})}</span> : null}
              </div>
              <a className="workspace-link" href="#advisor">{t("Open Smart Advisor")}</a>
            </article>
            <OverviewTokens tokens={overviewTokens} />
            <OverviewCapacity capacity={overviewCapacity} nowMs={nowMs} />
          </section>
          </> : null}

          {view === "advisor" ? <section className="tips-panel advisor-panel" aria-label={t("Smart Account Advisor")}>
            <div className="tips-heading">
              <span className="page-kicker">{t("Recommendation")}</span>
              <h2>{t("Smart Account Advisor")}</h2>
            </div>
            <div className="advisor-controls">
                <label>{t("Provider")}{" "}
                  <select value={selectedProvider} onChange={event => setAdvisorProvider(event.target.value as Provider)}>
                    <option value="claude">Claude</option>
                    <option value="openai">OpenAI</option>
                    <option value="google">Google / Antigravity</option>
                  </select>
                </label>
                <label>{t("Task")}{" "}
                  <select value={advisorTask} onChange={event => setAdvisorTask(event.target.value as AdvisorTask)}>
                    {Object.entries(TASKS).map(([key, profile]) => <option key={key} value={key}>{t(profile.label)}</option>)}
                  </select>
                </label>
              </div>
              <div className="advisor-status" role="status" aria-label={advisor.recommended ? t("Recommended account: {account}; tightest remaining quota: {percent}%",{account:advisor.recommended.account.label,percent:advisor.recommended.remaining.toFixed(1)}) : t("No reliable recommendation")}>
                <strong>{recommended ? recommended.label : t("No reliable recommendation")}</strong>
                <span>{advisor.recommended ? t(advisor.recommended.reason) : t("Refresh quota readings or choose a less demanding task.")}</span>
                {advisor.recommended ? <span>
                  {t("Tightest remaining quota: {percent}%.",{percent:advisor.recommended.remaining.toFixed(1)})}
                  {advisor.recommended.trendKnown || advisor.recommended.trendPartial ? " "+t("Trend-adjusted headroom")+(advisor.recommended.trendPartial?" "+t("(partial history)"):"")+": "+advisor.recommended.projectedRemaining.toFixed(1)+"%." : " "+t("Forecast unavailable.")}
                </span> : null}
                <span>{t("Task reserve: {percent}% in every window. Estimates are not guarantees.",{percent:TASKS[advisorTask].reserve})}</span>
                {advisor.retained ? <span>{t("Previous recommendation retained within the stability margin.")}</span> : null}
              </div>
              <div className="tips-list advisor-results">
              {advisor.upcomingReset ? <div className="tip-item advisor-result">
                <strong>{t("{account} — check after reset",{account:advisor.upcomingReset.account.label})}</strong>
                <span>{localizedCountdown(advisor.upcomingReset.resetAt,nowMs,locale)}. {t("Refresh before relying on new capacity.")}</span>
              </div> : null}
              {advisor.candidates.map(candidate => <div className="tip-item advisor-result" key={candidate.account.id}>
                <strong>{candidate.account.label} · {t(candidate.fit ? "Eligible" : "Low headroom")}</strong>
                <span>{t("{percent}% tightest remaining · score {score} · {reason}",{percent:candidate.remaining.toFixed(1),score:candidate.score.toFixed(1),reason:t(candidate.reason)})}</span>
              </div>)}
              {advisor.excluded.map(item => <div className="tip-item advisor-result" key={item.account.id}>
                <strong>{item.account.label} · {t("Not recommended")}</strong><span>{t(item.reason)}</span>
              </div>)}
            </div>
          </section> : null}

          {view === "analytics" ? <TokenAnalyticsPanel
            analytics={tokenAnalytics}
            status={tokenStatus}
            range={tokenRange}
            nowMs={nowMs}
            onRangeChange={setTokenRange}
            collectorState={collectorState}
            canSwitch={canSwitchTokens}
            switching={tokenSwitching}
            onSwitch={(enabled) => void switchTokenAnalytics(enabled)}
          /> : null}

          {collectorIssues.length > 0 ? (
            <div className="notice" role="status">
              <strong>{t("Collector needs attention.")}</strong>
              <span>{collectorIssues[0]?.label}: {t(COLLECTOR_ISSUE_LABELS[collectorIssues[0]?.status ?? ""] ?? "Collector data unavailable")}{collectorIssues[0]?.message ? ". " + translateDiagnostic(collectorIssues[0].message,locale) : ""}</span>
            </div>
          ) : null}

          {summary.refresh > 0 || summary.setup > 0 ? (
            <div className="notice" role="status">
              <strong>
                {summary.refresh > 0
                  ? (locale==="en"?`${summary.refresh} account${summary.refresh===1?"":"s"} need updated usage.`:t("Accounts needing updated usage: {count}.",{count:summary.refresh}))
                  : (locale==="en"?`${summary.setup} account${summary.setup===1?"":"s"} need setup.`:t("Accounts needing setup: {count}.",{count:summary.setup}))}
              </strong>
              <span>
                {summary.refresh > 0
                  ? t("A known reset time has passed. Enter the current quota snapshot.")
                  : t("Add the missing reset times to make recommendations reliable.")}
              </span>
            </div>
          ) : null}

          {view === "usage" ? <section className="tips-panel" aria-label={t("Quota tips")}>
            <div className="tips-heading">
              <span className="page-kicker">{t("Tips")}</span>
              <h2>{t("What needs attention")}</h2>
            </div>
            <div className="tips-list">
              {accounts.length === 0 ? (
                <div className="tip-item">{t("Add your first account to start getting capacity tips.")}</div>
              ) : (
                <>
                  {accounts
                    .filter((account) => {
                      const status = getAccountStatus(account, nowMs);
                      return status === "limited" || status === "exhausted";
                    })
                    .slice(0, 2)
                    .map((account) => {
                      const blocked = account.windows.find(
                        (window) => clampPercent(window.usedPercent) >= 100,
                      );
                      return (
                        <div className="tip-item" key={`limited-${account.id}`}>
                          <strong>{account.label}</strong>
                          <span>
                            {blocked
                              ? t("{window} quota is maxed. {time} remaining.",{window:localizedWindowLabel(blocked.label,locale),time:localizedCountdown(blocked.resetAt,nowMs,locale)})
                              : t("One or more quota windows are at their limit.")}
                          </span>
                        </div>
                      );
                    })}
                  {accounts
                    .filter((account) => getAccountStatus(account, nowMs) === "refresh_required")
                    .slice(0, 2)
                    .map((account) => (
                      <div className="tip-item" key={`refresh-${account.id}`}>
                        <strong>{account.label}</strong>
                        <span>{t("A known reset was reached. Update the current usage before relying on this account.")}</span>
                      </div>
                    ))}
                  {accounts
                    .filter((account) => getAccountStatus(account, nowMs) === "needs_setup")
                    .slice(0, 2)
                    .map((account) => (
                      <div className="tip-item" key={`setup-${account.id}`}>
                        <strong>{account.label}</strong>
                        <span>{t("Some reset times are missing. Complete setup for accurate status and recommendations.")}</span>
                      </div>
                    ))}
                  {recommended ? (
                    <div className="tip-item">
                      <strong>{recommended.label}</strong>
                      <span>{t(advisor.recommended?.reason ?? "Recommended for the selected task.")}</span>
                    </div>
                  ) : null}
                </>
              )}
            </div>
          </section> : null}

          {view === "accounts" || view === "usage" ? <section className="accounts-section">
            <div className="section-heading">
              <div>
                <span className="page-kicker">{t("Accounts")}</span>
                <h2>{t(view === "usage" ? "Quota windows" : "AI accounts")}</h2>
              </div>
              <span>{locale==="en"?`${accounts.length+statusOnlyStates.length} account${accounts.length+statusOnlyStates.length===1?"":"s"}`:t("Accounts: {count}",{count:accounts.length+statusOnlyStates.length})}</span>
            </div>

            {accounts.length === 0 && statusOnlyStates.length === 0 ? (
              <div className="empty-state">
                <div className="empty-icon"><AccountsIcon /></div>
                <h3>{t("Add your first account")}</h3>
                <p>
                  {t("Start with one Claude Team account and enter the usage and reset times shown in Claude. Everything stays in this browser.")}
                </p>
                <button className="primary-button" type="button" onClick={() => setAddOpen(true)}>
                  <PlusIcon />
                  {t("Add account")}
                </button>
              </div>
            ) : (
              <div className="account-grid">
                {accounts.map((account) => (
                  <AccountCard
                    key={account.id}
                    account={account}
                    readOnly={view === "usage"}
                    nowMs={nowMs}
                    recommended={recommended?.id === account.id}
                    onChange={updateAccount}
                    onDelete={() => removeAccount(account)}
                    collectorState={account.source === "collector"
                      ? collectorStates.find((state) => state.id === account.id)
                      : undefined}
                  />
                ))}
                {statusOnlyStates.map((state) => (
                  <CollectorStatusCard key={`collector-${state.id}`} state={state} />
                ))}
              </div>
            )}
          </section> : null}

          {view === "forecasts" ? <section className="tips-panel" aria-label={t("Quota forecasts")}>
            <div className="tips-heading"><span className="page-kicker">{t("Current model")}</span><h2>{t("Trend-adjusted headroom")}</h2></div>
            <p className="workspace-description">{t("Forecasts use the existing Smart Advisor's recent observations for {provider} and the {task} horizon ({minutes} minutes). Time-to-exhaustion ETA is not implemented yet. Estimates are not guarantees.",{provider:providerLabel(selectedProvider),task:locale==="en"?TASKS[advisorTask].label.toLowerCase():t(TASKS[advisorTask].label),minutes:TASKS[advisorTask].hours*60})}</p>
            <a className="workspace-link" href="#advisor">{t("Change provider or task in Smart Advisor")}</a>
            <div className="tips-list">
              {advisor.candidates.length === 0 ? <div className="tip-item">{t("No eligible readings for this provider.")}</div> : null}
              {advisor.candidates.map(candidate => <div className="tip-item" key={candidate.account.id}>
                <strong>{candidate.account.label}</strong>
                <span>{candidate.trendKnown || candidate.trendPartial
                  ? t("{percent}% projected tightest headroom",{percent:candidate.projectedRemaining.toFixed(1)}) + (candidate.trendPartial ? " "+t("(partial history)") : "")
                  : t("Insufficient recent observations — forecast unavailable.")}</span>
              </div>)}
              {advisor.excluded.map(item => <div className="tip-item" key={item.account.id}><strong>{item.account.label}</strong><span>{t("Not forecast: {reason}",{reason:t(item.reason)})}</span></div>)}
            </div>
          </section> : null}

          {view === "settings" ? <div className="workspace-settings">
            <LanguageSettings />
            <section className="workspace-summary-card" aria-label={t("Appearance")}>
              <h2>{t("Appearance")}</h2>
              <p>{t("Choose the light or dark interface. Your preference stays on this device.")}</p>
              <button className="secondary-button" type="button"
                onClick={() => setTheme(current => current === "light" ? "dark" : "light")}
                aria-label={t(theme === "light" ? "Dark mode" : "Light mode")}>
                {theme === "light" ? <MoonIcon /> : <SunIcon />}
                {t(theme === "light" ? "Dark mode" : "Light mode")}
              </button>
            </section>
            <section className="workspace-summary-card" aria-label={t("Notifications")}>
              <h2>{t("Notifications")}</h2>
              <p>{t("Receive reminders when a known quota reset becomes due.")}</p>
              <button className="secondary-button" type="button" onClick={toggleNotifications}
                aria-label={t(notificationsEnabled ? "Notifications on" : "Enable notifications")} aria-pressed={notificationsEnabled}>
                <BellIcon />{t(notificationsEnabled ? "Notifications on" : "Enable notifications")}
              </button>
            </section>
            <section className="workspace-summary-card" aria-label={t("Privacy and data")}>
              <h2>{t("Privacy & data")}</h2>
              <p>{t("Token history collection remains opt-in. Manage it through the existing consent controls; no data leaves this PC through workspace navigation.")}</p>
              <a className="workspace-link" href="#analytics">{t("Manage Token Analytics")}</a>
            </section>
          </div> : null}

          {view === "help" ? <div className="workspace-settings">
            <section className="workspace-summary-card" aria-label={t("Keyboard shortcuts")}>
              <h2>{t("Keyboard shortcuts")}</h2>
              <div className="shortcut-list">
                <div><span>{t("Add account")}</span><kbd>N</kbd></div>
                <div><span>{t("Toggle theme")}</span><kbd>T</kbd></div>
                <div><span>{t("Open shortcuts")}</span><kbd>?</kbd></div>
              </div>
              <button className="secondary-button" type="button" onClick={() => setShortcutHelpOpen(true)}>
                <KeyboardIcon /> {t("Open shortcuts")}
              </button>
            </section>
            <section className="workspace-summary-card" aria-label={t("Collector status")}>
              <h2>{t("Local collector")}</h2>
              <p>{t(collectorState === "connected" ? "Collector connected." : collectorState === "checking" ? "Checking collector." : "Collector unavailable — manual fallback.")} {collectorLastSync ? t("Last local sync: {time}",{time:formatUpdatedAt(collectorLastSync,locale==="en"?undefined:locale)}) : ""}</p>
              <p>{t("In the desktop app use the QuotaOps tray menu to refresh, pause monitoring, or complete provider sign-in when required.")}</p>
              <a className="workspace-link" href="#accounts">{t("View accounts")}</a>
            </section>
          </div> : null}

          <footer className="privacy-note">
            <strong>{t("Local-first.")}</strong>
            <span>
              {t("Manual data stays in this browser. Auto-sync uses a collector bound only to 127.0.0.1 on this PC; provider browser profiles remain local.")}
            </span>
          </footer>
        </main>
      </div>

      <AddAccountDialog
        open={addOpen}
        onClose={() => setAddOpen(false)}
        onAdd={(account) => {
          setAccounts((current) => [...current, account]);
          window.location.hash = "accounts";
        }}
      />

      {shortcutHelpOpen ? (
        <div className="modal-backdrop" role="presentation" onMouseDown={() => setShortcutHelpOpen(false)}>
          <div className="modal-card shortcut-card" role="dialog" aria-modal="true" onMouseDown={(event) => event.stopPropagation()}>
            <div className="modal-heading">
              <div>
                <span className="page-kicker">{t("Productivity")}</span>
                <h2>{t("Keyboard shortcuts")}</h2>
              </div>
              <button className="icon-button" type="button" onClick={() => setShortcutHelpOpen(false)} aria-label={t("Close")}>×</button>
            </div>
            <div className="shortcut-list">
              <div><span>{t("Add account")}</span><kbd>N</kbd></div>
              <div><span>{t("Toggle theme")}</span><kbd>T</kbd></div>
              <div><span>{t("Open shortcuts")}</span><kbd>?</kbd></div>
            </div>
          </div>
        </div>
      ) : null}

      <div className="toast-stack" aria-live="polite">
        {toasts.map((toast) => (
          <button
            className="toast"
            key={toast.id}
            type="button"
            onClick={() => setToasts((current) => current.filter((item) => item.id !== toast.id))}
          >
            {toast.message}
          </button>
        ))}
      </div>
    </>
  );
}
