"""Build and rehearse unsigned test MSI packages on disposable hosted Windows only."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


FIXTURE = Path(__file__).resolve().parent
REPO = FIXTURE.parents[2]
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
    app = install / "quotaops-native.exe"
    source = work / "fixture.json"
    source.write_text(json.dumps([{
        "id": "test-install", "label": "Synthetic installer row", "provider": "openai",
        "plan": "Manual", "source": "manual", "updatedAt": "2027-01-02T12:00:00Z",
        "windows": [{"id": "weekly", "label": "Weekly", "usedPercent": 21}],
    }]), encoding="ascii")
    invoke(app, "--import-manual", source)
    state_path = state_dir / "state-v1.json"
    state = json.loads(state_path.read_bytes())
    if [a["id"] for a in state["accounts"]] != ["test-install"]:
        raise RuntimeError("Synthetic import did not persist")
    state["dark"] = False
    state_path.write_text(json.dumps(state), encoding="ascii")
    before = digest(state_path)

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
    invoke(msi, "/x", PRODUCTS["2.0.0"], "/qn", "/norestart")
    if install.exists() or digest(state_path) != after:
        raise RuntimeError("Uninstall failed to remove only the package files")
    print("Fixture passed: clean install, CLI import, upgrade, bad-import protection, downgrade refusal, uninstall, state retention.", flush=True)


if __name__ == "__main__":
    main()
