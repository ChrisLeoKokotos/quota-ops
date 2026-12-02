import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { createRequire } from "node:module";
import { readFile } from "node:fs/promises";
import test from "node:test";

const require = createRequire(import.meta.url);
const { createUpdateManager, createWindowsUpdateVerifier, validateUpdateGate } =
  require("../desktop/electron-ipc/update-manager.js") as {
    validateUpdateGate: (data: Record<string, unknown>) => boolean;
    createWindowsUpdateVerifier: (expected: string, options: Record<string, unknown>) => (installerPath: string) => Promise<boolean>;
    createUpdateManager: (options: Record<string, unknown>) => {
      status(): { state: string; version: string | null };
      start(): void;
      stop(): void;
      check(): Promise<boolean>;
      download(): Promise<boolean>;
      install(): Promise<boolean>;
      launchInstaller(): boolean;
    };
  };

class FakeUpdater extends EventEmitter {
  autoDownload = true;
  autoInstallOnAppQuit = true;
  allowPrerelease = true;
  allowDowngrade = true;
  disableWebInstaller = false;
  checks = 0;
  downloads = 0;
  installs = 0;
  async checkForUpdates() { this.checks += 1; this.emit("checking-for-update"); }
  async downloadUpdate() { this.downloads += 1; this.emit("update-downloaded", { version: "0.2.0", downloadedFile: "C:\\Test\\QuotaOps.exe" }); }
  quitAndInstall() { this.installs += 1; }
}

const policy = { enabled: true, provider: "github", owner: "ChrisLeoKokotos",
  repo: "quota-ops", expectedPublisherName: "So Homely Software" };

function gate(overrides: Record<string, unknown> = {}) {
  return validateUpdateGate({
    isPackaged: true, platform: "win32", resourcesPath: "C:\\Test\\resources",
    policy,
    fileExists: () => true,
    readText: () => [
      "provider: github",
      "owner: ChrisLeoKokotos",
      "repo: quota-ops",
      "publisherName: So Homely Software",
    ].join("\n"),
    ...overrides,
  });
}

test("unsigned and non-Windows builds categorically refuse update access", () => {
  assert.equal(gate(), true);
  for (const override of [
    { isPackaged: false }, { platform: "linux" }, { policy: { ...policy, enabled: false } },
    { policy: { ...policy, expectedPublisherName: "" } },
    { policy: { ...policy, owner: "untrusted-owner" } },
    { fileExists: () => false },
    { readText: () => "provider: github\nowner: ChrisLeoKokotos\nrepo: quota-ops" },
    { readText: () => "provider: generic\nowner: ChrisLeoKokotos\nrepo: quota-ops\npublisherName: So Homely Software" },
    { readText: () => "provider: github\nowner: ChrisLeoKokotos\nrepo: quota-ops\npublisherName: Wrong Signer" },
    { readText: () => "provider: github\nprovider: github\nowner: ChrisLeoKokotos\nrepo: quota-ops\npublisherName: So Homely Software" },
  ]) assert.equal(gate(override), false);
});

test("validates the public release metadata and single signer emitted by electron-builder", () => {
  const built = [
    "provider: github",
    "owner: ChrisLeoKokotos",
    "repo: quota-ops",
    "releaseType: release",
    "updaterCacheDirName: quotaops-desktop-updater",
    "publisherName:",
    "  - So Homely Software",
  ].join("\n");
  assert.equal(gate({ readText: () => built }), true);
  assert.equal(gate({ readText: () => built.replace("  - So Homely Software", "  - Wrong Signer") }), false);
  assert.equal(gate({ readText: () => built + "\n  - Extra Signer" }), false);
  for (const extra of ["private: true", "releaseType: draft", "verifyUpdateCodeSignature: false", "host: other.example"]) {
    assert.equal(gate({ readText: () => built + "\n" + extra }), false);
  }
  assert.equal(gate({ readText: () => built.replace("releaseType: release", "releaseType: draft") }), false);
});

test("real installed unsigned policy is disabled in Git-tracked configuration", async () => {
  const config = JSON.parse(await readFile(new URL(
    "../desktop/electron-ipc/update-policy.json", import.meta.url), "utf8"));
  assert.equal(config.enabled, false);
  assert.equal(config.expectedPublisherName, "");
  const builder = JSON.parse(await readFile(new URL(
    "../desktop/electron-builder.json", import.meta.url), "utf8"));
  assert.equal(builder.publish, null);
  assert.ok(builder.files.includes("update-manager.js"));
  assert.ok(builder.files.includes("update-policy.json"));
  const release = JSON.parse(await readFile(new URL(
    "../desktop/electron-builder.release.json", import.meta.url), "utf8"));
  assert.deepEqual(release.publish, {
    provider: "github", owner: "ChrisLeoKokotos", repo: "quota-ops", releaseType: "release",
  });
  assert.equal(release.win.verifyUpdateCodeSignature, true);
});

test("checks are periodic but downloading and installation require human consent", async () => {
  const backend = new FakeUpdater();
  let confirm = false;
  let shutdownRequested = 0;
  let tick: (() => void) | null = null;
  const manager = createUpdateManager({
    updater: backend,
    askInstall: async () => confirm,
    verifyDownloadedFile: async () => true,
    requestQuitForInstall: () => { shutdownRequested += 1; },
    setIntervalFn: (fn: () => void) => { tick = fn; return { unref() {} }; },
    clearIntervalFn: () => { tick = null; },
  });
  manager.start();
  assert.equal(backend.autoDownload, false);
  assert.equal(backend.autoInstallOnAppQuit, false);
  assert.equal(backend.allowPrerelease, false);
  assert.equal(backend.allowDowngrade, false);
  assert.equal(backend.disableWebInstaller, true);
  assert.equal(backend.downloads, 0);
  backend.emit("update-available", { version: "0.2.0" });
  assert.deepEqual(manager.status(), { state: "available", version: "0.2.0" });
  assert.equal(await manager.download(), true);
  assert.equal(backend.downloads, 1);
  assert.equal(manager.status().state, "ready");
  assert.equal(await manager.install(), false, "dialog rejection must not install");
  assert.equal(backend.installs, 0);
  confirm = true;
  assert.equal(await manager.install(), true);
  assert.equal(shutdownRequested, 1);
  assert.equal(backend.installs, 0, "must drain collector before invoking installer");
  assert.equal(manager.launchInstaller(), true);
  assert.equal(backend.installs, 1);
  manager.stop();
  assert.equal(tick, null);
});

test("disabled manager refuses duplicate downloads and unauthorised installs", async () => {
  const backend = new FakeUpdater();
  const manager = createUpdateManager({ updater: backend });
  assert.equal(await manager.download(), false);
  assert.equal(await manager.install(), false);
  assert.equal(manager.launchInstaller(), false);
  backend.emit("update-available", { version: "0.2.0" });
  assert.equal(manager.status().state, "available");
  await manager.download();
  assert.equal(await manager.download(), false);
  assert.equal(await manager.install(), false);
  manager.stop();
  assert.equal(await manager.check(), false);
});

test("approving a cached update still requires a valid Windows signature", async () => {
  const backend = new FakeUpdater();
  let requests = 0;
  let verifications = 0;
  const manager = createUpdateManager({
    updater: backend,
    askInstall: async () => true,
    verifyDownloadedFile: async () => { verifications += 1; return false; },
    requestQuitForInstall: () => { requests += 1; },
  });
  backend.emit("update-available", { version: "0.2.0" });
  await manager.download();
  assert.equal(await manager.install(), false);
  assert.equal(verifications, 1);
  assert.equal(manager.status().state, "error");
  assert.equal(manager.launchInstaller(), false);
  assert.equal(requests, 0);
});

test("Windows signature check fails closed if the OS verifier cannot confirm the exact publisher", async () => {
  const installer = "C:\\Test\\QuotaOps.exe";
  for (const [error, stdout, stderr, expected] of [
    [null, "QUOTAOPS_SIGNATURE_OK", "", true],
    [new Error("wrong signer"), "", "", false],
    [new Error("unavailable"), "", "", false],
    [null, "unexpected stdout", "", false],
    [new Error("failed"), "QUOTAOPS_SIGNATURE_OK", "error", false],
    [null, "QUOTAOPS_SIGNATURE_OK", "host transport info", true],
  ] as const) {
    const verify = createWindowsUpdateVerifier("So Homely Software", {
      windowsRoot: "C:\\Windows",
      exec: (program: string, args: string[], options: {shell: boolean; env: Record<string, string>},
        callback: (err: Error | null, out: string, warnings: string) => void) => {
        assert.match(program, /System32.*powershell.exe$/);
        assert.equal(args.includes(installer), false);
        assert.equal(args.at(-2), "-EncodedCommand");
        const command = Buffer.from(args.at(-1) ?? "", "base64").toString("utf16le");
        assert.match(command, /Get-AuthenticodeSignature/);
        assert.match(command, /Microsoft\.PowerShell\.Security\.psd1/);
        assert.equal(Object.keys(options.env).some((key) => key.toLowerCase() === "psmodulepath"), false);
        assert.doesNotMatch(command, /QuotaOps\.exe/);
        assert.equal(options.shell, false);
        assert.equal(options.env.QUOTAOPS_UPDATE_SIGNATURE_PATH, installer);
        assert.equal(options.env.QUOTAOPS_EXPECTED_UPDATE_PUBLISHER, "So Homely Software");
        callback(error, stdout, stderr);
      },
    });
    assert.equal(await verify(installer), expected);
  }
  const verifyWithoutRoot = createWindowsUpdateVerifier("So Homely Software", { windowsRoot: "" });
  assert.equal(await verifyWithoutRoot(installer), false);
});

test("renderer IPC surface is unchanged; only main owns updater", async () => {
  const preload = await readFile(
    new URL("../desktop/electron-ipc/preload.js", import.meta.url), "utf8");
  const main = await readFile(
    new URL("../desktop/electron-ipc/main.js", import.meta.url), "utf8");
  assert.doesNotMatch(preload, /update|install|download/i);
  assert.match(main, /validateUpdateGate/);
  assert.match(main, /requestQuitForInstall/);
  assert.match(main, /app\.quit\(\)/);
  assert.match(main, /updateManager\?\.launchInstaller\(\)/);
  assert.doesNotMatch(main, /ipcMain\.handle\(["'].*update/i);
});
