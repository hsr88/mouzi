# Removes the development Explorer menu entry, unregisters the COM host, and restarts Explorer.
$ErrorActionPreference = 'Stop'

$classId = '{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}'
$comHost = Join-Path $PSScriptRoot 'bin\Debug\net10.0-windows\win-x64\Mouzi.ExplorerExtension.comhost.dll'
$registrySubkey = 'Software\Classes\*\shellex\ContextMenuHandlers\Mouzi'
$registryKey = "HKCU\$registrySubkey"
$regsvr32 = Join-Path $env:WINDIR 'System32\regsvr32.exe'
$reg = Join-Path $env:WINDIR 'System32\reg.exe'

if ($env:OS -ne 'Windows_NT') {
    throw 'This script is for Windows only.'
}
if (-not [Environment]::Is64BitProcess) {
    throw 'Run this script from 64-bit PowerShell so it unregisters the x64 COM host.'
}
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script from an elevated PowerShell session to unregister the COM host.'
}

$sessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
. (Join-Path $PSScriptRoot 'explorer-shell.ps1')
$shellToken = $null

try {
    $explorer = Get-SessionExplorer -SessionId $sessionId
    if ($explorer) {
        $shellToken = [Mouzi.ExplorerDevelopment.ExplorerShellToken]::Capture($sessionId)
        Write-Host 'Stopping Explorer so the extension can be unloaded...'
        $explorer | Stop-Process -Force
        $explorer | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue
    }

    if (Get-SessionExplorer -SessionId $sessionId) {
        throw 'Explorer is still running in the current session. Cannot safely continue.'
    }

    Write-Host 'Removing the current-user Explorer menu entry...'
    & $reg delete $registryKey /f 2>$null
    $deleteExitCode = $LASTEXITCODE
    if ($deleteExitCode -eq 0) {
        Write-Host 'Menu entry removed.'
    }
    elseif (Test-Path -LiteralPath "Registry::HKEY_CURRENT_USER\$registrySubkey" -ErrorAction Stop) {
        throw "Could not remove the Explorer menu entry (reg delete exit code $deleteExitCode)."
    }
    else {
        Write-Host 'Menu entry was not registered.'
    }

    if (Test-Path -LiteralPath $comHost) {
        Write-Host 'Unregistering the COM host...'
        & $regsvr32 /u /s $comHost
        if ($LASTEXITCODE -ne 0) {
            throw "regsvr32 failed with exit code $LASTEXITCODE."
        }
        Write-Host 'Development extension deregistered.'
    }
    else {
        Write-Warning "COM host not found at '$comHost'; removed the menu entry, but could not unregister the COM class."
    }
}
finally {
    Restart-SessionExplorer -ShellToken $shellToken -SessionId $sessionId
}
