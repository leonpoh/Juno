Juno: a hands-off browser for everyday AI errands
=================================================

Your AI agent (usually Claude) runs web errands on your computer; you only approve.

Requirements
  BrowserOS neo must be installed. Juno runs on top of it.

Install
  Right-click install.ps1 > Run with PowerShell, or in PowerShell:
    powershell -ExecutionPolicy Bypass -File install.ps1
  Then open Juno from the Start menu or the desktop.

What runs, and where
  juno.exe starts the browser and Juno's agent service. Both run only on this computer;
  the service listens on 127.0.0.1:9230 and is never reachable from the network.
  Juno starts only a service signed with Juno's release key, so nothing else can take
  its place. Juno does not send analytics or error reports.

  Your data (logins, rules, approvals, audit, accounts) is in %LOCALAPPDATA%\Juno.
  Logs are in %LOCALAPPDATA%\Juno\logs.

Uninstall
  powershell -ExecutionPolicy Bypass -File "%LOCALAPPDATA%\Programs\Juno\uninstall.ps1"
  Add -RemoveData to delete your Juno data too.

Licence
  Juno is free software under the GNU Affero General Public License v3 (LICENSE.txt).
  It is a fork of BrowserOS. Source: https://github.com/leonpoh/Juno
