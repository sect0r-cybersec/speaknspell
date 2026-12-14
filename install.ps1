<#
.SYNOPSIS
    Installs (or removes) the Speak n Spell CLAP and VST3 plugins in the standard Windows locations.

.DESCRIPTION
    System-wide (default, asks for admin):
        CLAP  %CommonProgramFiles%\CLAP                 (CLAP spec, include/clap/entry.h)
        VST3  %CommonProgramFiles%\VST3                 (Steinberg "Plug-in Locations")
    Per-user (-PerUser, no admin):
        CLAP  %LOCALAPPDATA%\Programs\Common\CLAP
        VST3  %LOCALAPPDATA%\Programs\Common\VST3

    The bundles are taken from this script's folder (a packaged zip) or ..\target\bundled (the repo).
    The voice ROM is compiled into the plugin, so there are no other files to install.

.EXAMPLE
    .\install.ps1                 # system-wide
    .\install.ps1 -PerUser        # current user only
    .\install.ps1 -Uninstall      # remove the system-wide install
    .\install.ps1 -DryRun         # show what would happen
#>
[CmdletBinding()]
param(
    [switch]$PerUser,
    [switch]$Uninstall,
    [switch]$DryRun,
    # Wait for Enter before exiting (used for the elevated window so its output stays readable).
    [switch]$Pause,
    # Install under <Root>\CLAP and <Root>\VST3 instead of the standard folders (for testing).
    [string]$Root
)

$ErrorActionPreference = 'Stop'

function Exit-Installer([int]$code) {
    if ($Pause) { Read-Host 'Press Enter to close' | Out-Null }
    exit $code
}
$Name = 'Speak n Spell'
$Bundles = @(
    @{ Format = 'CLAP'; Item = "$Name.clap" },
    @{ Format = 'VST3'; Item = "$Name.vst3" }
)

function Get-PluginRoot {
    if ($Root) { return $Root }
    if ($PerUser) {
        return Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Common'
    }
    # 64-bit Common Files even if this runs in a 32-bit PowerShell.
    if ($env:CommonProgramW6432) { return $env:CommonProgramW6432 }
    return $env:CommonProgramFiles
}

function Get-SourceDir {
    foreach ($dir in @($PSScriptRoot, (Join-Path $PSScriptRoot '..\target\bundled'))) {
        if (Test-Path -LiteralPath (Join-Path $dir "$Name.clap")) { return (Resolve-Path -LiteralPath $dir).Path }
    }
    throw "Could not find '$Name.clap'. Build it first with: cargo xtask bundle speak_n_spell --release"
}

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    return (New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

$pluginRoot = Get-PluginRoot
$scope = if ($Root) { "custom root $Root" } elseif ($PerUser) { 'current user' } else { 'all users' }
$action = if ($Uninstall) { 'Removing' } else { 'Installing' }
Write-Host "$action $Name ($scope)"

$plan = foreach ($b in $Bundles) {
    [pscustomobject]@{
        Format = $b.Format
        Item   = $b.Item
        Dest   = Join-Path (Join-Path $pluginRoot $b.Format) $b.Item
    }
}
$plan | ForEach-Object { Write-Host ("  {0,-4}  {1}" -f $_.Format, $_.Dest) }

if ($DryRun) { Write-Host 'Dry run: nothing changed.'; return }

# System-wide writes need admin: relaunch elevated (UAC prompt) and pass the same switches on.
if (-not $Root -and -not $PerUser -and -not (Test-Admin)) {
    Write-Host 'Administrator rights are needed for an all-users install. Asking Windows for permission...'
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($Uninstall) { $argList += '-Uninstall' }
    $argList += '-Pause'
    try {
        $p = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -Verb RunAs -Wait -PassThru
    } catch {
        Write-Host 'Permission was not granted. To install without admin rights, run Install (current user).cmd instead.' -ForegroundColor Yellow
        exit 1
    }
    exit $p.ExitCode
}

$failed = $false
foreach ($entry in $plan) {
    try {
        if (Test-Path -LiteralPath $entry.Dest) {
            Remove-Item -LiteralPath $entry.Dest -Recurse -Force
        }
        if ($Uninstall) {
            Write-Host "  removed  $($entry.Dest)"
            continue
        }
        $src = Join-Path (Get-SourceDir) $entry.Item
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $entry.Dest) | Out-Null
        Copy-Item -LiteralPath $src -Destination $entry.Dest -Recurse -Force

        # Check the plugin binary arrived intact.
        $srcBin = if ($entry.Format -eq 'VST3') { Join-Path $src "Contents\x86_64-win\$($entry.Item)" } else { $src }
        $dstBin = if ($entry.Format -eq 'VST3') { Join-Path $entry.Dest "Contents\x86_64-win\$($entry.Item)" } else { $entry.Dest }
        if ((Get-FileHash -LiteralPath $srcBin).Hash -ne (Get-FileHash -LiteralPath $dstBin).Hash) {
            throw "copied file does not match the original"
        }
        Write-Host "  ok       $($entry.Dest)"
    } catch [System.IO.IOException], [System.UnauthorizedAccessException] {
        Write-Host "  FAILED   $($entry.Dest): $($_.Exception.Message)" -ForegroundColor Red
        Write-Host '           If a DAW is open with the plugin loaded, close it and run this again.' -ForegroundColor Red
        $failed = $true
    } catch {
        Write-Host "  FAILED   $($entry.Dest): $($_.Exception.Message)" -ForegroundColor Red
        $failed = $true
    }
}

if ($failed) { Exit-Installer 1 }
if (-not $Uninstall) {
    Write-Host ''
    Write-Host 'Done. Rescan plugins in your DAW to pick it up.'
}
Exit-Installer 0
