# Removes the development Explorer menu entry, unregisters the COM host, and restarts Explorer.
$ErrorActionPreference = 'Stop'

$classId = '{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}'
$menuSubkey = 'Software\Classes\*\shellex\ContextMenuHandlers\Mouzi'
$comClassSubkey = "Software\Classes\CLSID\$classId"
$reg = Join-Path $env:WINDIR 'System32\reg.exe'

if ($env:OS -ne 'Windows_NT') {
    throw 'This script is for Windows only.'
}
if (-not [Environment]::Is64BitProcess) {
    throw 'Run this script from 64-bit PowerShell so it unregisters the x64 COM host.'
}
$sessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
. (Join-Path $PSScriptRoot 'explorer-shell.ps1')
$shellToken = $null
$restartExplorer = $false

try {
    foreach ($subkey in @($menuSubkey, $comClassSubkey)) {
        Write-Host "Removing current-user registration 'HKCU\$subkey'..."
        & $reg delete "HKCU\$subkey" /f 2>$null
        $deleteExitCode = $LASTEXITCODE
        if ($deleteExitCode -eq 0) {
            Write-Host 'Registration removed.'
        }
        elseif (Test-Path -LiteralPath "Registry::HKEY_CURRENT_USER\$subkey" -ErrorAction Stop) {
            throw "Could not remove 'HKCU\$subkey' (reg delete exit code $deleteExitCode)."
        }
        else {
            Write-Host 'Registration was not present.'
        }
    }

    # Restart only after removing the registrations so the new shell cannot reload the handler.
    $explorer = Get-SessionExplorer -SessionId $sessionId
    if ($explorer) {
        $shellToken = Get-ExplorerRestartToken -SessionId $sessionId
        $restartExplorer = $true
        Write-Host 'Stopping Explorer so the extension can be unloaded...'
        Stop-ExplorerProcesses -Processes $explorer -SessionId $sessionId
    }
}
finally {
    if ($restartExplorer) {
        Restart-SessionExplorer -ShellToken $shellToken -SessionId $sessionId
    }
}
