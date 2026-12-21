# Builds and registers the x64 Explorer extension and its current-user menu entry, copies the mouzi executable to the extension folder, and restarts Explorer so it loads the new extension.
# Restarts Explorer afterward so it loads the new extension.
param(
    [string]$MouziPath = (Join-Path $PSScriptRoot '..\src-tauri\target\debug\mouzi.exe')
)

$ErrorActionPreference = 'Stop'

$classId = '{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}'
$project = Join-Path $PSScriptRoot 'Mouzi.ExplorerExtension.csproj'
$comHost = Join-Path $PSScriptRoot 'bin\Debug\net10.0-windows\win-x64\Mouzi.ExplorerExtension.comhost.dll'
$registryKey = 'HKCU\Software\Classes\*\shellex\ContextMenuHandlers\Mouzi'
$regsvr32 = Join-Path $env:WINDIR 'System32\regsvr32.exe'
$reg = Join-Path $env:WINDIR 'System32\reg.exe'
$mouziExecutable = [IO.Path]::GetFullPath($MouziPath)

if ($env:OS -ne 'Windows_NT') {
    throw 'This script is for Windows only.'
}
if (-not [Environment]::Is64BitProcess) {
    throw 'Run this script from 64-bit PowerShell so it registers the x64 COM host.'
}
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script from an elevated PowerShell session to register the COM host.'
}
if (-not (Test-Path -LiteralPath $mouziExecutable)) {
    throw "Mouzi executable not found at '$mouziExecutable'. Build Mouzi first or pass -MouziPath."
}

$sessionId = [System.Diagnostics.Process]::GetCurrentProcess().SessionId

function Get-SessionExplorer {
    Get-Process -Name explorer -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $sessionId }
}

try {
    $explorer = Get-SessionExplorer
    if ($explorer) {
        Write-Host 'Stopping Explorer so the previous COM DLL is released...'
        $explorer | Stop-Process -Force
        $explorer | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue
    }

    if (Get-SessionExplorer) {
        throw 'Explorer is still running in the current session. Cannot safely continue.'
    }

    Write-Host 'Building the x64 Explorer extension...'
    & dotnet build $project --configuration Debug
    if ($LASTEXITCODE -ne 0) {
        throw "dotnet build failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-Path -LiteralPath $comHost)) {
        throw "The COM host was not produced at '$comHost'."
    }
    Copy-Item -LiteralPath $mouziExecutable -Destination (Join-Path (Split-Path $comHost -Parent) 'mouzi.exe') -Force

    Write-Host 'Registering the COM host...'
    & $regsvr32 /s $comHost
    if ($LASTEXITCODE -ne 0) {
        throw "regsvr32 failed with exit code $LASTEXITCODE."
    }

    Write-Host 'Registering the current-user Explorer menu entry...'
    & $reg add $registryKey /ve /d $classId /f
    if ($LASTEXITCODE -ne 0) {
        throw "Registry registration failed with exit code $LASTEXITCODE."
    }
    Write-Host 'Build and registration completed.'
}
finally {
    if (-not (Get-SessionExplorer)) {
        Write-Host 'Starting Explorer...'
        try {
            Start-Process -FilePath (Join-Path $env:WINDIR 'explorer.exe')
        }
        catch {
            Write-Warning "Could not restart Explorer: $($_.Exception.Message)"
        }
    }
}
