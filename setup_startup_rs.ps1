[CmdletBinding()]
param(
    [switch]$Remove
)

$ErrorActionPreference = "Stop"

$startupFolder = [Environment]::GetFolderPath("Startup")
$shortcutPath = Join-Path $startupFolder "PyroDock.lnk"

if ($Remove) {
    if (Test-Path -LiteralPath $shortcutPath) {
        Remove-Item -LiteralPath $shortcutPath
        Write-Host "Removed PyroDock from Windows startup."
    }
    else {
        Write-Host "PyroDock is not registered in Windows startup."
    }
    exit 0
}

$exe = Join-Path $PSScriptRoot "src_rs\target\release\pyrodock.exe"
if (-not (Test-Path -LiteralPath $exe)) {
    throw "Could not find the release build: $exe`nRun 'cargo build --release' in src_rs, then run this script again."
}

$workdir = Join-Path $PSScriptRoot "src_rs"
$appData = $env:APPDATA
if (-not $appData) {
    throw "Could not determine the current user's APPDATA directory."
}
$configPath = Join-Path $appData "PyroDock\config.rs.json"

$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $exe
$shortcut.Arguments = "`"$configPath`""
$shortcut.WorkingDirectory = $workdir
$shortcut.IconLocation = "$exe,0"
$shortcut.Description = "Launch PyroDock at Windows sign-in"
$shortcut.Save()

Write-Host "PyroDock will launch at Windows sign-in."
Write-Host "Target: $exe"
Write-Host "Config: $configPath"
Write-Host "Shortcut: $shortcutPath"
