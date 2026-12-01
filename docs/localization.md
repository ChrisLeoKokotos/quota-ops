# Localization — desktop candidate

Baseline: navigation + Poppins + config retry, commit `261c004891185dcb89f9fef277249a34a7c2d873`.
Eight locales: en, el, de, fr, es, bg, tr, he. English remains default. No remote translation API or new dependencies. Browser preference uses localStorage; desktop preference uses an allowlisted locale in Electron userData, through trusted-frame-only IPC. Native subsets are derived from the same authoritative catalogs in the atomic static export. Hebrew changes HTML direction and logical layout. Greek/Bulgarian/Hebrew use OS font fallback (Poppins lacks those scripts).

## Implemented

- Workspace, account details/edit/add/remove, quotas and status, advisor tasks/reasons, forecasts, token history/coverage/consent/ledger, settings, help, notifications, voice feedback and accessibility labels.
- Native tray menus, refresh and consent dialogs, update dialogs and notifications, monitoring errors and preference persistence. Original button ordering, default cancel behavior for token consent, collector state and status codes remain unchanged. No translation of user-entered names, IDs, secrets, machine fields or model names.
- Localized number/date/countdown formatting and Hebrew direction, known quota label suffixes, catalog parity, placeholder tests, native preference and IPC tests, responsive and locale modal coverage.

## Remaining verification / explicit boundaries

- Independent linguistic review in each language, especially long consent/security copy, and actual Windows native interaction tests for every locale (tray, restart, dialogs, cancellation and RTL/keyboard/screen reader). Browser tests and native helper tests are not proof of native visual correctness.
- The CLI remains developer-oriented English (command names, machine output and diagnostic messages are not translated); installer/OS-owned UI language selection is not changed. Voice command parser still accepts its existing syntax, not arbitrary speech in all eight locales. Arbitrary external/provider messages retain their original text and are identified as technical details. These are explicit remaining scope items for an all-surfaces localization claim, not silent fallback.
- Full hosted CI and local Windows acceptance on exact candidate; no merge or release authorization implied.

## Size measurement

Build the exact baseline and candidate using the same machine, Node/npm, Electron builder, architecture and flags, with the application stopped. Use the same unsigned installer pipeline. Record compressed installer bytes, unpacked distributable bytes, static renderer bytes, catalogs raw/gzip bytes; distinguish from runtime RAM and disk allocation. No screenshots of account data or logs with credentials in GitHub.

From the already-built baseline worktree, before changing commits, save a baseline outside the repo. Use the script in the separate localization worktree while cwd is baseline:
```powershell
node C:\Code\qo-wt-localization\scripts\measure-localization-size.mjs capture C:\Code\quotaops-size-baseline.json
```
Then build candidate in the separate worktree and run:
```powershell
node scripts/measure-localization-size.mjs compare C:\Code\quotaops-size-baseline.json
```
The report uses only file sizes and Git commit; baseline capture refuses to overwrite an existing report. Check clean build artifacts and exact heads. Gzip catalog size is illustrative, not the NSIS compression result.
