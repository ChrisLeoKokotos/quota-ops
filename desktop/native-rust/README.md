# QuotaOps Native — Rust preview

A parallel native desktop executable. The dashboard renders with Rust/egui and OpenGL, with no Electron, WebView, Node runtime, localhost server, or bundled browser. This preview does not replace the existing desktop deliverable, modify its installation, or activate its updater.

## Build and run

Use Rust 1.92.0. On Windows, install the standard MSVC Rust prerequisites (Visual Studio C++ Build Tools and Windows SDK). Linux graphical execution needs a working desktop and OpenGL. From the repository root:

```sh
cargo +1.92.0 test --locked --manifest-path desktop/native-rust/Cargo.toml
cargo +1.92.0 run --release --locked --manifest-path desktop/native-rust/Cargo.toml
```

The preview covers manual Claude, OpenAI and Google quota accounts, quota windows, reset countdowns, the manual capacity recommendation, local Token Analytics, the manual Smart Advisor, themes and local state. Press **Add account** to start. Reset input accepts an explicit timezone offset, for example `2027-01-03T18:00:00+02:00`. It does not poll provider services or open browser profiles.

The Capacity view shows a previously full window whose reset time has passed as **Refresh required** and labels its old percentage as a last reading. A due reset does not invent a fresh percentage. Another window with an unexpired full reading remains visibly at its limit. The Codex quota projection identifies canonical 5-hour/weekly windows by their exact duration, not response order; unsupported durations are not silently relabelled.

## Local Token Analytics and manual Smart Advisor

The **Token Analytics** tab does not scan automatically. A button explicitly starts a one-shot background read of either Claude Code's standard project JSONL logs or Codex's standard active and archived JSONL logs. The source files can contain prompts and responses; the preview keeps only the aggregate view (all time, today, 7 days, 30 days), with nothing persisted or transmitted. Canceling clears the current results; size, time and file-count limits or unreadable records are shown as partial. Claude duplicates are consolidated per message. Codex suppresses cumulative duplicates, archived copies and known fork replays; cached input is not added again. Per-account attribution, nonstandard log roots and incremental/cached scans are out of scope for this first port.

The **Smart Advisor** ranks manually confirmed, recent quota readings for a selected provider and task reserve. A due reset is a reason to refresh, not a promise of capacity. It explains exclusions and never infers a consumption forecast from manual or stale readings. Confirming a reading is explicit; editing only an account label does not refresh its reading time. Collector-backed trend history and recommendation retention remain separate parity work.

## Codex quota connector groundwork

A pure Rust projection validates synthetic replies for the official [Codex app-server quota read](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/v2/account.rs). It requires a matching request and independently established account ID, selects only an explicitly identified Codex bucket, and rejects incomplete or expired windows. Backend permission/spend signals remain separate from percentages; missing signals stay unknown. This is intentionally not wired to the UI: it does not launch Codex, call the network, read credentials, or persist the response. The in-memory, single-use consent gate now checks a fresh matching login, user and workspace before and after the read, and rejects connection/auth-generation changes, an expired approval, or a quota reply for another workspace. It uses the official [session schema](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/v2/account.rs) and discards names and emails. The gate is exercised by synthetic RPC fixtures only, not a live process or UI permission prompt. A production transport still needs opt-in, a verified first-party provider and active session/workspace binding, and bounded trusted process lifecycle on Windows. The [app-server documentation](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md#provider-spend-in-account-usage-reads) notes that the default quota call can instead go to a configured gateway; do not launch the connector in an unverified configuration or let it fall back to another provider. Matching an account ID in response JSON is not a substitute for checking the route before sending the request.

The hosted Windows GUI smoke uses [Mesa llvmpipe](https://github.com/pal1000/mesa-dist-win/releases/tag/25.3.6) because its runner does not offer a usable hardware OpenGL context. It checks the hashes of the pinned archive and the only two extracted DLLs, then runs the unmodified executable from a temporary directory. The renderer is not installed system-wide or included in the MSI, payload benchmark, or release binary. A passing smoke verifies the synthetic window lifecycle on software OpenGL; it does not verify physical Windows GPU compatibility or prove low resource use.

The synthetic Codex wire acceptance test drives the entire supported sequence (initialize, configuration and ChatGPT account checks, selected session, one-time confirmation, quota response, session recheck). It includes rejection of gateways, API-key mode, a declined action, a timeout and account changes. These are replayed replies, not a connection to a real Codex installation; Codex allowances from a ChatGPT session are not ChatGPT web-message limits. The live phase is disabled until executable provenance and first-party routing can be verified **before** startup, plus bounded OS process I/O, cancellation and graphical consent are tested.

## Existing data

Native state lives in its own per-user directory. It never writes to the Electron app's data or replaces its installer. To copy manual accounts, explicitly save the existing `quotaops:accounts:v2` JSON array to a local file, close the native app, then run:

```sh
cargo +1.92.0 run --release --locked --manifest-path desktop/native-rust/Cargo.toml -- --import-manual path/to/accounts.json
```

The import is all-or-nothing for accepted rows. It skips collector-backed and duplicate IDs, does not copy email addresses or browser data, and does not change the input file. Delete the temporary export when done if it contains personal metadata. Existing themes, notification acknowledgements and collector setup are not migrated. If the native state cannot be validated, the UI does not replace it.

## Verification and release gates

- `cargo fmt --check`, `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings` from this directory.
- `cargo run --locked -- --smoke` opens a native window using only a synthetic account, paints capacity, analytics and advisor views, and exits without loading or writing user state. Run on a graphical desktop (or Linux under Xvfb with software GL). It returns a failure if the window closes before cycling through the synthetic views. CI runs it on Linux/Xvfb and on a disposable Windows runner. This checks native startup and exit, not mouse/keyboard interaction, a Windows installation, or provider connections.
- Before a desktop cutover, match the shipping Electron candidate on the same Windows machine: same synthetic accounts, monitor size, theme, release build and sampling interval. Compare cold-start-to-visible, idle process-tree working set/private memory and interval CPU (empty and populated), plus the interactive and collector-active workloads when they exist on both builds. Include child processes and the collector/browser workload. Do not equate binary size or inactive features with an improvement at parity.
- Remaining parity: durable consent and isolated provider collection, full Token Analytics account attribution and incremental scanning, collector-backed Smart Advisor and account workflows, notifications, tray/lifecycle, accessibility and display/locale parity, migration of supported preferences, and the signed Windows installer/update path. Validate real Windows install, upgrade, quit and uninstall before replacement. The Rust port does not authorize public distribution, old-app removal, or automatic updates.

## Disk footprint

CI builds a stripped release binary on Windows and Linux and records its logical file size. The binary budget is a regression guard for the **preview**, not a claim about a future full install. Do not satisfy the budget by dropping accessibility, locale coverage or product functionality.

Measure all four scopes separately when packaging exists:

```powershell
python tooling/footprint.py --binary target/release/quotaops-native.exe --installer path/to/setup.exe --installed-dir path/to/installed-app --app-data-dir path/to/native-app-data
```

The optional scopes are omitted when not passed, never reported as zero by assumption. Installer/download size, installed files, and application data (including caches) are different numbers; do not sum overlapping folders. Report executable and packaged size on the same platform and version, then app data immediately after a clean install and after the same representative workload. A future collector should reuse an existing supported system browser where feasible rather than bundling one, and its own profiles/caches must count toward local app data. Do not include source logs owned by other applications in the app-data figure. Measure disk use independently of RAM, CPU and startup latency.

Measured on Linux x86-64, Rust 1.92.0, for the initial manual-capacity preview (same source and features across the three stripped release executables):

| Profile | Executable bytes |
| --- | ---: |
| `s`, thin LTO, default codegen units | 9,699,976 |
| `z`, thin LTO, one codegen unit | 8,586,696 |
| `z`, fat LTO, one codegen unit (selected) | 7,033,696 |

The selected Linux executable is 27.5% smaller than the original. Each produced identical state when importing the same synthetic 190-account fixture (60,018 bytes of state JSON). This is not a GUI performance benchmark or a Windows installer measurement. Preview binary ceilings are 9 MiB on Linux and 12 MiB on Windows; revisit with measured results once the installer and feature parity land.

### Windows payload baseline

`Native Windows payload baseline` builds and measures both candidates on the
same disposable Windows x64 runner. The Electron candidate is pinned to PR #56
at `1f3e25d`: the normal **unsigned test** packaging command produces
`win-unpacked` and an NSIS test installer. The native preview staging directory
contains the release executable and the repository LICENSE and NOTICE only.
Compare `staged_application_payload` to the same scope on the other build; the
executable is already included, not added a second time. No app is run or
installed, and the workflow does not upload binaries. The Electron test
installer is measured separately; the preview has no installer, and does not
yet include all the functionality of the Electron package. This is a staged
payload baseline, not a feature-parity size claim or a CPU/RAM benchmark.

### Windows installer fixture

The disposable `Native Windows installer fixture` job uses the runner's WiX 3
toolset to rehearse a separately named, unsigned per-user MSI. Its binary only
supports synthetic CLI import and smoke, with a compile-time temporary state
path. Two MSI versions use the same test app build and different package
identities; this tests Windows Installer replacement and state retention, not
migration between app schemas. It checks bad-import protection, downgrade
refusal, and precise uninstall. Nothing is signed, uploaded or distributable.
The graphical Windows smoke is a separate requirement; this fixture needs no
graphics driver.
