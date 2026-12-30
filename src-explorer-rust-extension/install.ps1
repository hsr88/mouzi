[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Install', 'Remove', 'Restart')]
    [string]$Action,
    [string]$InstallDirectory = (Join-Path $env:LOCALAPPDATA 'MouziExplorerRust'),
    [string]$DllPath,
    [string]$Version = '0.1.0',
    [switch]$FromInstaller,
    [switch]$RestartExplorer
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) {
    throw 'Run this script from 64-bit Windows PowerShell or PowerShell.'
}

$root = [IO.Path]::GetFullPath($InstallDirectory)
if ($FromInstaller) { $root = Join-Path $root 'explorer-extension' }
$rootPrefix = $root.TrimEnd('\') + '\'
$dllName = 'mouzi_explorer_rust_extension.dll'
$classId = '{9fe0c3fa-54b6-4c57-a318-e58f5330e335}'
$className = 'Mouzi.ExplorerRustExtension.ContextMenuHandler'
$classKey = "Software\Classes\CLSID\$classId"
$serverKey = "$classKey\InprocServer32"
$menuKey = 'Software\Classes\*\shellex\ContextMenuHandlers\MouziRust'
$runOnceKey = 'Software\Microsoft\Windows\CurrentVersion\RunOnce'
$registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
    [Microsoft.Win32.RegistryHive]::CurrentUser,
    [Microsoft.Win32.RegistryView]::Registry64
)

function Get-RegistryValue {
    param([string]$Key)
    $item = $registry.OpenSubKey($Key)
    if ($item) {
        try { $item.GetValue('') }
        finally { $item.Dispose() }
    }
}

function Set-RegistryValue {
    param([string]$Key, [string]$Name, [string]$Value)
    $item = $registry.CreateSubKey($Key)
    try { $item.SetValue($Name, $Value, [Microsoft.Win32.RegistryValueKind]::String) }
    finally { $item.Dispose() }
}

function Notify-Explorer {
    if (-not ('MouziRustShellNotification' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class MouziRustShellNotification {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int eventId, uint flags, IntPtr item1, IntPtr item2);
}
'@
    }
    [MouziRustShellNotification]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}

function Stop-AndRestartExplorer {
    . (Join-Path $PSScriptRoot 'explorer-shell.ps1')
    $sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $explorer = Get-SessionExplorer -SessionId $sessionId
    if ($explorer) {
        $token = Get-ExplorerRestartToken -SessionId $sessionId
        try { Stop-ExplorerProcesses -Processes $explorer -SessionId $sessionId }
        finally { Restart-SessionExplorer -ShellToken $token -SessionId $sessionId }
    }
}

function Register-DeferredCleanup {
    param([IO.DirectoryInfo]$Directory)
    $cleanup = Join-Path $Directory.FullName 'cleanup.ps1'
    $powershell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $command = '"{0}" -NoP -NonI -W Hidden -EP Bypass -File "{1}"' -f $powershell, $cleanup
    if ($command.Length -gt 260) {
        Write-Warning 'Cleanup path exceeds the RunOnce command limit. A later installation can retry cleanup.'
        return
    }
    $script = @'
$ErrorActionPreference = 'Stop'
$assembly = Join-Path $PSScriptRoot 'mouzi_explorer_rust_extension.dll'
if (Test-Path -LiteralPath $assembly -PathType Leaf) { Remove-Item -LiteralPath $assembly -Force }
Remove-Item -LiteralPath $PSCommandPath -Force
if (-not (Get-ChildItem -LiteralPath $PSScriptRoot -Force)) { Remove-Item -LiteralPath $PSScriptRoot }
'@
    if ($FromInstaller) {
        # Finish removing the empty installer directories after Explorer releases the DLL.
        $script += "`r`n" + @'
$extensionRoot = Split-Path $PSScriptRoot -Parent
if (-not (Get-ChildItem -LiteralPath $extensionRoot -Force)) {
    Remove-Item -LiteralPath $extensionRoot
    $applicationRoot = Split-Path $extensionRoot -Parent
    if (-not (Get-ChildItem -LiteralPath $applicationRoot -Force)) {
        Remove-Item -LiteralPath $applicationRoot
    }
}
'@
    }
    $script | Set-Content -LiteralPath $cleanup -Encoding UTF8
    Set-RegistryValue $runOnceKey "MouziExplorerRustCleanup-$($Directory.Name)" $command
}

function Remove-OldExtensions {
    param([string]$KeepDirectory)
    if (-not (Test-Path -LiteralPath $root -PathType Container)) { return }
    foreach ($directory in Get-ChildItem -LiteralPath $root -Directory) {
        if ($directory.FullName -eq $KeepDirectory -or
            $directory.Name -notmatch '^mouzi-rust-[0-9A-Za-z.+-]+-[0-9a-f]{32}$' -or
            ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            continue
        }
        try {
            $assembly = Join-Path $directory.FullName $dllName
            $cleanup = Join-Path $directory.FullName 'cleanup.ps1'
            if (Test-Path -LiteralPath $assembly -PathType Leaf) { Remove-Item -LiteralPath $assembly -Force }
            if (Test-Path -LiteralPath $cleanup -PathType Leaf) { Remove-Item -LiteralPath $cleanup -Force }
            $runOnce = $registry.OpenSubKey($runOnceKey, $true)
            if ($runOnce) {
                try { $runOnce.DeleteValue("MouziExplorerRustCleanup-$($directory.Name)", $false) }
                finally { $runOnce.Dispose() }
            }
            if (-not (Get-ChildItem -LiteralPath $directory.FullName -Force)) {
                Remove-Item -LiteralPath $directory.FullName
            }
        }
        catch {
            Write-Warning "Cleanup deferred for '$($directory.FullName)'."
            try { Register-DeferredCleanup $directory }
            catch { Write-Warning "Could not schedule cleanup: $_" }
        }
    }
    if ($FromInstaller -and -not (Get-ChildItem -LiteralPath $root -Force)) {
        Remove-Item -LiteralPath $root
    }
}

try {
    $oldServer = Get-RegistryValue $serverKey
    $oldMenu = Get-RegistryValue $menuKey
    $ownsRegistration = $oldServer -and
        $oldServer.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase) -and
        [IO.Path]::GetFileName($oldServer) -eq $dllName

    $foreignRegistration = ($oldServer -and -not $ownsRegistration) -or ($oldMenu -and $oldMenu -ne $classId)
    if ($foreignRegistration -and (-not $FromInstaller -or $Action -eq 'Install')) {
        throw 'The Rust handler already has a registration elsewhere. Use its original InstallDirectory to remove it first.'
    }

    $restartSuggested = $false
    switch ($Action) {
        'Install' {
            if ($Version -notmatch '^[0-9A-Za-z.+-]+$') { throw 'Invalid extension version.' }
            if (-not $DllPath) {
                $DllPath = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-msvc\release\mouzi_explorer_rust_extension.dll'
            }
            $source = (Resolve-Path -LiteralPath $DllPath).ProviderPath
            if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "DLL not found at '$DllPath'." }
            $newDirectory = Join-Path $root "mouzi-rust-$Version-$([Guid]::NewGuid().ToString('N'))"
            $newServer = Join-Path $newDirectory $dllName
            $registrationStarted = $false
            try {
                [IO.Directory]::CreateDirectory($newDirectory) | Out-Null
                Copy-Item -LiteralPath $source -Destination $newServer
                $registrationStarted = $true
                Set-RegistryValue $classKey '' $className
                Set-RegistryValue "$classKey\ProgID" '' $className
                Set-RegistryValue $serverKey 'ThreadingModel' 'Both'
                Set-RegistryValue $serverKey '' $newServer
                Set-RegistryValue $menuKey '' $classId
            }
            catch {
                $installError = $_
                if ($registrationStarted) {
                    try {
                        if ($oldServer) { Set-RegistryValue $serverKey '' $oldServer }
                        else { $registry.DeleteSubKeyTree($classKey, $false) }
                        if ($oldMenu) { Set-RegistryValue $menuKey '' $oldMenu }
                        else { $registry.DeleteSubKeyTree($menuKey, $false) }
                    }
                    catch { Write-Warning "Could not restore the previous Explorer registration: $_" }
                }
                try {
                    # Preserve the DLL if a failed rollback left it registered.
                    if ((-not $registrationStarted -or (Get-RegistryValue $serverKey) -ne $newServer) -and
                        (Test-Path -LiteralPath $newDirectory -PathType Container)) {
                        if (Test-Path -LiteralPath $newServer -PathType Leaf) {
                            Remove-Item -LiteralPath $newServer -Force
                        }
                        if (-not (Get-ChildItem -LiteralPath $newDirectory -Force)) {
                            Remove-Item -LiteralPath $newDirectory
                        }
                    }
                }
                catch { Write-Warning "Could not remove the failed installation at '$newDirectory': $_" }
                throw $installError
            }
            Notify-Explorer
            if ($RestartExplorer) { Stop-AndRestartExplorer }
            elseif ($oldServer -and -not $FromInstaller) { Write-Host 'Restart Explorer to load the new Rust handler.' }
            Remove-OldExtensions -KeepDirectory $newDirectory
            $restartSuggested = $ownsRegistration -and $oldMenu -eq $classId
            Write-Host "Registered '$newServer' for the current user."
        }
        'Remove' {
            # A package may be uninstalled while a development build is registered separately.
            $ownsMenu = $oldMenu -eq $classId -and ($ownsRegistration -or -not $oldServer)
            if ($ownsMenu) { $registry.DeleteSubKeyTree($menuKey, $false) }
            if ($ownsRegistration) { $registry.DeleteSubKeyTree($classKey, $false) }
            if ($ownsMenu -or $ownsRegistration) { Notify-Explorer }
            if ($RestartExplorer) { Stop-AndRestartExplorer }
            Remove-OldExtensions
            $restartSuggested = $ownsRegistration
        }
        'Restart' {
            Stop-AndRestartExplorer
            $keep = if ($ownsRegistration) { [IO.Path]::GetDirectoryName($oldServer) }
            Remove-OldExtensions -KeepDirectory $keep
        }
    }
    # NSIS interprets 10 as success with an optional Explorer restart.
    if ($FromInstaller -and $restartSuggested -and -not $RestartExplorer) { exit 10 }
}
finally {
    $registry.Dispose()
}
