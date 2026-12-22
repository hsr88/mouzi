# Retain the interactive Explorer shell's token before stopping its process.
if (-not ('Mouzi.ExplorerDevelopment.ExplorerShellToken' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace Mouzi.ExplorerDevelopment
{
    public sealed class ExplorerShellToken : IDisposable
    {
        private const uint ProcessQueryLimitedInformation = 0x1000;
        private const uint TokenAssignPrimary = 0x0001;
        private const uint TokenDuplicate = 0x0002;
        private const uint TokenQuery = 0x0008;
        private const uint TokenAdjustDefault = 0x0080;
        private const uint TokenAdjustSessionId = 0x0100;
        private const int TokenElevation = 20;
        private const int SecurityImpersonation = 2;
        private const int TokenPrimary = 1;
        private const uint LogonWithProfile = 0x00000001;

        private readonly SafeAccessTokenHandle token;

        private ExplorerShellToken(SafeAccessTokenHandle token)
        {
            this.token = token;
        }

        public static ExplorerShellToken Capture(int sessionId)
        {
            IntPtr shellWindow = GetShellWindow();
            uint processId;
            if (shellWindow == IntPtr.Zero || GetWindowThreadProcessId(shellWindow, out processId) == 0)
            {
                throw new InvalidOperationException("Could not identify the desktop Explorer shell.");
            }

            using (Process shell = Process.GetProcessById((int)processId))
            {
                if (shell.SessionId != sessionId || !string.Equals(shell.ProcessName, "explorer", StringComparison.OrdinalIgnoreCase))
                {
                    throw new InvalidOperationException("The desktop shell is not Explorer in the current session.");
                }
            }

            using (SafeProcessHandle process = OpenProcess(ProcessQueryLimitedInformation, false, processId))
            {
                if (process.IsInvalid)
                {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }

                SafeAccessTokenHandle originalToken;
                if (!OpenProcessToken(process, TokenQuery | TokenDuplicate, out originalToken))
                {
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                }

                using (originalToken)
                {
                    int elevated;
                    int length;
                    if (!GetTokenInformation(originalToken, TokenElevation, out elevated, sizeof(int), out length))
                    {
                        throw new Win32Exception(Marshal.GetLastWin32Error());
                    }
                    if (elevated != 0)
                    {
                        throw new InvalidOperationException("The existing Explorer shell has an elevated token.");
                    }

                    SafeAccessTokenHandle duplicate;
                    // The process-creation API can adjust the duplicated token's defaults and session.
                    if (!DuplicateTokenEx(originalToken,
                        TokenQuery | TokenDuplicate | TokenAssignPrimary | TokenAdjustDefault | TokenAdjustSessionId,
                        IntPtr.Zero, SecurityImpersonation, TokenPrimary, out duplicate))
                    {
                        throw new Win32Exception(Marshal.GetLastWin32Error());
                    }
                    return new ExplorerShellToken(duplicate);
                }
            }
        }

        public void StartExplorer()
        {
            string windowsDirectory = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
            StartProcess(Path.Combine(windowsDirectory, "explorer.exe"), windowsDirectory);
        }

        private void StartProcess(string executablePath, string workingDirectory)
        {
            var startup = new StartupInfo
            {
                Size = Marshal.SizeOf(typeof(StartupInfo)),
                Desktop = @"winsta0\default"
            };
            ProcessInformation process;
            if (!CreateProcessWithTokenW(token, LogonWithProfile, executablePath, null, 0,
                IntPtr.Zero, workingDirectory, ref startup, out process))
            {
                throw new Win32Exception(Marshal.GetLastWin32Error());
            }

            CloseHandle(process.Thread);
            CloseHandle(process.Process);
        }

        public void Dispose()
        {
            token.Dispose();
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct StartupInfo
        {
            public int Size;
            public string Reserved;
            public string Desktop;
            public string Title;
            public uint X, Y, XSize, YSize, XCountChars, YCountChars, FillAttribute, Flags;
            public ushort ShowWindow, Reserved2Size;
            public IntPtr Reserved2, StdInput, StdOutput, StdError;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct ProcessInformation
        {
            public IntPtr Process;
            public IntPtr Thread;
            public uint ProcessId;
            public uint ThreadId;
        }

        [DllImport("user32.dll")]
        private static extern IntPtr GetShellWindow();

        [DllImport("user32.dll", SetLastError = true)]
        private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern SafeProcessHandle OpenProcess(uint access, bool inheritHandle, uint processId);

        [DllImport("advapi32.dll", SetLastError = true)]
        private static extern bool OpenProcessToken(SafeProcessHandle process, uint access, out SafeAccessTokenHandle token);

        [DllImport("advapi32.dll", SetLastError = true)]
        private static extern bool GetTokenInformation(SafeAccessTokenHandle token, int informationClass,
            out int information, int informationLength, out int returnLength);

        [DllImport("advapi32.dll", SetLastError = true)]
        private static extern bool DuplicateTokenEx(SafeAccessTokenHandle existingToken, uint access,
            IntPtr attributes, int impersonationLevel, int tokenType, out SafeAccessTokenHandle newToken);

        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
        private static extern bool CreateProcessWithTokenW(SafeAccessTokenHandle token, uint logonFlags,
            string applicationName, StringBuilder commandLine, uint creationFlags, IntPtr environment,
            string currentDirectory, ref StartupInfo startupInfo, out ProcessInformation processInformation);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool CloseHandle(IntPtr handle);
    }
}
'@
}

function Get-SessionExplorer {
    param([int]$SessionId)

    Get-Process -Name explorer -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $SessionId }
}

function Get-ExplorerRestartToken {
    param([int]$SessionId)

    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        return [Mouzi.ExplorerDevelopment.ExplorerShellToken]::Capture($SessionId)
    }
}

function Stop-ExplorerProcesses {
    param(
        [System.Diagnostics.Process[]]$Processes,
        [int]$SessionId
    )

    $Processes | Stop-Process -Force
    $Processes | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue

    $remaining = @($Processes | Where-Object { -not $_.HasExited })
    if ($remaining.Count -gt 0) {
        throw "Explorer processes still running after the timeout (PID: $($remaining.Id -join ', ')). Cannot safely continue."
    }

    if (Get-SessionExplorer -SessionId $SessionId) {
        Write-Host 'Windows has automatically restarted Explorer.'
    }
}

function Assert-ExtensionOutputUnlocked {
    param([string]$ComHost)

    $outputDirectory = Split-Path $ComHost -Parent
    if (-not (Test-Path -LiteralPath $outputDirectory -PathType Container)) {
        return
    }

    foreach ($file in (Get-ChildItem -LiteralPath $outputDirectory -Filter 'Mouzi.ExplorerExtension.*' -File)) {
        try {
            $stream = [IO.File]::Open($file.FullName, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
            $stream.Dispose()
        }
        catch {
            throw "Cannot safely rebuild because '$($file.FullName)' is unavailable: $($_.Exception.Message)"
        }
    }
}

function Restart-SessionExplorer {
    param(
        [Mouzi.ExplorerDevelopment.ExplorerShellToken]$ShellToken,
        [int]$SessionId
    )

    try {
        if (-not (Get-SessionExplorer -SessionId $SessionId)) {
            Write-Host 'Starting Explorer...'
            if ($null -ne $ShellToken) {
                $ShellToken.StartExplorer()
            }
            else {
                Start-Process -FilePath (Join-Path $env:WINDIR 'explorer.exe')
            }
        }
    }
    catch {
        Write-Warning "Could not restart Explorer: $($_.Exception.Message)"
    }
    finally {
        if ($null -ne $ShellToken) {
            $ShellToken.Dispose()
        }
    }
}
