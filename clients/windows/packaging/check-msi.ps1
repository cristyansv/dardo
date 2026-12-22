<#
.SYNOPSIS
  Install the built Freefall MSI, check what a user finds, then remove it.

.DESCRIPTION
  For a throwaway Windows machine, as administrator. After the install:
  - Apps and features lists Freefall, with its version and how to remove it;
  - the Start menu has an entry that starts it;
  - `freefall` in a new terminal is the installed one, and starts.
  After it was removed, nothing of that is left.
  Both logs of msiexec are written next to the MSI.

.EXAMPLE
  pwsh clients/windows/packaging/check-msi.ps1 -Msi clients/windows/packaging/out/Freefall-0.3.0-x64.msi
#>
param(
  [Parameter(Mandatory = $true)] [string] $Msi
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Msi = (Resolve-Path -LiteralPath $Msi).Path
if ((Split-Path -Leaf $Msi) -notmatch '^Freefall-(\d+\.\d+\.\d+)-x64\.msi$') { throw "no version in the name of $Msi" }
$Version = $Matches[1]
$Logs = Split-Path -Parent $Msi
$InstallDir = Join-Path $env:ProgramFiles "Freefall"
$BinDir = Join-Path $InstallDir "bin"
$Exe = Join-Path $BinDir "freefall.exe"
$Shortcut = Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs\Freefall.lnk"

function Get-AppsEntry {
  $Keys = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*"
  @(Get-ItemProperty -Path $Keys -ErrorAction SilentlyContinue |
    Where-Object { $_.PSObject.Properties["DisplayName"] -and $_.DisplayName -ceq "Freefall" })
}

function Get-MachinePath {
  @(([Environment]::GetEnvironmentVariable("Path", "Machine") + "") -split ";" |
    Where-Object { $_ } | ForEach-Object { $_.TrimEnd("\") })
}

function Invoke-Msiexec([string] $Action, [string] $Log) {
  $Arguments = @($Action, "`"$Msi`"", "/qn", "/norestart", "/l*v", "`"$(Join-Path $Logs $Log)`"")
  $Process = Start-Process -FilePath "msiexec.exe" -ArgumentList $Arguments -Wait -PassThru
  # 3010 and 1641: done, once Windows has started again.
  if ($Process.ExitCode -notin @(0, 3010, 1641)) { throw "msiexec $Action ended with $($Process.ExitCode)" }
}

if (Get-AppsEntry) { throw "Freefall is already installed: this check needs a machine without it" }

Invoke-Msiexec "/i" "install.log"
$Entry = @(Get-AppsEntry)
if ($Entry.Count -ne 1) { throw "Apps and features has $($Entry.Count) entries of Freefall" }
if ($Entry[0].DisplayVersion -ne $Version) { throw "Apps and features says version $($Entry[0].DisplayVersion)" }
if ($Entry[0].UninstallString -notmatch "MsiExec\.exe") { throw "Apps and features cannot remove it" }

$Link = (New-Object -ComObject WScript.Shell).CreateShortcut($Shortcut)
if ($Link.TargetPath -ne $Exe) { throw "the Start menu entry starts '$($Link.TargetPath)', not '$Exe'" }

# A new terminal reads PATH from the registry; this one still has the old one.
# where.exe looks in the current folder first, so it is asked from another.
$OldPath = $env:Path
$env:Path = (Get-MachinePath) -join ";"
Push-Location -LiteralPath $env:TEMP
try {
  $Found = @(& where.exe freefall)
  if (-not $Found -or $Found[0].Trim() -ne $Exe) { throw "'freefall' is '$Found', not '$Exe'" }
  $Says = & freefall --version
  if ($LASTEXITCODE -ne 0 -or $Says -notmatch [regex]::Escape($Version)) { throw "freefall --version says '$Says'" }
} finally {
  Pop-Location
  $env:Path = $OldPath
}

Invoke-Msiexec "/x" "uninstall.log"
if (Get-AppsEntry) { throw "Apps and features still lists Freefall" }
if (Test-Path -LiteralPath $Shortcut) { throw "the Start menu entry is still there" }
if (Test-Path -LiteralPath $InstallDir) { throw "$InstallDir is still there" }
if ((Get-MachinePath) -contains $BinDir) { throw "PATH still has $BinDir" }
Write-Host "installed, found, started and removed: PASS"
