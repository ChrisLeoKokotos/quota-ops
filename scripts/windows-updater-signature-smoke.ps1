# Windows CI only. Trusts the specific throwaway certificate only during this test.
# Never runs an installer, publishes an artifact, or reads production signing material.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'Run this smoke test only on the disposable Windows CI runner.'
}
$publisher = 'QuotaOps CI Signing Dry Run'
$cert = Get-Item -LiteralPath $env:QUOTAOPS_DRY_RUN_CERT_PATH
$actualPublisher = $cert.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
if ($actualPublisher -cne $publisher -or
    $cert.Thumbprint -cne $env:QUOTAOPS_EXPECTED_SIGNER_THUMBPRINT) {
  throw 'Unexpected certificate; refusing to alter the test trust store.'
}
$version = (Get-Content 'desktop/electron-ipc/package.json' -Raw | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Unexpected build version.' }
$signed = (Resolve-Path "release/windows/QuotaOps-Setup-$version-x64.exe").Path
$work = Join-Path $env:RUNNER_TEMP ("quotaops-update-signature-" + [Guid]::NewGuid().ToString('N'))
$addedTrust = $false
New-Item -ItemType Directory -Path $work | Out-Null
try {
  $rootPath = "Cert:\LocalMachine\Root\$($cert.Thumbprint)"
  if (Test-Path -LiteralPath $rootPath) { throw 'Unexpected pre-existing test trust entry.' }
  $cer = Join-Path $work 'throwaway.cer'
  Export-Certificate -Cert $cert -FilePath $cer | Out-Null
  # The hosted VM is disposable and already elevated; the user store can show a trust prompt.
  $addedTrust = $true
  Import-Certificate -FilePath $cer -CertStoreLocation 'Cert:\LocalMachine\Root' | Out-Null

  $tampered = Join-Path $work 'tampered-installer.exe'
  Copy-Item -LiteralPath $signed -Destination $tampered
  $file = [System.IO.File]::Open($tampered, 'Open', 'ReadWrite', 'None')
  try {
    if ($file.Length -le 4096) { throw 'Signed fixture is unexpectedly small.' }
    $file.Position = 4096
    $byte = $file.ReadByte()
    $file.Position = 4096
    $file.WriteByte([byte]($byte -bxor 1))
  } finally { $file.Dispose() }
  $native = Get-AuthenticodeSignature -LiteralPath $signed
  $nativeName = if ($native.SignerCertificate) {
    $native.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
  } else { '' }
  if ($native.Status -ne 'Valid' -or $nativeName -cne $publisher) {
    throw "Windows fixture did not establish the expected signature (status: $($native.Status); signer matches: $($nativeName -ceq $publisher))."
  }
  $env:QO_SMOKE_SIGNED = $signed
  $env:QO_SMOKE_TAMPERED = $tampered
  $env:QO_SMOKE_PUBLISHER = $publisher
  @'
const assert = require("node:assert/strict");
const { createWindowsUpdateVerifier } = require("./desktop/electron-ipc/update-manager.js");
(async () => {
  const { execFile } = require("node:child_process");
  const valid = createWindowsUpdateVerifier(process.env.QO_SMOKE_PUBLISHER, {
    exec: (program, args, options, cb) => execFile(program, args, options, (err, stdout, stderr) => {
      if (err || stdout.trim() !== "QUOTAOPS_SIGNATURE_OK") {
        console.log("Verifier diagnostic: " + JSON.stringify({
          code: err?.code ?? 0, signal: err?.signal ?? null,
          stdoutBytes: Buffer.byteLength(stdout), stderrBytes: Buffer.byteLength(stderr),
          standardHostStream: stderr.startsWith("#< CLIXML"),
          osResult: stdout.match(/QUOTAOPS_SIGNATURE_(?:OS_ERROR [A-Za-z0-9.,_:-]+|STATUS \d+)/)?.[0] ?? null,
          hostErrorId: stderr.replaceAll("_x000D_", "\n").replaceAll("_x000A_", "\n")
            .match(/FullyQualifiedErrorId\s*:\s*([A-Za-z0-9.,_:-]+)/)?.[1] ?? null,
        }));
      }
      cb(err, stdout, stderr);
    }),
  });
  const wrongPublisher = createWindowsUpdateVerifier("Different CI publisher");
  assert.equal(await valid(process.env.QO_SMOKE_SIGNED), true, "trusted test publisher");
  assert.equal(await wrongPublisher(process.env.QO_SMOKE_SIGNED), false, "wrong publisher");
  assert.equal(await valid(process.env.QO_SMOKE_TAMPERED), false, "tampered installer");
  console.log("Windows signature smoke: trusted accepted, wrong signer and tampering rejected");
})().catch(err => { console.error(err); process.exitCode = 1; });
'@ | node -
  if ($LASTEXITCODE -ne 0) { throw 'Windows signature smoke failed.' }
} finally {
  if ($addedTrust) { Remove-Item -LiteralPath $rootPath -ErrorAction Stop }
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
