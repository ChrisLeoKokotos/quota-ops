# QuotaOps Native — Rust preview

A parallel native desktop executable. The dashboard renders with Rust/egui and OpenGL, with no Electron, WebView, Node runtime, localhost server, or bundled browser. This preview does not replace the existing desktop deliverable, modify its installation, or activate its updater.

## Build and run

Use Rust 1.92.0. On Windows, install the standard MSVC Rust prerequisites (Visual Studio C++ Build Tools and Windows SDK). Linux graphical execution needs a working desktop and OpenGL. From the repository root:

```sh
cargo +1.92.0 test --locked --manifest-path desktop/native-rust/Cargo.toml
cargo +1.92.0 run --release --locked --manifest-path desktop/native-rust/Cargo.toml
```

The preview covers manual Claude, OpenAI and Google quota accounts, quota windows, reset countdowns, the manual capacity recommendation, themes and local state. Press **Add account** to start. Reset input accepts an explicit timezone offset, for example `2027-01-03T18:00:00+02:00`. It does not poll provider services or open browser profiles.

## Existing data

Native state lives in its own per-user directory. It never writes to the Electron app's data or replaces its installer. To copy manual accounts, explicitly save the existing `quotaops:accounts:v2` JSON array to a local file, close the native app, then run:

```sh
cargo +1.92.0 run --release --locked --manifest-path desktop/native-rust/Cargo.toml -- --import-manual path/to/accounts.json
```

The import is all-or-nothing for accepted rows. It skips collector-backed and duplicate IDs, does not copy email addresses or browser data, and does not change the input file. Delete the temporary export when done if it contains personal metadata. Existing themes, notification acknowledgements and collector setup are not migrated. If the native state cannot be validated, the UI does not replace it.

## Verification and release gates

- `cargo fmt --check`, `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings` from this directory.
- `cargo run --locked -- --smoke` opens a native window using only a synthetic account, paints frames, and exits without loading or writing user state. Run on a graphical desktop (or Linux under Xvfb with software GL). This is a startup check, not an interactive or Windows packaging test.
- Before a desktop cutover, match the shipping Electron candidate on the same Windows machine: same synthetic accounts, monitor size, theme, release build and sampling interval. Compare cold-start-to-visible, idle process-tree working set/private memory and interval CPU (empty and populated), plus the interactive and collector-active workloads when they exist on both builds. Include child processes and the collector/browser workload. Do not equate binary size or inactive features with an improvement at parity.
- Remaining parity: native consent and isolated provider collection, local Token Analytics, full Smart Advisor and account workflows, notifications, tray/lifecycle, accessibility and display/locale parity, migration of supported preferences, and the signed Windows installer/update path. Validate real Windows install, upgrade, quit and uninstall before replacement. The Rust port does not authorize public distribution, old-app removal, or automatic updates.

## Disk footprint

CI builds a stripped release binary on Windows and Linux and records its logical file size. The binary budget is a regression guard for the **preview**, not a claim about a future full install. Do not satisfy the budget by dropping accessibility, locale coverage or product functionality.

Measure all four scopes separately when packaging exists:

```powershell
python tooling/footprint.py --binary target/release/quotaops-native.exe --installer path/to/setup.exe --installed-dir path/to/installed-app --app-data-dir path/to/native-app-data
```

The optional scopes are omitted when not passed, never reported as zero by assumption. Installer/download size, installed files, and application data (including caches) are different numbers; do not sum overlapping folders. Report executable and packaged size on the same platform and version, then app data immediately after a clean install and after the same representative workload. A future collector should reuse an existing supported system browser where feasible rather than bundling one, and its own profiles/caches must count toward local app data. Do not include source logs owned by other applications in the app-data figure. Measure disk use independently of RAM, CPU and startup latency.

Measured on Linux x86-64, Rust 1.92.0, same preview source and features (stripped release executables):

| Profile | Executable bytes |
| --- | ---: |
| `s`, thin LTO, default codegen units | 9,699,976 |
| `z`, thin LTO, one codegen unit | 8,586,696 |
| `z`, fat LTO, one codegen unit (selected) | 7,033,696 |

The selected Linux executable is 27.5% smaller than the original. Each produced identical state when importing the same synthetic 190-account fixture (60,018 bytes of state JSON). This is not a GUI performance benchmark or a Windows installer measurement. Preview binary ceilings are 9 MiB on Linux and 12 MiB on Windows; revisit with measured results once the installer and feature parity land.
