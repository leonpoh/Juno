<#
.SYNOPSIS
  Windows stand-in for `bun run dev:claw:watch` (tools/dev is macOS-only).

.DESCRIPTION
  Starts the same two processes the Go dev runner supervises for --claw:
    1. WXT dev for apps/claw-app. WXT launches the installed BrowserOS neo with a dev
       profile, the dev extension loaded, and a CDP port (see apps/claw-app/web-ext.config.ts).
    2. claw-server (debug, billing-staging, like tools/dev/cmd/claw_backend.go), started once
       the browser's CDP port answers, reading a sidecar JSON written here.
  The UI hot-reloads; Rust changes need Ctrl+C and a rerun. Ctrl+C stops both process trees.

.PARAMETER New
  Use a fresh temporary browser profile and Claw state dir instead of the shared ones.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\handsoff-dev-windows.ps1
#>
param([switch]$New)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

# Same ports as the Go runner: CDP 9000, claw-server 9200, extension 9300.
$cdpPort = 9000
$serverPort = 9200
$extensionPort = 9300

# The installed neo browser. BROWSEROS_BINARY wins, as in web-ext.config.ts.
$candidates = @(
  $env:BROWSEROS_BINARY,
  (Join-Path $env:LOCALAPPDATA 'BrowserClaw\Application\chrome.exe'),
  (Join-Path $env:LOCALAPPDATA 'BrowserOS neo\Application\chrome.exe'),
  (Join-Path $env:LOCALAPPDATA 'BrowserOS neo\Application\BrowserOS neo.exe')
) | Where-Object { $_ -and (Test-Path $_) }
if (-not $candidates) {
  throw 'BrowserOS neo is not installed. Install it from https://cdn.browseros.com/download/BrowserOS_neo_installer.exe or set BROWSEROS_BINARY.'
}
$binary = @($candidates)[0]

if ($New) {
  $stamp = [guid]::NewGuid().ToString('N').Substring(0, 8)
  $profileDir = Join-Path $env:TEMP "browseros-dev-$stamp"
  $stateDir = Join-Path $env:TEMP "browserclaw-dev-$stamp"
} else {
  $profileDir = if ($env:BROWSEROS_USER_DATA_DIR) { $env:BROWSEROS_USER_DATA_DIR } else { Join-Path $env:TEMP 'browseros-dev-juno-claw' }
  $stateDir = if ($env:BROWSERCLAW_DIR) { $env:BROWSERCLAW_DIR } else { Join-Path $HOME '.browserclaw-dev' }
}
New-Item -ItemType Directory -Force $profileDir, $stateDir, (Join-Path $profileDir 'sidecars') | Out-Null

# Sidecar config in the shape tools/dev/proc/sidecar_config.go writes. devMode keeps the
# server a guest beside the installed app: it won't touch shared MCP configs or skills.
$sidecar = Join-Path $profileDir 'sidecars\claw-server.json'
@{
  ports       = @{ server = $serverPort; cdp = $cdpPort; proxy = $serverPort }
  directories = @{ resources = (Join-Path $root 'apps\claw-server\resources'); execution = $profileDir }
  flags       = @{ allow_remote_in_mcp = $false; devMode = $true }
  instance    = @{ client_id = ''; install_id = ''; browseros_version = ''; chromium_version = '' }
} | ConvertTo-Json -Depth 4 | Out-File -Encoding ascii $sidecar

# Process env wins over --env-file=../../.env.development, so these override its ports.
$env:BROWSEROS_BINARY = $binary
$env:BROWSEROS_PRODUCT = 'browserclaw'
$env:BROWSEROS_CDP_PORT = "$cdpPort"
$env:BROWSEROS_CLAW_CDP_PORT = "$cdpPort"
$env:BROWSEROS_SERVER_PORT = "$serverPort"
$env:BROWSEROS_EXTENSION_PORT = "$extensionPort"
$env:VITE_BROWSEROS_CLAW_API_URL = "http://127.0.0.1:$serverPort"
$env:BROWSEROS_USER_DATA_DIR = $profileDir
$env:BROWSERCLAW_DIR = $stateDir
$env:NODE_ENV = 'development'
# A build dir of its own, so editor checks and `cargo test` don't block on the lock.
$env:CARGO_TARGET_DIR = Join-Path $root 'target\dev-watch'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR

Write-Host "neo:     $binary"
Write-Host "profile: $profileDir"
Write-Host "state:   $stateDir"
Write-Host "ports:   cdp $cdpPort, server $serverPort, extension $extensionPort"

$procs = @()
try {
  Write-Host '[server] building claw-server...'
  & cargo build -p claw-server --features billing-staging
  if ($LASTEXITCODE -ne 0) { throw 'claw-server build failed' }

  Write-Host '[agent] starting WXT dev (launches neo)...'
  $procs += Start-Process bun -ArgumentList '--env-file=../../.env.development', 'wxt' `
    -WorkingDirectory (Join-Path $root 'apps\claw-app') -NoNewWindow -PassThru

  Write-Host "[server] waiting for neo's CDP port $cdpPort..."
  $deadline = (Get-Date).AddMinutes(3)
  while ($true) {
    try { Invoke-RestMethod "http://127.0.0.1:$cdpPort/json/version" -TimeoutSec 2 | Out-Null; break } catch {}
    if ((Get-Date) -gt $deadline) { throw "neo did not open CDP port $cdpPort within 3 minutes" }
    Start-Sleep -Milliseconds 500
  }

  $exe = Join-Path $env:CARGO_TARGET_DIR 'debug\browseros-claw-server-rs.exe'
  Write-Host "[server] starting claw-server on http://127.0.0.1:$serverPort"
  $procs += Start-Process $exe -ArgumentList '--config', "`"$sidecar`"" `
    -WorkingDirectory $root -NoNewWindow -PassThru

  Write-Host 'Running. Press Ctrl+C to stop.'
  while ($true) {
    foreach ($p in $procs) { if ($p.HasExited) { throw "process $($p.Id) exited with code $($p.ExitCode)" } }
    Start-Sleep -Seconds 1
  }
} finally {
  foreach ($p in $procs) {
    if (-not $p.HasExited) { & taskkill /T /F /PID $p.Id 2>$null | Out-Null }
  }
  Write-Host 'Stopped.'
}
