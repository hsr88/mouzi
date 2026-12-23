# Builds and registers the x64 Explorer extension and its current-user menu entry, then restarts Explorer so it loads the new extension.

$ErrorActionPreference = 'Stop'

$classId = '{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}'
$project = Join-Path $PSScriptRoot 'Mouzi.ExplorerExtension.csproj'
$comHost = Join-Path $PSScriptRoot 'bin\Debug\net10.0-windows\win-x64\Mouzi.ExplorerExtension.comhost.dll'
$registryKey = 'HKCU\Software\Classes\*\shellex\ContextMenuHandlers\Mouzi'
$comClassKey = "HKCU\Software\Classes\CLSID\$classId"
$className = 'Mouzi.ExplorerExtension.ContextMenuHandler'
$reg = Join-Path $env:WINDIR 'System32\reg.exe'

if ($env:OS -ne 'Windows_NT') {
    throw 'This script is for Windows only.'
}
if (-not [Environment]::Is64BitProcess) {
    throw 'Run this script from 64-bit PowerShell so it registers the x64 COM host.'
}
$sessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId
. (Join-Path $PSScriptRoot 'explorer-shell.ps1')
$shellToken = $null
$restartExplorer = $false

try {
    $explorer = Get-SessionExplorer -SessionId $sessionId
    if ($explorer) {
        $shellToken = Get-ExplorerRestartToken -SessionId $sessionId
        $restartExplorer = $true
        Write-Host 'Stopping Explorer so the previous COM DLL is released...'
        Stop-ExplorerProcesses -Processes $explorer -SessionId $sessionId
    }

    Assert-ExtensionOutputUnlocked -ComHost $comHost

    Write-Host 'Building the x64 Explorer extension...'
    & dotnet build $project --configuration Debug
    if ($LASTEXITCODE -ne 0) {
        throw "dotnet build failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-Path -LiteralPath $comHost)) {
        throw "The COM host was not produced at '$comHost'."
    }

    Write-Host 'Registering the current-user COM host...'
    & $reg add $comClassKey /ve /d $className /f
    if ($LASTEXITCODE -ne 0) {
        throw "COM class registration failed with exit code $LASTEXITCODE."
    }
    & $reg add "$comClassKey\InprocServer32" /ve /d $comHost /f
    if ($LASTEXITCODE -ne 0) {
        throw "COM host registration failed with exit code $LASTEXITCODE."
    }
    & $reg add "$comClassKey\InprocServer32" /v ThreadingModel /d Both /f
    if ($LASTEXITCODE -ne 0) {
        throw "COM threading model registration failed with exit code $LASTEXITCODE."
    }
    & $reg add "$comClassKey\ProgID" /ve /d $className /f
    if ($LASTEXITCODE -ne 0) {
        throw "COM ProgID registration failed with exit code $LASTEXITCODE."
    }

    Write-Host 'Registering the current-user Explorer menu entry...'
    & $reg add $registryKey /ve /d $classId /f
    if ($LASTEXITCODE -ne 0) {
        throw "Registry registration failed with exit code $LASTEXITCODE."
    }
    Write-Host 'Build and registration completed.'
}
finally {
    if ($restartExplorer) {
        Restart-SessionExplorer -ShellToken $shellToken -SessionId $sessionId
    }
}
