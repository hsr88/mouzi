using System.Collections.Concurrent;
using System.ComponentModel;
using System.Diagnostics;

namespace Mouzi.ExplorerExtension;

internal static class MouziProcessResolver
{
    private static readonly Version MinimumMouziVersion = new(0, 3, 0);
    private static readonly ConcurrentDictionary<int, Process> RuleListProcesses = new();

    internal static void TrackRuleListProcess(Process process) => RuleListProcesses[process.Id] = process;

    internal static async Task WaitForRuleListProcessExitAsync(Process process)
    {
        var entry = KeyValuePair.Create(process.Id, process);
        try
        {
            await process.WaitForExitAsync().ConfigureAwait(false);
        }
        finally
        {
            RuleListProcesses.TryRemove(entry);
        }
    }

    internal static string? FindUniqueRunningExecutable()
    {
        using var currentProcess = Process.GetCurrentProcess();
        var processes = Process.GetProcessesByName("mouzi");
        try
        {
            return FindUniqueExecutablePath(processes, currentProcess.SessionId);
        }
        finally
        {
            foreach (var process in processes)
            {
                process.Dispose();
            }
        }
    }

    internal static bool IsUniqueRunningExecutable(string expectedPath) =>
        string.Equals(FindUniqueRunningExecutable(), expectedPath, StringComparison.OrdinalIgnoreCase);

    internal static string? FindUniqueExecutablePath(IEnumerable<Process> processes, int sessionId)
    {
        string? selectedPath = null;
        foreach (var process in processes)
        {
            try
            {
                if (RuleListProcesses.ContainsKey(process.Id) || process.SessionId != sessionId || process.HasExited)
                {
                    continue;
                }

                var module = process.MainModule;
                if (module is null)
                {
                    return null;
                }

                var version = module.FileVersionInfo;
                var productVersion = new Version(version.ProductMajorPart, version.ProductMinorPart, version.ProductBuildPart);
                if (productVersion < MinimumMouziVersion)
                {
                    continue;
                }

                var path = module.FileName;
                if (!File.Exists(path) || (selectedPath is not null
                    && !string.Equals(selectedPath, path, StringComparison.OrdinalIgnoreCase)))
                {
                    return null;
                }

                selectedPath = path;
            }
            catch (InvalidOperationException)
            {
                // The process has exited since it was enumerated.
            }
            catch (Exception error) when (error is Win32Exception or IOException or UnauthorizedAccessException)
            {
                // An inaccessible process cannot be ruled out as a second installation.
                return null;
            }
        }

        return selectedPath;
    }
}
