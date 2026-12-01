# Localization — staged implementation

Baseline: navigation + Poppins + config retry, commit `261c004891185dcb89f9fef277249a34a7c2d873`.
Eight locales: en, el, de, fr, es, bg, tr, he. English remains default. No remote translation API, no new dependencies. Locale setting stays in localStorage. Hebrew changes HTML direction and logical layout. Greek/Bulgarian/Hebrew use OS font fallback (Poppins lacks those scripts). First catalog contains 152 keys with all seven translations and matching placeholders.

## Status: preview, NOT complete localization

Implemented: workspace navigation and descriptions, common labels across renderer, overview token/capacity/reset summaries, settings/language picker, help, shared privacy footer, selected dialog labels, locale-aware overview numbers/timestamps and reset countdowns. A visible preview notice explicitly warns about remaining English copy. Account/provider names, hashes, stored identifiers, protocol fields, data and brand names are not translated.

Remaining acceptance work before removing the preview notice:
- Inventory and translate every remaining account edit/creation field, validation, status/empty/error text, quota tip, advisor task/reason/forecast template, token analytics scope/coverage/consent/ledger explanation, notifications/toasts, aria labels and title attributes. Avoid concatenated English fragments; use complete templates, plural rules and locale-aware formatting. Keep real user data untranslated. Translate only known provider quota labels and status codes, not arbitrary provider messages or model names.
- Localize native Electron tray labels and state, update dialogs and notifications, consent details, refresh confirmations, sign-in and verification instructions, startup errors. One persisted, validated preference must be synchronized via narrow IPC (same trusted renderer sender checks), load before tray creation and work with the window closed. Never accept arbitrary locale paths. Preserve consent/verification semantics and native button order/defaults; use stable commands/IDs in native tests.
- Audit user-facing CLI help and diagnostics, installer language support and system dialogs. Stable machine-readable status/error codes and JSON remain invariant. Determine any OS-owned surfaces that cannot be translated.
- Complete keyboard/screen-reader, RTL bidi isolation for mixed IDs and dates, localized plural forms and font glyph checks, and native-speaker review (especially privacy/security/legal copy). Verify all eight views, dialogs, loading/error/empty states, light/dark, collapsed/expanded, widths 320–2560 for each locale. No silent missing-key fallback in the final supported locales.
- Full CI plus packaged Windows tests; ensure the candidate retains all prior security gates and does not mutate real provider state.

## Size measurement

Build the exact baseline and candidate using the same machine, Node/npm, Electron builder, architecture and flags, with the application stopped. Use the same unsigned installer pipeline. Record compressed installer bytes, unpacked distributable bytes, static renderer bytes, catalogs raw/gzip bytes; distinguish from runtime RAM and disk allocation. No screenshots of account data or logs with credentials in GitHub.

From the already-built baseline worktree, before changing commits, save a baseline outside the repo. The measurement script is new on the candidate: copy its text into a separate temporary path or invoke it with an absolute path from a separate candidate worktree while cwd is baseline. Run:
```powershell
node C:\Code\qo-wt-localization\scripts\measure-localization-size.mjs capture C:\Code\quotaops-size-baseline.json
```
Then build candidate in separate worktree and run:
```powershell
node scripts/measure-localization-size.mjs compare C:\Code\quotaops-size-baseline.json
```
The report uses only file sizes and Git commit; baseline capture refuses to overwrite an existing report. Check clean build artifacts and exact heads; measure before and after the full translation, not just this preview. Gzip catalog size is illustrative, not the NSIS compression result.
