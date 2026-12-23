<#
.SYNOPSIS
  Build the installer of Freefall for Windows x64.

.DESCRIPTION
  1. cargo builds the program, with the C runtime linked in and no path of
     this machine in it. Both are checked.
  2. WiX Toolset 5 (pinned) builds out\Freefall-<version>-x64.msi.

  It builds a file. It does not sign, upload or publish anything.

.EXAMPLE
  pwsh windows/packaging/build-msi.ps1
#>
param(
  [string] $WixVersion = "5.0.2"
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Here = $PSScriptRoot
$Root = (Resolve-Path -LiteralPath (Join-Path $Here "..\..")).Path
$Out = Join-Path $Here "out"
$Stage = Join-Path $Out "stage"
$Exe = Join-Path $Stage "bin\freefall.exe"
# What the program says too, when it is asked for its version.
$Manifest = [IO.File]::ReadAllText((Join-Path $Root "Cargo.toml"))
if ($Manifest -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"') { throw "no version in Cargo.toml" }
$Version = $Matches[1]
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }

if (Test-Path -LiteralPath $Stage) { Remove-Item -LiteralPath $Stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Exe) | Out-Null

Write-Host "1/2 the program"
# Panic locations name the checkout and the cargo registry, whose path holds
# the user's name: both are mapped to neutral names. A clean Windows has no
# Visual C++ runtime, so the C runtime is linked in (crt-static).
$CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
$PreviousRustFlags = $env:RUSTFLAGS
try {
  $env:RUSTFLAGS = "-C target-feature=+crt-static --remap-path-prefix=$Root=freefall --remap-path-prefix=$CargoHome=cargo"
  cargo build --locked --release --manifest-path (Join-Path $Root "Cargo.toml") -p freefall-windows --bin freefall-windows
  if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
  $env:RUSTFLAGS = $PreviousRustFlags
}
Copy-Item -LiteralPath (Join-Path $Target "release\freefall-windows.exe") -Destination $Exe

# A program names the DLLs it imports. A machine that builds has the runtime,
# so to start the program here would not tell.
$Runtime = @("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll")
if (Select-String -LiteralPath $Exe -SimpleMatch -Pattern $Runtime -List) {
  throw "the program needs a Visual C++ runtime DLL, which a clean Windows does not have"
}
$Paths = @($Root, $CargoHome) | ForEach-Object { $_; $_.Replace('\', '/') }
if (Select-String -LiteralPath $Exe -SimpleMatch -Pattern $Paths -List) {
  throw "the program holds paths of this machine"
}

Write-Host "2/2 the installer (WiX $WixVersion)"
Copy-Item -LiteralPath (Join-Path $Root "LICENSE") -Destination (Join-Path $Stage "LICENSE.txt")
# Its license page needs RTF: the text, escaped, one paragraph per line.
$License = [IO.File]::ReadAllText((Join-Path $Root "LICENSE"))
$LicenseRtf = Join-Path $Out "license.rtf"
$Body = $License.Replace('\', '\\').Replace('{', '\{').Replace('}', '\}') -replace "`r?`n", "\par`r`n"
[IO.File]::WriteAllText($LicenseRtf, "{\rtf1\ansi\deff0{\fonttbl{\f0 Tahoma;}}\f0\fs16 " + $Body + "}", [Text.Encoding]::ASCII)

# Each version in a folder of its own: another -WixVersion never runs this one.
$Tools = Join-Path $Out ("tools\wix-" + [Uri]::EscapeDataString($WixVersion))
if (-not (Test-Path -LiteralPath (Join-Path $Tools "wix.exe"))) {
  dotnet tool install --tool-path $Tools wix --version $WixVersion
  if ($LASTEXITCODE -ne 0) { throw "cannot install WiX $WixVersion" }
}
$Wix = Join-Path $Tools "wix.exe"
$Msi = Join-Path $Out "Freefall-$Version-x64.msi"
# WiX reads .wix\extensions in the current folder: from out\ it uses no
# extension of this machine.
$Pages = "WixToolset.UI.wixext/$WixVersion"
Push-Location -LiteralPath $Out
try {
  & $Wix extension add $Pages
  if ($LASTEXITCODE -ne 0) { throw "cannot add $Pages" }
  & $Wix build (Join-Path $Here "Freefall.wxs") -arch x64 -ext $Pages `
    -d "Version=$Version" -d "StageDir=$Stage" -d "LicenseRtf=$LicenseRtf" -o $Msi
  if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
} finally {
  Pop-Location
}

Write-Host "built $Msi"
Write-Host "sha256 $((Get-FileHash -Algorithm SHA256 -LiteralPath $Msi).Hash)"
Write-Host "Not signed and not published. To try it: msiexec /i `"$Msi`""
