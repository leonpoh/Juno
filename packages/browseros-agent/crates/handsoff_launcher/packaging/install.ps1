# Installs Juno for the current user, from the folder this script is in.
# Juno runs on top of BrowserOS neo, which must also be installed.
# Program files go to %LOCALAPPDATA%\Programs\Juno; the person's data stays in
# %LOCALAPPDATA%\Juno and is never touched by installing or updating.
$ErrorActionPreference = 'Stop'

$source = (Resolve-Path $PSScriptRoot).Path
$target = Join-Path $env:LOCALAPPDATA 'Programs\Juno'
if ($source -eq $target) { throw 'Run install.ps1 from the unpacked download, not from the installed folder.' }

$neo = @(
  (Join-Path $env:LOCALAPPDATA 'BrowserClaw\Application\chrome.exe'),
  (Join-Path $env:LOCALAPPDATA 'BrowserOS neo\Application\chrome.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $neo) { Write-Warning 'BrowserOS neo is not installed yet. Install it before opening Juno.' }

$running = Get-Process juno -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$target\*" }
if ($running) { throw 'Juno is open. Close it, then run install.ps1 again.' }

if (Test-Path $target) { Remove-Item -Recurse -Force $target }
New-Item -ItemType Directory -Force $target | Out-Null
Copy-Item -Recurse -Force (Join-Path $source '*') $target

$shell = New-Object -ComObject WScript.Shell
foreach ($dir in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) {
  $link = $shell.CreateShortcut((Join-Path $dir 'Juno.lnk'))
  $link.TargetPath = Join-Path $target 'juno.exe'
  $link.WorkingDirectory = $target
  $link.Description = 'Juno: a hands-off browser for everyday AI errands'
  $link.Save()
}

& (Join-Path $target 'juno.exe') --verify | Write-Host
Write-Host "Juno is installed in $target. Open it from the Start menu or the desktop."
