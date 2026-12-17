<#
.SYNOPSIS
    Installs or removes the Speak n Spell and Speak n Spell Classic CLAP and/or VST3 plugins on Windows.

.DESCRIPTION
    Default folders:
                    All users (default, asks for admin)     Current user (-PerUser)
        CLAP        %CommonProgramFiles%\CLAP               %LOCALAPPDATA%\Programs\Common\CLAP
        VST3        %CommonProgramFiles%\VST3               %LOCALAPPDATA%\Programs\Common\VST3
    Sources: CLAP spec (include/clap/entry.h) and Steinberg's "Plug-in Locations" page.

    Bundles are taken from this script's folder or from target\bundled.

.EXAMPLE
    .\install.ps1                              # both plugins, both formats, all users
    .\install.ps1 -Plugin Classic              # Speak n Spell Classic only
    .\install.ps1 -Format CLAP                 # CLAP only
    .\install.ps1 -PerUser                     # current user, no admin
    .\install.ps1 -Vst3Dir 'D:\Plugins\VST3'   # your own folder
    .\install.ps1 -Uninstall                   # remove
    .\install.ps1 -DryRun                      # show what would happen
#>
[CmdletBinding()]
param(
    [ValidateSet('Both', 'CLAP', 'VST3')]
    [string]$Format = 'Both',
    [ValidateSet('All', 'Classic', 'SpeakNSpell')]
    [string]$Plugin = 'All',
    [switch]$PerUser,
    # Install into these folders instead of the defaults.
    [string]$ClapDir,
    [string]$Vst3Dir,
    [switch]$Uninstall,
    [switch]$DryRun,
    # Wait for Enter before exiting (used for the elevated window so its output stays readable).
    [switch]$Pause
)

$ErrorActionPreference = 'Stop'
$Names = switch ($Plugin) {
    'Classic' { @('Speak n Spell Classic') }
    'SpeakNSpell' { @('Speak n Spell') }
    default { @('Speak n Spell Classic', 'Speak n Spell') }
}

function Exit-Script([int]$code) {
    if ($Pause) { Read-Host 'Press Enter to close' | Out-Null }
    exit $code
}

function Get-DefaultDir([string]$fmt) {
    if ($PerUser) {
        return Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "Programs\Common\$fmt"
    }
    # 64-bit Common Files, even from a 32-bit PowerShell.
    $common = if ($env:CommonProgramW6432) { $env:CommonProgramW6432 } else { $env:CommonProgramFiles }
    return Join-Path $common $fmt
}

$plan = @()
foreach ($Name in $Names) {
    if ($Format -in 'Both', 'CLAP') {
        $dir = if ($ClapDir) { $ClapDir } else { Get-DefaultDir 'CLAP' }
        $plan += [pscustomobject]@{ Format = 'CLAP'; Item = "$Name.clap"; Dir = $dir; Custom = [bool]$ClapDir }
    }
    if ($Format -in 'Both', 'VST3') {
        $dir = if ($Vst3Dir) { $Vst3Dir } else { Get-DefaultDir 'VST3' }
        $plan += [pscustomobject]@{ Format = 'VST3'; Item = "$Name.vst3"; Dir = $dir; Custom = [bool]$Vst3Dir }
    }
}

Write-Host ("{0} {1}" -f $(if ($Uninstall) { 'Removing' } else { 'Installing' }), ($Names -join ' and '))
foreach ($p in $plan) { Write-Host ("  {0,-4}  {1}" -f $p.Format, (Join-Path $p.Dir $p.Item)) }
if ($DryRun) { Write-Host 'Dry run: nothing changed.'; Exit-Script 0 }

# Writing under Program Files needs admin: relaunch elevated with the same options.
$needsAdmin = $plan | Where-Object { -not $_.Custom -and -not $PerUser }
$isAdmin = (New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if ($needsAdmin -and -not $isAdmin) {
    Write-Host 'Administrator rights are needed for an all-users install. Asking Windows for permission...'
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Format', $Format, '-Plugin', $Plugin, '-Pause')
    if ($ClapDir) { $argList += @('-ClapDir', "`"$ClapDir`"") }
    if ($Vst3Dir) { $argList += @('-Vst3Dir', "`"$Vst3Dir`"") }
    if ($Uninstall) { $argList += '-Uninstall' }
    try {
        $proc = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -Verb RunAs -Wait -PassThru
    } catch {
        Write-Host 'Permission was not granted. Use -PerUser to install without admin rights.' -ForegroundColor Yellow
        Exit-Script 1
    }
    Exit-Script $proc.ExitCode
}

$source = $null
if (-not $Uninstall) {
    foreach ($d in @($PSScriptRoot, (Join-Path $PSScriptRoot 'target\bundled'))) {
        if ($plan | Where-Object { Test-Path -LiteralPath (Join-Path $d $_.Item) }) { $source = $d; break }
    }
    if (-not $source) {
        Write-Host "Could not find the plugins. Build them first: cargo xtask bundle -p speak_n_spell_classic -p speak_n_spell --release" -ForegroundColor Red
        Exit-Script 1
    }
}

$failed = $false
foreach ($p in $plan) {
    $dest = Join-Path $p.Dir $p.Item
    try {
        if (Test-Path -LiteralPath $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
        if ($Uninstall) { Write-Host "  removed  $dest"; continue }
        $src = Join-Path $source $p.Item
        if (-not (Test-Path -LiteralPath $src)) { throw "$($p.Item) is not built" }
        New-Item -ItemType Directory -Force -Path $p.Dir | Out-Null
        Copy-Item -LiteralPath $src -Destination $dest -Recurse -Force
        $srcBin, $dstBin = $src, $dest
        if ($p.Format -eq 'VST3') {
            $srcBin = Join-Path $src "Contents\x86_64-win\$($p.Item)"
            $dstBin = Join-Path $dest "Contents\x86_64-win\$($p.Item)"
        }
        if ((Get-FileHash -LiteralPath $srcBin).Hash -ne (Get-FileHash -LiteralPath $dstBin).Hash) {
            throw 'copied file does not match the original'
        }
        Write-Host "  ok       $dest"
    } catch {
        Write-Host "  FAILED   $dest`: $($_.Exception.Message)" -ForegroundColor Red
        if ($_.Exception -is [System.IO.IOException]) {
            Write-Host '           If a DAW has the plugin loaded, close it and run this again.' -ForegroundColor Red
        }
        $failed = $true
    }
}
if ($failed) { Exit-Script 1 }
if (-not $Uninstall) { Write-Host "`nDone. Rescan plugins in your DAW." }
Exit-Script 0
