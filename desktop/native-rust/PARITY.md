# Electron-to-Rust cutover checklist

Reference: Windows Electron candidate PR #56 at `1f3e25d`. Do not replace it
merely because Rust builds or its executable is smaller. Mark a gate passed
only with a repeatable result against an identified commit and workload.

| Gate | Required before desktop replacement |
| --- | --- |
| Accounts and consent | Account add, edit and removal; verified active provider/account binding; explicit grant/revoke and no implicit login; safe manual migration without overwriting existing state. |
| Provider collection | Compare the supported Electron Claude, OpenAI and Google quota flows against fixtures and approved first-party test accounts, including expired authentication, refetch, rate limits and reset. Unknown data never becomes available capacity. |
| Analytics and Advisor | Reconcile token totals, account attribution and incremental data with fixtures; compare collector-backed recommendations and exclude stale or ambiguous readings. |
| Desktop UX and lifecycle | Exercise keyboard and screen-reader access, supported locales, tray, notifications, minimize/restore and Quit. Verify Quit leaves no collector or other child process. |
| Windows distribution | Test clean per-user install, launch, upgrade from a supported version, retained preferences and data, rollback/recovery and uninstall. Verify signatures and reject altered or unsigned candidates. Public delivery and in-app updates require trusted signing and explicit update confirmation. |
| Performance and disk | Same Windows machine, build mode, fixture, screen, and workloads. Include child processes. Measure startup, working set, private memory and CPU separately. Measure staged files, download, clean installed files and per-user data separately. |
| Release review | Passing checks, applicable independent review/Code Owner approval, dependency review and no known functional regressions. Do not remove the Electron fallback until the replacement and a recovery path are verified. |

The preview's synthetic GUI smoke only covers opening the Capacity, Token
Analytics and Advisor views and exiting; it does not close the desktop UX or
distribution gates. The staged payload comparison is a baseline without full
feature parity, not a cutover result.
