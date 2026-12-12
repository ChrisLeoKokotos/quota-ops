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
feature parity, not a cutover result. The disposable Windows MSI fixture
records logical bytes for the unsigned download, actual installed files, and
a separate local profile at one and 200 synthetic accounts. Retained profile
data after uninstall is shown separately. This does not measure Windows
Installer registry/cache overhead or allocation on disk. A separate CI-only
baseline samples the native process in an idle synthetic Capacity view on
hosted Windows with software rendering. This is not a hardware-accelerated
measurement, a like-for-like comparison with Electron, a provider workload,
or a measurement of every process that may exist in a future release.

## Account end-to-end acceptance

The manual account panel identifies itself as local-only, with no email
verification. In-process egui input tests exercise Add, invalid save, Edit,
Cancel, the removal confirmation, and real writes to an isolated profile.
These complement, but do not replace, OS-level keyboard/screen-reader or
provider sign-in tests.

Passing the simulated protocol is not evidence that a provider connection or
login actually works. Use deliberately authorized, isolated test accounts only
after the adapter has been reviewed and the route can be constrained before
starting the provider process.

| Scenario | Current coverage / remaining proof |
| --- | --- |
| Codex through a ChatGPT session | Synthetic session, one-time approval, first-party route checks, 5-hour/weekly attribution, account switch and invalid data covered. The test binary also exercises bounded stdio with a fake child (oversize, partial frames, EOF, timeout, cancellation and reaping). Still needs trusted production I/O, explicit UI and isolated live testing with the official installed version. |
| ChatGPT conversation/message quotas | Do not present Codex limits as ChatGPT conversation limits. Independently validate a supported read path or report these limits as unavailable. |
| Signed out, API-key mode, workspace/policy changes | Synthetic rejection, no quota request when not approved and no backend fallback. Confirm real no-credential/no-side-effect behavior and respectful reauthorization in the UI when available. |
| Claude and Google accounts | Manual quota state and synthetic core checks exist; provider-specific account binding, explicit consent and live collection remain open. |
| Tokens, Advisor, tray and accessibility | Synthetic token and Advisor computations and GUI startup are covered. In-process worker tests exercise clear/cancel, discard of a late result, prevention of overlapping scans, and nonblocking close. Real account attribution, incremental scans, tray/OS process lifecycle, keyboard and screen-reader journeys still require end-to-end results. |
| Windows install, upgrade, update and resources | The isolated unsigned MSI rehearsal is not a trusted release. Verify signed update, recovery, 1:1 functionality, RAM/CPU and install/data sizes before retiring Electron. |

### Adding a second managed Codex login

The offline contract follows [Codex account-session documentation](https://github.com/openai/codex/blob/24231465b3b2fe42b283303dbbe7d4765f8c9801/codex-rs/app-server/README.md#saved-accounts-and-workspace-switching-experimental),
the [account wire types](https://github.com/openai/codex/blob/24231465b3b2fe42b283303dbbe7d4765f8c9801/codex-rs/app-server-protocol/src/protocol/v2/account.rs),
and the [official loopback callback](https://github.com/openai/codex/blob/24231465b3b2fe42b283303dbbe7d4765f8c9801/codex-rs/login/src/server.rs).
It requires a verified existing managed login, advertised support and user
approval. A matched completion only permits a fresh list read: the original
user and workspace must stay active, and exactly one distinct inactive login
must appear. No app-server process or browser is opened by this code.

Before wiring the real flow, pin and vet the installed official server, prove
first-party routing and callback listener ownership before handing off any
URL, and prove that the correct login can be reviewed and canceled. Review
version and policy changes explicitly; older servers may lack this capability.
The first-login contract uses official `account/login/start` only from an
explicitly signed-out state and verifies a fresh first-party account/workspace
read after the correlated completion and one expected auth generation
change. Neither path is wired into the UI, starts a process, or grants quota
access. Both still need a real isolated end-to-end test. The app must not ask for provider emails, passwords,
verification codes, or tokens in its own form.

Windows CI also exercises the [IP Helper listener table](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable)
with a disposable IPv4 loopback listener. The helper can reject a wrong PID,
wildcard bind, duplicate endpoint or malformed snapshot. It does not fire a
callback or connect to anything. A point-in-time PID check does not prove
exclusive binding, executable provenance, ongoing ownership through the
browser callback, or isolated first-party egress. No live handoff uses it yet.
