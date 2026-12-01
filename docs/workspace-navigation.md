# Workspace navigation v1

Stacked on the Token Analytics accuracy follow-up (#59) to preserve its renderer and accounting changes. No collector, IPC, consent, updater, provider automation, or packaging source changes. The integration candidate remains untouched.

Overview is the compact entry point; Accounts retains existing account edits; Usage & Quotas provides read-only quota windows and collection states; Token Analytics retains the existing complete panel; Smart Advisor retains provider/task controls and results; Forecasts exposes only existing trend-adjusted headroom (not a time-to-exhaustion prediction); Settings groups appearance and notifications and links to the existing consent controls; Help lists shortcuts and local collector guidance.

Hash navigation is restricted to eight exact destinations. Back/forward and reload preserve the current view; unknown hashes fall back to Overview. Shared state and polling stay in one mounted dashboard controller. No new persistence is added. Only the selected detailed view is mounted. On narrow screens the grouped links become a labeled native select; the existing sidebar open/close state is retained.

Validation: run npm run typecheck, npm test, npm run build, node scripts/google-dashboard-e2e.mjs, node scripts/google-auto-dashboard-e2e.mjs, node scripts/responsive-dashboard-e2e.mjs, and the static export/Windows installer acceptance. Use isolated synthetic browser fixtures; stop any running app before tests needing the collector port. The responsive script checks all eight views at existing widths, both themes, and both sidebar states, and preserves delayed-consent regression coverage. Native installed testing is required for hash navigation and tray behavior. No public release or merge is implied.
