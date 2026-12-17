# SPDX-License-Identifier: Apache-2.0
# Builds the portable ph package: dist\ph-<version>-windows-x64.zip (ph.exe, README,
# LICENSE, NOTICE) and prints its SHA-256 for the winget manifest. Publishes nothing.
# Usage: pwsh -File scripts/ph-paket.ps1 [-NoBuild]
param([switch]$NoBuild)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

if (-not $NoBuild) {
    & cargo build --release -p pointhand-ph --manifest-path (Join-Path $root 'Cargo.toml')
    if ($LASTEXITCODE) { throw "build failed" }
}
$exe = Join-Path $target 'release\ph.exe'
if (-not (Test-Path $exe)) { throw "no $exe; build first" }

$version = (& $exe version) -replace '^ph (\S+) .*$', '$1'
$name = "ph-$version-windows-x64"
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist $name
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe $stage
Copy-Item (Join-Path $root 'crates\pointhand-ph\README.md') (Join-Path $stage 'README.md')
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'NOTICE') $stage

$zip = Join-Path $dist "$name.zip"
Remove-Item $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item $stage -Recurse -Force

$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
$signed = (Get-AuthenticodeSignature $exe).Status
"package: $zip"
"size:    {0:N1} MB" -f ((Get-Item $zip).Length / 1MB)
"sha256:  $hash"
"signed:  $signed (unsigned builds trigger SmartScreen warnings)"
