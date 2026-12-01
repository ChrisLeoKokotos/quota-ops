# Workspace navigation v1

Stacked on the Token Analytics accuracy follow-up (#59) to preserve its renderer and accounting changes. No collector, IPC, consent, updater, provider automation, or packaging source changes. The integration candidate remains untouched.

Overview is the compact entry point; Accounts retains existing account edits; Usage & Quotas provides read-only quota windows and collection states; Token Analytics retains the existing complete panel; Smart Advisor retains provider/task controls and results; Forecasts exposes only existing trend-adjusted headroom (not a time-to-exhaustion prediction); Settings groups appearance and notifications and links to the existing consent controls; Help lists shortcuts and local collector guidance.

Hash navigation is restricted to eight exact destinations. Back/forward and reload preserve the current view; unknown hashes fall back to Overview. Shared state and polling stay in one mounted dashboard controller. No new persistence is added. Only the selected detailed view is mounted. On narrow screens the grouped links become a labeled native select; the existing sidebar open/close state is retained.

Validation: run npm run typecheck, npm test, npm run build, node scripts/google-dashboard-e2e.mjs, node scripts/google-auto-dashboard-e2e.mjs, node scripts/responsive-dashboard-e2e.mjs, and the static export/Windows installer acceptance. Use isolated synthetic browser fixtures; stop any running app before tests needing the collector port. The responsive script checks all eight views at existing widths, both themes, and both sidebar states, and preserves delayed-consent regression coverage. Native installed testing is required for hash navigation and tray behavior. No public release or merge is implied.

## Executive Overview refinement

The Overview shows the selected Advisor provider/task and reserve, today's generated/output and total-processed tokens, a bounded preview of each account's most-used quota window (not a mean), and the next five known future reset windows in chronological order. Counts exclude readings that are stale, failed, incomplete, or past reset; missing values are never presented as zero or available. Current-readings checks reuse the Advisor's 35-minute automatic / 24-hour manual freshness thresholds. Token previews show local coverage, distinguish missing data from measured zero, use the exact local day, and respect existing consent invalidation. No new polling, persistence, provider access, or accounting behavior. The full detail pages remain unchanged. Unit tests cover summary semantics; responsive E2E retains all 608 combinations and verifies consent revocation across both Overview and Analytics.

## Poppins typography trial

The primary UI family is now locally bundled Poppins (400/500/600/700, original upstream TTF assets, SIL OFL 1.1). Source: https://github.com/google/fonts/tree/3be84ecb1cb6f259e6766badc72d86fcb28f5232/ofl/poppins. Original font blobs and license are retained. The existing system stack remains the fallback for unsupported glyphs, including Greek. No CDN, font download at runtime, dependency addition, or CSP change. The responsive E2E requires actual loading of all four faces before measurements. This is a visual trial, not a permanent product decision.
