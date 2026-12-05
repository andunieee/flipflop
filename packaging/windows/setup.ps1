# Build the release app and package it for Windows, in dist\: the installer (flipflop.iss, needs Inno Setup 6's iscc,
# in PATH or where its installer puts it) and the portable folder dist\flipflop (flipflop.exe), which the release zips.
# Usage: powershell -File packaging\windows\setup.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..\..")
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"$' | Select-Object -First 1).Matches[0].Groups[1].Value
cargo build --release --locked -p flipflop-app --bin flipflop-gui
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory

New-Item -ItemType Directory -Force -Path dist\flipflop | Out-Null
Copy-Item "$target\release\flipflop-gui.exe" dist\flipflop\flipflop.exe

$iscc = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $iscc /Q "/DVersion=$version" "/DApp=$(Resolve-Path dist\flipflop)" "/DOutput=$(Resolve-Path dist)" packaging\windows\flipflop.iss
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
