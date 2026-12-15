[CmdletBinding()]
param(
    [switch]$Remove
)

$ErrorActionPreference = "Stop"

$startupFolder = [Environment]::GetFolderPath("Startup")
$shortcutPath = Join-Path $startupFolder "FloatingDock.lnk"

if ($Remove) {
    if (Test-Path -LiteralPath $shortcutPath) {
        Remove-Item -LiteralPath $shortcutPath
        Write-Host "Removed FloatingDock from Windows startup."
    }
    else {
        Write-Host "FloatingDock is not registered in Windows startup."
    }
    exit 0
}

$mainScript = Join-Path $PSScriptRoot "main.py"
if (-not (Test-Path -LiteralPath $mainScript)) {
    throw "Could not find main.py beside this script: $mainScript"
}

$pythonwCandidates = @()
if ($env:VIRTUAL_ENV) {
    $pythonwCandidates += Join-Path $env:VIRTUAL_ENV "Scripts\pythonw.exe"
}
$pythonwCandidates += Join-Path $PSScriptRoot ".venv\Scripts\pythonw.exe"
$pythonwCandidates += Join-Path $PSScriptRoot "venv\Scripts\pythonw.exe"

$pythonwCommand = Get-Command "pythonw.exe" -CommandType Application -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty Source
if ($pythonwCommand) {
    $pythonwCandidates += $pythonwCommand
}

$pythonCommand = Get-Command "python.exe" -CommandType Application -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty Source
if ($pythonCommand) {
    $pythonwCandidates += Join-Path (Split-Path -Parent $pythonCommand) "pythonw.exe"
}

$pythonw = $pythonwCandidates |
    Where-Object { Test-Path -LiteralPath $_ } |
    Select-Object -First 1
if (-not $pythonw) {
    throw "Could not find pythonw.exe. Install Python or create a .venv beside main.py, then run this script again."
}

$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $pythonw
$shortcut.Arguments = "`"$mainScript`""
$shortcut.WorkingDirectory = $PSScriptRoot
$shortcut.Description = "Launch FloatingDock at Windows sign-in"
$shortcut.Save()

Write-Host "FloatingDock will launch at Windows sign-in."
Write-Host "Shortcut: $shortcutPath"
