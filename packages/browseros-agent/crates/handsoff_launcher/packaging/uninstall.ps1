# Removes Juno's program files and shortcuts. The person's data (logins, rules, approvals,
# audit, registry) in %LOCALAPPDATA%\Juno is kept unless -RemoveData is given.
param([switch]$RemoveData)
$ErrorActionPreference = 'Stop'

$target = Join-Path $env:LOCALAPPDATA 'Programs\Juno'
$running = Get-Process juno -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$target\*" }
if ($running) { throw 'Juno is open. Close it, then run uninstall.ps1 again.' }

foreach ($dir in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) {
  $link = Join-Path $dir 'Juno.lnk'
  if (Test-Path $link) { Remove-Item -Force $link }
}
if (Test-Path $target) { Remove-Item -Recurse -Force $target }
if ($RemoveData) {
  $data = Join-Path $env:LOCALAPPDATA 'Juno'
  if (Test-Path $data) { Remove-Item -Recurse -Force $data }
  Write-Host 'Juno and its data are removed.'
} else {
  Write-Host 'Juno is removed. Your data is kept in %LOCALAPPDATA%\Juno (run with -RemoveData to delete it).'
}
