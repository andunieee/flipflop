# Build the release app and package it for Windows, in dist\: the installer (flipflop.iss, needs Inno Setup 6's iscc,
# in PATH or where its installer puts it) and the portable folder dist\flipflop (flipflop.exe), which the release zips.
# Usage: powershell -File packaging\windows\setup.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..\..")
# the last v* git tag, as packaging/version.sh
try { $tag = git describe --tags --match 'v[0-9]*' --abbrev=0 2>$null } catch { $tag = $null }
$version = if ($LASTEXITCODE -eq 0 -and $tag) { $tag.Trim().TrimStart('v') } else { "0.0.0" }
cargo build --release --locked -p flipflop-app --bin flipflop-gui
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory

New-Item -ItemType Directory -Force -Path dist\flipflop | Out-Null
Copy-Item "$target\release\flipflop-gui.exe" dist\flipflop\flipflop.exe

$iscc = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $iscc /Q "/DVersion=$version" "/DApp=$(Resolve-Path dist\flipflop)" "/DOutput=$(Resolve-Path dist)" packaging\windows\flipflop.iss
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
