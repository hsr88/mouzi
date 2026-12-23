# Windows installer entry point. The NSIS installer runs this in 64-bit PowerShell.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Install', 'Remove', 'Restart')]
    [string]$Action,
    [Parameter(Mandatory)]
    [string]$InstallDirectory,
    [string]$Version,
    [switch]$Interactive
)

$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) {
    throw 'The Explorer extension requires 64-bit PowerShell.'
}

$extensionRoot = Join-Path ([IO.Path]::GetFullPath($InstallDirectory)) 'explorer-extension'
$classId = '{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}'
$className = 'Mouzi.ExplorerExtension.ContextMenuHandler'
$classKey = "Software\Classes\CLSID\$classId"
$menuKey = 'Software\Classes\*\shellex\ContextMenuHandlers\Mouzi'
$files = @(
    'Mouzi.ExplorerExtension.comhost.dll',
    'Mouzi.ExplorerExtension.dll',
    'Mouzi.ExplorerExtension.deps.json',
    'Mouzi.ExplorerExtension.runtimeconfig.json'
)
$registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey(
    [Microsoft.Win32.RegistryHive]::CurrentUser,
    [Microsoft.Win32.RegistryView]::Registry64
)

function Get-RegistryValue {
    param([string]$Key, [string]$Name = '')
    $item = $registry.OpenSubKey($Key)
    if ($null -ne $item) {
        try { $item.GetValue($Name) }
        finally { $item.Dispose() }
    }
}

function Set-RegistryValue {
    param([string]$Key, [string]$Name, [string]$Value)
    $item = $registry.CreateSubKey($Key)
    try { $item.SetValue($Name, $Value, [Microsoft.Win32.RegistryValueKind]::String) }
    finally { $item.Dispose() }
}

function Test-DesktopRuntime {
    $dotnet = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'dotnet\dotnet.exe'
    if (-not (Test-Path -LiteralPath $dotnet -PathType Leaf)) { return $false }
    $runtimes = & $dotnet --list-runtimes
    return ($LASTEXITCODE -eq 0 -and
        ($runtimes -match '^Microsoft\.NETCore\.App 10\.\d+\.\d+ \[') -and
        ($runtimes -match '^Microsoft\.WindowsDesktop\.App 10\.\d+\.\d+ \['))
}

function Install-DesktopRuntime {
    # The release feed supplies the current servicing release and its SHA-512 hash.
    # Only the Microsoft-signed prerequisite is launched with elevated privileges.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $metadata = Invoke-RestMethod 'https://builds.dotnet.microsoft.com/dotnet/release-metadata/10.0/releases.json' -TimeoutSec 60
    $release = $metadata.releases | Where-Object { $_.'release-version' -eq $metadata.'latest-release' } | Select-Object -First 1
    $download = $release.windowsdesktop.files | Where-Object {
        $_.rid -eq 'win-x64' -and $_.name -eq 'windowsdesktop-runtime-win-x64.exe'
    } | Select-Object -First 1
    if (-not $download -or $download.url -notlike 'https://*' -or $download.hash -notmatch '^[0-9a-f]{128}$') {
        throw 'Microsoft did not provide a valid .NET Desktop Runtime download.'
    }
    $installer = Join-Path $PSScriptRoot 'windowsdesktop-runtime-win-x64.exe'
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $download.url -OutFile $installer -TimeoutSec 300
        if ((Get-FileHash -LiteralPath $installer -Algorithm SHA512).Hash -ne $download.hash) {
            throw 'The .NET Desktop Runtime download failed its SHA-512 check.'
        }
        $signature = Get-AuthenticodeSignature -LiteralPath $installer
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)O=Microsoft Corporation(?:,|$)') {
            throw 'The .NET Desktop Runtime installer has an invalid signature.'
        }
        $process = Start-Process -FilePath $installer -Verb RunAs -ArgumentList '/install','/quiet','/norestart' -Wait -PassThru
        if ($process.ExitCode -notin @(0, 3010)) {
            throw "Desktop Runtime installation failed (exit code $($process.ExitCode))."
        }
    }
    finally {
        Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue
    }
}

function Notify-Explorer {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class MouziShellNotification {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int eventId, uint flags, IntPtr item1, IntPtr item2);
}
'@
    [MouziShellNotification]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}

function Register-DeferredCleanup {
    param([IO.DirectoryInfo]$Directory)
    # Each install has a unique directory. A deferred deletion can therefore
    # never target the files of a subsequent repair or upgrade.
    $cleanup = Join-Path $Directory.FullName 'cleanup.ps1'
    $command = '"{0}\powershell.exe" -NoP -NonI -W Hidden -EP Bypass -File "{1}"' -f $PSHOME, $cleanup
    if ($command.Length -gt 260) {
        Write-Host 'The cleanup path is too long for RunOnce. The next Mouzi installation can retry cleanup.'
        return
    }
    @'
$ErrorActionPreference = 'Stop'
$files = @(
    'Mouzi.ExplorerExtension.comhost.dll',
    'Mouzi.ExplorerExtension.dll',
    'Mouzi.ExplorerExtension.deps.json',
    'Mouzi.ExplorerExtension.runtimeconfig.json'
)
# Another session of the same user may still be using this generation.
foreach ($file in $files) {
    $path = Join-Path $PSScriptRoot $file
    if (Test-Path -LiteralPath $path) {
        $stream = [IO.File]::Open($path, 'Open', 'ReadWrite', 'None')
        $stream.Dispose()
    }
}
foreach ($file in $files) {
    $path = Join-Path $PSScriptRoot $file
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
}
Remove-Item -LiteralPath $PSCommandPath -Force
if (-not (Get-ChildItem -LiteralPath $PSScriptRoot -Force)) {
    Remove-Item -LiteralPath $PSScriptRoot
}
$root = Split-Path $PSScriptRoot -Parent
if (-not (Get-ChildItem -LiteralPath $root -Force)) {
    Remove-Item -LiteralPath $root
    $installation = Split-Path $root -Parent
    if (-not (Get-ChildItem -LiteralPath $installation -Force)) {
        Remove-Item -LiteralPath $installation
    }
}
'@ | Set-Content -LiteralPath $cleanup -Encoding UTF8
    Set-RegistryValue 'Software\Microsoft\Windows\CurrentVersion\RunOnce' "MouziExplorerCleanup-$($Directory.Name)" $command
}

function Remove-OldExtensions {
    param([string]$KeepDirectory)
    if (-not (Test-Path -LiteralPath $extensionRoot -PathType Container)) { return }
    foreach ($directory in Get-ChildItem -LiteralPath $extensionRoot -Directory) {
        if ($directory.FullName -eq $KeepDirectory -or
            $directory.Name -notmatch '^[0-9A-Za-z.+-]+-[0-9a-f]{32}$' -or
            ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            continue
        }
        try {
            # Keep all files together until Explorer releases the old assemblies.
            foreach ($file in $files) {
                $path = Join-Path $directory.FullName $file
                if (Test-Path -LiteralPath $path) {
                    $stream = [IO.File]::Open($path, 'Open', 'ReadWrite', 'None')
                    $stream.Dispose()
                }
            }
            foreach ($file in $files) {
                $path = Join-Path $directory.FullName $file
                if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
            }
            $cleanup = Join-Path $directory.FullName 'cleanup.ps1'
            if (Test-Path -LiteralPath $cleanup) {
                Remove-Item -LiteralPath $cleanup -Force
                $runOnce = $registry.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\RunOnce', $true)
                if ($runOnce) {
                    try { $runOnce.DeleteValue("MouziExplorerCleanup-$($directory.Name)", $false) }
                    finally { $runOnce.Dispose() }
                }
            }
            if (-not (Get-ChildItem -LiteralPath $directory.FullName -Force)) {
                Remove-Item -LiteralPath $directory.FullName
            }
        }
        catch {
            Write-Host "Cleanup deferred until Explorer releases '$($directory.FullName)'."
            try { Register-DeferredCleanup $directory }
            catch { Write-Host "Could not schedule cleanup: $_" }
        }
    }
    if (-not (Get-ChildItem -LiteralPath $extensionRoot -Force)) {
        Remove-Item -LiteralPath $extensionRoot
    }
}

try {
    $previousHost = Get-RegistryValue "$classKey\InprocServer32"
    $previousMenu = Get-RegistryValue $menuKey
    $ownsRegistration = $previousHost -and
        $previousHost.StartsWith("$extensionRoot\", [StringComparison]::OrdinalIgnoreCase) -and
        [IO.Path]::GetFileName($previousHost) -eq $files[0]
    $restartSuggested = $false

    switch ($Action) {
        'Install' {
            if (-not (Test-DesktopRuntime)) {
                if (-not $Interactive) { exit 20 }
                try { Install-DesktopRuntime }
                catch { Write-Host $_; exit 20 }
                if (-not (Test-DesktopRuntime)) { exit 20 }
            }
            if ($Version -notmatch '^[0-9A-Za-z.+-]+$') { throw 'Invalid extension version.' }
            $newDirectory = Join-Path $extensionRoot "$Version-$([Guid]::NewGuid().ToString('N'))"
            New-Item -ItemType Directory -Path $newDirectory -Force | Out-Null
            foreach ($file in $files) {
                Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $newDirectory
            }

            # Register only after the runtime and all four release files are in place.
            try {
                Set-RegistryValue $classKey '' $className
                Set-RegistryValue "$classKey\ProgID" '' $className
                Set-RegistryValue "$classKey\InprocServer32" 'ThreadingModel' 'Both'
                Set-RegistryValue "$classKey\InprocServer32" '' (Join-Path $newDirectory $files[0])
                Set-RegistryValue $menuKey '' $classId
            }
            catch {
                if ($previousHost) { Set-RegistryValue "$classKey\InprocServer32" '' $previousHost }
                else { $registry.DeleteSubKeyTree($classKey, $false) }
                if ($previousMenu) { Set-RegistryValue $menuKey '' $previousMenu }
                else { $registry.DeleteSubKeyTree($menuKey, $false) }
                throw
            }
            Notify-Explorer
            Remove-OldExtensions -KeepDirectory $newDirectory
            $restartSuggested = $previousHost -and $previousMenu -eq $classId
        }
        'Remove' {
            if ($ownsRegistration) {
                if ($previousMenu -eq $classId) { $registry.DeleteSubKeyTree($menuKey, $false) }
                $registry.DeleteSubKeyTree($classKey, $false)
                Notify-Explorer
                $restartSuggested = $true
            }
            Remove-OldExtensions
        }
        'Restart' {
            . (Join-Path $PSScriptRoot 'explorer-shell.ps1')
            $sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId
            $explorer = Get-SessionExplorer -SessionId $sessionId
            if ($explorer) {
                $token = Get-ExplorerRestartToken -SessionId $sessionId
                try { Stop-ExplorerProcesses -Processes $explorer -SessionId $sessionId }
                finally { Restart-SessionExplorer -ShellToken $token -SessionId $sessionId }
            }
            $keep = if ($ownsRegistration) { Split-Path $previousHost -Parent }
            Remove-OldExtensions -KeepDirectory $keep
        }
    }
    if ($restartSuggested) { exit 10 }
}
catch {
    Write-Host $_
    exit 1
}
finally {
    $registry.Dispose()
}
