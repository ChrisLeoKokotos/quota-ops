"use strict";

// Only the trusted Electron main process owns the updater. No renderer IPC,
// no provider token, no arbitrary URL and no webview controls are added here.
const { existsSync, readFileSync } = require("node:fs");
const { join, win32 } = require("node:path");
const { execFile } = require("node:child_process");

const POLL_MS = 12 * 60 * 60 * 1000;
const EXPECTED_OWNER = "ChrisLeoKokotos";
const EXPECTED_REPO = "quota-ops";
const VALID_VERSION = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

/**
 * This fail-closed gate cannot be enabled by an environment variable, UI,
 * unsigned test config, or remote release metadata. A subsequent *signed*
 * release must deliberately set an exact publisher in the version-controlled
 * policy and get an independent approval.
 *
 * electron-updater 6.x checks Windows Authenticode publisher when the trusted
 * app-update.yml has publisherName. SHA-512 alone is not a trust anchor.
 */
function validateUpdateGate({ isPackaged, platform, resourcesPath, policy,
  fileExists = existsSync, readText = (p) => readFileSync(p, "utf8") }) {
  if (!isPackaged || platform !== "win32" || !policy ||
      policy.enabled !== true ||
      policy.provider !== "github" || policy.owner !== EXPECTED_OWNER ||
      policy.repo !== EXPECTED_REPO ||
      typeof policy.expectedPublisherName !== "string" ||
      policy.expectedPublisherName.length < 3 ||
      !/^[A-Za-z0-9][A-Za-z0-9 &.,()_-]{2,127}$/.test(policy.expectedPublisherName) ||
      !resourcesPath) return false;

  const configPath = join(resourcesPath, "app-update.yml");
  if (!fileExists(configPath)) return false;
  let config;
  try { config = readText(configPath); } catch { return false; }
  if (typeof config !== "string" || config.length > 16_384) return false;
  // Use the same safe YAML parser as the pinned updater. The builder emits
  // publisherName as a list; exactly one approved signer is allowed.
  let metadata;
  try {
    const yaml = require("js-yaml");
    metadata = yaml.load(config, { schema: yaml.CORE_SCHEMA });
  } catch {
    return false;
  }
  if (!metadata || Object.getPrototypeOf(metadata) !== Object.prototype) return false;
  const allowedKeys = new Set([
    "provider", "owner", "repo", "releaseType", "updaterCacheDirName", "publisherName",
  ]);
  if (Object.keys(metadata).some((key) => !allowedKeys.has(key))) return false;
  if (Object.hasOwn(metadata, "releaseType") && metadata.releaseType !== "release") return false;
  if (Object.hasOwn(metadata, "updaterCacheDirName") &&
      (typeof metadata.updaterCacheDirName !== "string" ||
       !/^[A-Za-z0-9][A-Za-z0-9_-]{0,127}$/.test(metadata.updaterCacheDirName))) return false;
  const names = Array.isArray(metadata.publisherName)
    ? metadata.publisherName : [metadata.publisherName];
  return metadata.provider === "github" && metadata.owner === EXPECTED_OWNER &&
    metadata.repo === EXPECTED_REPO && names.length === 1 &&
    names[0] === policy.expectedPublisherName;
}

// Use a literal, trusted Windows verifier command. Pass the file as data,
// not command text, and fail closed on missing tooling or unreadable results.
const SIGNATURE_CHECK = [
  '$ErrorActionPreference = "Stop"',
  '$ProgressPreference = "SilentlyContinue"',
  'try {',
  '  $securityModule = Join-Path $PSHOME "Modules\\Microsoft.PowerShell.Security\\Microsoft.PowerShell.Security.psd1"',
  '  Import-Module -Name $securityModule -ErrorAction Stop',
  '  $sig = Microsoft.PowerShell.Security\\Get-AuthenticodeSignature -LiteralPath $env:QUOTAOPS_UPDATE_SIGNATURE_PATH -ErrorAction Stop',
  '} catch {',
  '  Write-Output ("QUOTAOPS_SIGNATURE_OS_ERROR " + $_.FullyQualifiedErrorId)',
  '  exit 11',
  '}',
  'if ($sig.Status -ne "Valid" -or $null -eq $sig.SignerCertificate) {',
  '  Write-Output ("QUOTAOPS_SIGNATURE_STATUS " + [int]$sig.Status)',
  '  exit 10',
  '}',
  'try { $publisher = $sig.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false) } catch { exit 13 }',
  'if ($publisher -cne $env:QUOTAOPS_EXPECTED_UPDATE_PUBLISHER) { exit 12 }',
  '[Console]::WriteLine("QUOTAOPS_SIGNATURE_OK")',
  'exit 0',
].join('\n');
const SIGNATURE_CHECK_ENCODED = Buffer.from(SIGNATURE_CHECK, 'utf16le').toString('base64');

function createWindowsUpdateVerifier(expectedPublisherName, {
  exec = execFile,
  windowsRoot = process.env.SystemRoot,
} = {}) {
  const localAbsolute = (p) => typeof p === "string" &&
    /^[A-Za-z]:[\\/]/.test(p) && !/[\x00-\x1f]/.test(p);
  return async (installerPath) => {
    if (!localAbsolute(windowsRoot) || !localAbsolute(installerPath) ||
        typeof expectedPublisherName !== "string" || !expectedPublisherName) return false;
    const powerShell = win32.join(windowsRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
    // A PowerShell 7 parent can pass incompatible module search roots to
    // Windows PowerShell 5.1. Use only its system module for signature checks.
    const windowsEnvironment = Object.fromEntries(Object.entries(process.env)
      .filter(([name]) => name.toLowerCase() !== "psmodulepath"));
    return new Promise((resolve) => {
      try {
        exec(powerShell, ["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand", SIGNATURE_CHECK_ENCODED], {
          shell: false,
          windowsHide: true,
          timeout: 20_000,
          maxBuffer: 8_192,
          encoding: "utf8",
          env: {
            ...windowsEnvironment,
            QUOTAOPS_UPDATE_SIGNATURE_PATH: installerPath,
            QUOTAOPS_EXPECTED_UPDATE_PUBLISHER: expectedPublisherName,
          },
        }, (error, stdout, stderr) => {
          // PowerShell may emit host transport messages on stderr. Only a
          // zero exit and our exact post-verification token are affirmative.
          resolve(!error && typeof stdout === "string" &&
            stdout.trim() === "QUOTAOPS_SIGNATURE_OK");
        });
      } catch {
        resolve(false);
      }
    });
  };
}

function createUpdateManager({ updater, onChange = () => {}, askInstall, verifyDownloadedFile,
  requestQuitForInstall, setIntervalFn = setInterval, clearIntervalFn = clearInterval }) {
  if (!updater || typeof updater.on !== "function" ||
      typeof updater.checkForUpdates !== "function" ||
      typeof updater.downloadUpdate !== "function" ||
      typeof updater.quitAndInstall !== "function") {
    throw new Error("Invalid desktop update backend");
  }

  let state = "idle";
  let version = null;
  let stopped = false;
  let timer = null;
  let checking = false;
  let downloading = false;
  let installing = false;
  let confirming = false;
  let readyFile = null;
  const emit = () => onChange({ state, version });

  // No installs on close, no prereleases, no downgrades, no implicit downloads.
  updater.autoDownload = false;
  updater.autoInstallOnAppQuit = false;
  updater.allowPrerelease = false;
  updater.allowDowngrade = false;
  updater.disableWebInstaller = true;

  const transition = (next, info = null) => {
    if (stopped || installing) return;
    if (info) {
      if (typeof info.version !== "string" || info.version.length > 64 ||
          !VALID_VERSION.test(info.version)) {
        state = "error";
        version = null;
        emit();
        return;
      }
      version = info.version;
    }
    state = next;
    emit();
  };

  updater.on("checking-for-update", () => transition("checking"));
  updater.on("update-available", (info) => transition("available", info));
  updater.on("update-not-available", () => transition("idle"));
  updater.on("download-progress", () => transition("downloading"));
  updater.on("update-downloaded", (info) => {
    if (stopped || installing) return;
    if (typeof info?.downloadedFile !== "string" || !info.downloadedFile) {
      readyFile = null;
      transition("error");
      return;
    }
    readyFile = info.downloadedFile;
    transition("ready", info);
  });
  updater.on("update-cancelled", () => transition("available"));
  // Do not expose raw exception messages: release URLs/headers may be private.
  updater.on("error", () => transition("error"));

  async function check() {
    if (stopped || installing || checking || downloading ||
        state === "ready") return false;
    checking = true;
    try {
      await updater.checkForUpdates();
      return true;
    } catch {
      transition("error");
      return false;
    } finally {
      checking = false;
    }
  }

  async function download() {
    if (stopped || installing || downloading || state !== "available") return false;
    downloading = true;
    transition("downloading");
    try {
      await updater.downloadUpdate();
      return true;
    } catch {
      transition("error");
      return false;
    } finally {
      downloading = false;
    }
  }

  async function install() {
    if (stopped || installing || confirming || state !== "ready" || !readyFile ||
        typeof askInstall !== "function" || typeof requestQuitForInstall !== "function" ||
        typeof verifyDownloadedFile !== "function") return false;
    const approvedFile = readyFile;
    const approvedVersion = version;
    const stillCurrent = () => !stopped && !installing && state === "ready" &&
      version === approvedVersion && readyFile === approvedFile;
    confirming = true;
    try {
      if (!await askInstall(approvedVersion) || !stillCurrent()) return false;
      // Recheck even cached files immediately before requesting the normal
      // shutdown. No approval or valid signature means no installer launch.
      if (await verifyDownloadedFile(approvedFile) !== true) {
        if (stillCurrent()) transition("error");
        return false;
      }
      if (!stillCurrent()) return false;
      installing = true;
      state = "installing";
      emit();
      requestQuitForInstall();
      return true;
    } catch {
      installing = false;
      if (!stopped && readyFile === approvedFile && version === approvedVersion) transition("error");
      return false;
    } finally {
      confirming = false;
    }
  }

  function launchInstaller() {
    if (!installing) return false;
    // Invoked only AFTER the normal collector shutdown path is complete.
    updater.quitAndInstall(false, true);
    return true;
  }

  function start() {
    if (stopped || timer !== null) return;
    timer = setIntervalFn(() => { void check(); }, POLL_MS);
    if (typeof timer?.unref === "function") timer.unref();
    void check();
  }

  function stop() {
    stopped = true;
    if (timer !== null) clearIntervalFn(timer);
    timer = null;
  }

  return {
    start, stop, check, download, install, launchInstaller,
    status: () => ({ state, version }),
  };
}

module.exports = { POLL_MS, createUpdateManager, createWindowsUpdateVerifier, validateUpdateGate };
