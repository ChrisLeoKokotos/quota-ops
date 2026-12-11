"""Build and rehearse unsigned test MSI packages on disposable hosted Windows only."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


FIXTURE = Path(__file__).resolve().parent
REPO = FIXTURE.parents[2]
FOOTPRINT = FIXTURE.parent / "tooling" / "footprint.py"
SINGLE_STATE_BUDGET = 2 * 1024
FULL_STATE_BUDGET = 256 * 1024
PRODUCTS = {
    "1.0.0": "{5A250C57-53D9-4646-B416-0CA70B08AB16}",
    "2.0.0": "{F0B472EA-02F4-4B6D-BE61-ED27D068BD2F}",
}
INSTALLED_FILES = {"quotaops-native.exe", "fixture-version.txt", "LICENSE", "NOTICE"}


def invoke(*args, expected=0, timeout=100):
    proc = subprocess.run([str(x) for x in args], timeout=timeout, check=False)
    if proc.returncode != expected:
        raise RuntimeError(f"{Path(args[0]).name}: expected exit {expected}, got {proc.returncode}")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_msi(wix, work, binary, version):
    marker = work / f"version-{version}.txt"
    marker.write_text(version, encoding="ascii")
    obj = work / f"fixture-{version}.wixobj"
    msi = work / f"fixture-{version}.msi"
    invoke(
        wix / "candle.exe", "-nologo", "-arch", "x64",
        f"-dProductId={PRODUCTS[version]}",
        f"-dPackageVersion={version}",
        f"-dAppFile={binary}",
        f"-dMarkerFile={marker}",
        f"-dLicenseFile={REPO / 'LICENSE'}",
        f"-dNoticeFile={REPO / 'NOTICE'}",
        "-out", obj, FIXTURE / "native-fixture.wxs",
    )
    invoke(wix / "light.exe", "-nologo", "-out", msi, obj)
    print(f"Unsigned synthetic {version} MSI bytes: {msi.stat().st_size}", flush=True)
    return msi


def measure(label, binary, *, installer=None, install=None, state=None):
    args = ["--binary", binary]
    for flag, path in (("--installer", installer), ("--installed-dir", install), ("--app-data-dir", state)):
        if path is not None:
            args.extend((flag, path))
    print(f"Native installer fixture footprint: {label}", flush=True)
    # Label each scope group in the same Actions summary as the byte counts.
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as file:
            print(f"\n## Fixture: {label}", file=file)
            if state is None:
                print("Local profile has not been created.", file=file)
            if install is None:
                print("No installed application directory remains.", file=file)
    invoke(sys.executable, FOOTPRINT, *args)


def fixture_row(index):
    first = index == 0
    return {
        "id": "test-install" if first else f"test-install-{index:03d}",
        "label": "Synthetic installer row" if first else f"Synthetic account {index:03d}",
        "provider": ("openai", "claude", "google")[index % 3],
        "plan": "Manual", "source": "manual", "updatedAt": "2027-01-02T12:00:00Z",
        "windows": [{
            "id": window, "label": label, "usedPercent": (21 + index + offset) % 101,
            "resetAt": reset,
        } for window, label, offset, reset in (
            ("weekly", "Weekly", 0, "2027-01-05T12:00:00Z"),
            ("five-hour", "5-hour", 9, "2027-01-02T15:00:00Z"),
        )],
    }


def check_install(install, binary, version):
    if {p.name for p in install.iterdir()} != INSTALLED_FILES:
        raise RuntimeError("Unexpected installed file set")
    if (install / "fixture-version.txt").read_text(encoding="ascii") != version:
        raise RuntimeError("Wrong installer version marker")
    if digest(install / "quotaops-native.exe") != digest(binary):
        raise RuntimeError("Installed binary differs from staged binary")


def main():
    if os.name != "nt" or os.getenv("RUNNER_ENVIRONMENT") != "github-hosted" or os.getenv("CI") != "true":
        raise RuntimeError("Disposable hosted Windows CI only")
    if len(sys.argv) != 2:
        raise RuntimeError("One path to the dedicated fixture executable is required")
    binary = Path(sys.argv[1]).resolve(strict=True)
    wix = Path(os.environ["ProgramFiles(x86)"]) / "WiX Toolset v3.14" / "bin"
    if not all((wix / name).is_file() for name in ("candle.exe", "light.exe")):
        raise RuntimeError("The hosted WiX 3.14 toolset is missing")
    runroot = Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
    work = runroot / "quotaops-native-msi-fixture"
    state_dir = work / "state"
    if Path(os.environ["QUOTAOPS_CI_INSTALL_TEST_STATE"]).resolve() != state_dir:
        raise RuntimeError("Unexpected state target")
    work.mkdir(exist_ok=False)
    install = Path(os.environ["LOCALAPPDATA"]) / "QuotaOpsNativeInstallerFixture"
    if install.exists():
        raise RuntimeError("Refusing to touch an existing installation")
    msi = Path(os.environ["SystemRoot"]) / "System32" / "msiexec.exe"
    v1, v2 = (build_msi(wix, work, binary, version) for version in PRODUCTS)
    invoke(msi, "/i", v1, "/qn", "/norestart")
    check_install(install, binary, "1.0.0")
    if state_dir.exists():
        raise RuntimeError("Installer unexpectedly created a local profile")
    app = install / "quotaops-native.exe"
    measure("clean per-user install", app, installer=v1, install=install)
    source = work / "fixture.json"
    source.write_text(json.dumps([fixture_row(0)]), encoding="ascii")
    invoke(app, "--import-manual", source)
    state_path = state_dir / "state-v1.json"
    state = json.loads(state_path.read_bytes())
    if [a["id"] for a in state["accounts"]] != ["test-install"]:
        raise RuntimeError("Synthetic import did not persist")
    state["dark"] = False
    state_path.write_text(json.dumps(state), encoding="ascii")
    before = digest(state_path)
    if state_path.stat().st_size > SINGLE_STATE_BUDGET:
        raise RuntimeError("One-account fixture exceeded the compact-state budget")
    measure("one synthetic account", app, install=install, state=state_dir)

    invoke(msi, "/i", v2, "/qn", "/norestart")
    check_install(install, binary, "2.0.0")
    if digest(state_path) != before:
        raise RuntimeError("Upgrade changed existing state bytes")
    invoke(app, "--import-manual", source)
    if json.loads(state_path.read_bytes()) != state:
        raise RuntimeError("Upgraded app did not preserve the synthetic row and theme")
    after = digest(state_path)
    # A bad import must not replace good state.
    source.write_text("{", encoding="ascii")
    invoke(app, "--import-manual", source, expected=1)
    if digest(state_path) != after:
        raise RuntimeError("Invalid input changed the last good state")

    # A newer registered version refuses a downgrade and stays intact.
    invoke(msi, "/i", v1, "/qn", "/norestart", expected=1603)
    check_install(install, binary, "2.0.0")
    if digest(state_path) != after:
        raise RuntimeError("Downgrade refusal changed state")
    measure("after major upgrade with one account", app, installer=v2, install=install, state=state_dir)

    # Measure a fixed, deliberately synthetic 200-account profile. The existing
    # row must survive the duplicate input, and only the other 199 rows are new.
    source.write_text(json.dumps([fixture_row(i) for i in range(200)]), encoding="ascii")
    invoke(app, "--import-manual", source)
    full_state = json.loads(state_path.read_bytes())
    imported_ids = {row["id"] for row in full_state["accounts"]}
    if (len(full_state["accounts"]) != 200
            or imported_ids != {fixture_row(i)["id"] for i in range(200)}
            or full_state["dark"] is not False
            or full_state["accounts"][0] != state["accounts"][0]):
        raise RuntimeError("Full profile did not preserve the original account and theme")
    if state_path.stat().st_size > FULL_STATE_BUDGET:
        raise RuntimeError("200-account fixture exceeded the compact-state budget")
    after = digest(state_path)
    measure("200 synthetic accounts, two windows each", app, install=install, state=state_dir)
    invoke(msi, "/x", PRODUCTS["2.0.0"], "/qn", "/norestart")
    if install.exists() or digest(state_path) != after:
        raise RuntimeError("Uninstall failed to remove only the package files")
    measure("after uninstall, retained profile only", binary, state=state_dir)
    print("Fixture passed: clean install, CLI import, upgrade, bad-import protection, downgrade refusal, uninstall, state retention.", flush=True)


if __name__ == "__main__":
    main()
