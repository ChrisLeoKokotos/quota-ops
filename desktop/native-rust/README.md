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
