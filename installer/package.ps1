# Builds the plugin and zips it with the installer into dist\Speak n Spell (Windows).zip.
# The voice ROM is compiled into the plugin: keep the zip to yourself.
$ErrorActionPreference = 'Stop'
$repo = Resolve-Path (Join-Path $PSScriptRoot '..')
Push-Location $repo
try {
    cargo xtask bundle speak_n_spell --release
    if ($LASTEXITCODE -ne 0) { throw 'build failed' }
    $stage = Join-Path $repo 'dist\Speak n Spell'
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Copy-Item 'target\bundled\Speak n Spell.clap', 'target\bundled\Speak n Spell.vst3' -Destination $stage -Recurse
    Copy-Item 'installer\install.ps1', 'installer\Install.cmd', 'installer\Install (current user).cmd', 'installer\Uninstall.cmd' -Destination $stage
    $zip = Join-Path $repo 'dist\Speak n Spell (Windows).zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $stage -DestinationPath $zip
    Write-Host "Packaged $zip"
} finally {
    Pop-Location
}
