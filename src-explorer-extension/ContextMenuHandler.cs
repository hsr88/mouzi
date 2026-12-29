using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;
using System.Text.Json;

namespace Mouzi.ExplorerExtension;

[ComVisible(true)]
[Guid(ClassId)]
[ClassInterface(ClassInterfaceType.None)]
[ComDefaultInterface(typeof(IContextMenu))]
public sealed class ContextMenuHandler : IShellExtInit, IContextMenu
{
    public const string ClassId = "e49e4d44-6f7a-4c62-9aa4-91ad154f4156";

    private const int S_OK = 0;
    private const int E_FAIL = unchecked((int)0x80004005);
    private const int E_NOTIMPL = unchecked((int)0x80004001);
    private const int E_INVALIDARG = unchecked((int)0x80070057);
    private const uint CmfDefaultOnly = 0x00000001;
    private const uint MfByPosition = 0x00000400;
    private const uint MfString = 0x00000000;
    private const uint MfGrayed = 0x00000001;
    private const uint MfPopup = 0x00000010;
    private const int RuleListTimeoutMilliseconds = 1000;
    private const uint MessageBoxError = 0x00000010;
    private const uint MessageBoxSetForeground = 0x00010000;

    // Set a locale such as "de", "fr", or "ja" to test the Explorer strings.
    // Leave this at null to use Mouzi's saved language.
    private const string? MenuLanguageOverride = null;

    private static readonly ConcurrentDictionary<string, (long LookupId, IReadOnlyList<string> RuleNames)>
        CachedRuleNames = new(StringComparer.OrdinalIgnoreCase);
    private static long _nextRuleLookupId;

    private uint _commandCount;
    private string? _mouziExecutable;
    private ExplorerStrings? _menuStrings;
    private IReadOnlyList<string> _selectedPaths = [];
    private IReadOnlyList<string> _menuRuleNames = [];

    [PreserveSig]
    public int Initialize(IntPtr folder, IntPtr dataObject, IntPtr classKey)
    {
        try
        {
            _selectedPaths = ReadSelectedPaths(dataObject);
            return _selectedPaths.Count > 0 ? S_OK : E_FAIL;
        }
        catch
        {
            _selectedPaths = [];
            return E_FAIL;
        }
    }

    [PreserveSig]
    public int QueryContextMenu(
        IntPtr menu,
        uint indexMenu,
        uint idCmdFirst,
        uint idCmdLast,
        uint flags)
    {
        if ((flags & CmfDefaultOnly) != 0)
        {
            return S_OK;
        }

        if (menu == IntPtr.Zero || idCmdFirst > idCmdLast)
        {
            return E_INVALIDARG;
        }

        _mouziExecutable = _selectedPaths.Count == 0
            ? null
            : MouziProcessResolver.FindUniqueRunningExecutable();
        if (_mouziExecutable is null)
        {
            _commandCount = 0;
            _menuRuleNames = [];
            return S_OK;
        }

        var ruleNames = LoadEnabledRuleNames(_mouziExecutable);
        if (ruleNames is null || !MouziProcessResolver.IsUniqueRunningExecutable(_mouziExecutable))
        {
            _commandCount = 0;
            _menuRuleNames = [];
            return S_OK;
        }

        var language = MenuLanguageOverride ?? MouziProfile.ReadLanguage(_mouziExecutable);
        var strings = _menuStrings = ExplorerStrings.ForLanguage(language);
        var menuItemCount = ruleNames.Count == 0
            ? 1UL
            : Math.Min((ulong)ruleNames.Count, (ulong)idCmdLast - idCmdFirst + 1);
        _menuRuleNames = ruleNames.Take((int)(ruleNames.Count == 0 ? 0 : menuItemCount)).ToArray();
        var submenu = NativeMethods.CreatePopupMenu();
        if (submenu == IntPtr.Zero)
        {
            return Marshal.GetHRForLastWin32Error();
        }

        if (menuItemCount == 1 && ruleNames.Count == 0)
        {
            if (!NativeMethods.AppendMenuW(
                    submenu,
                    MfString | MfGrayed,
                    new UIntPtr(idCmdFirst),
                    strings["noActiveRules"]))
            {
                NativeMethods.DestroyMenu(submenu);
                return Marshal.GetHRForLastWin32Error();
            }
            _commandCount = 0;
        }
        else
        {
            _commandCount = (uint)menuItemCount;
            for (uint index = 0; index < _commandCount; index++)
            {
                var label = EscapeMenuText(_menuRuleNames[(int)index]);
                if (!NativeMethods.AppendMenuW(
                        submenu,
                        MfString,
                        new UIntPtr(idCmdFirst + index),
                        label))
                {
                    NativeMethods.DestroyMenu(submenu);
                    _commandCount = 0;
                    return Marshal.GetHRForLastWin32Error();
                }
            }
        }

        var submenuId = new UIntPtr(unchecked((ulong)submenu.ToInt64()));
        if (!NativeMethods.InsertMenuW(
                menu,
                indexMenu,
                MfByPosition | MfPopup | MfString,
                submenuId,
                strings["applyRuleMenu"]))
        {
            NativeMethods.DestroyMenu(submenu);
            _commandCount = 0;
            return Marshal.GetHRForLastWin32Error();
        }

        // The low word is the number of command IDs consumed by this handler.
        return (int)menuItemCount;
    }

    [PreserveSig]
    public int InvokeCommand(IntPtr commandInfo)
    {
        if (commandInfo == IntPtr.Zero)
        {
            return E_INVALIDARG;
        }

        var info = Marshal.PtrToStructure<CommandInfo>(commandInfo);
        var verb = info.Verb.ToInt64();
        var commandIndex = (ulong)(verb & 0xffff);
        if ((verb >> 16) != 0 || commandIndex >= _commandCount || commandIndex >= (ulong)_menuRuleNames.Count)
        {
            return E_FAIL;
        }

        var ruleName = _menuRuleNames[(int)commandIndex];
        var selectedPaths = _selectedPaths.ToArray();
        var mouziExecutable = _mouziExecutable;
        if (mouziExecutable is null || _menuStrings is not { } strings
            || !MouziProcessResolver.IsUniqueRunningExecutable(mouziExecutable))
        {
            return S_OK;
        }

        _ = Task.Run(() => ApplyRuleAsync(mouziExecutable, ruleName, selectedPaths, strings));
        return S_OK;
    }

    private static IReadOnlyList<string> ReadSelectedPaths(IntPtr dataObjectPointer)
    {
        if (dataObjectPointer == IntPtr.Zero)
        {
            return [];
        }

        var dataObject = (System.Runtime.InteropServices.ComTypes.IDataObject)
            Marshal.GetObjectForIUnknown(dataObjectPointer);
        try
        {
            var format = new FORMATETC
            {
                cfFormat = 15, // CF_HDROP
                dwAspect = DVASPECT.DVASPECT_CONTENT,
                lindex = -1,
                tymed = TYMED.TYMED_HGLOBAL,
                ptd = IntPtr.Zero,
            };
            dataObject.GetData(ref format, out var medium);
            try
            {
                if (medium.unionmember == IntPtr.Zero)
                {
                    return [];
                }

                var fileCount = NativeMethods.DragQueryFileW(medium.unionmember, uint.MaxValue, null, 0);
                var paths = new List<string>(checked((int)fileCount));
                for (uint index = 0; index < fileCount; index++)
                {
                    var characterCount = NativeMethods.DragQueryFileW(medium.unionmember, index, null, 0);
                    if (characterCount == 0)
                    {
                        continue;
                    }

                    var buffer = new StringBuilder(checked((int)characterCount + 1));
                    var copiedCharacters = NativeMethods.DragQueryFileW(
                        medium.unionmember,
                        index,
                        buffer,
                        (uint)buffer.Capacity);
                    if (copiedCharacters > 0)
                    {
                        paths.Add(buffer.ToString());
                    }
                }

                return paths;
            }
            finally
            {
                NativeMethods.ReleaseStgMedium(ref medium);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(dataObject);
        }
    }

    private static async Task ApplyRuleAsync(
        string mouziExecutable,
        string ruleName,
        IReadOnlyList<string> selectedPaths,
        ExplorerStrings strings)
    {
        string? fileListPath = null;
        ProgressWindow? progress = null;
        string? errorMessage = null;
        try
        {
            if (selectedPaths.Count == 0 || !MouziProcessResolver.IsUniqueRunningExecutable(mouziExecutable))
            {
                return;
            }

            progress = ProgressWindow.Show(strings.GetLocalizedText("applyingRule", ruleName, selectedPaths.Count));
            fileListPath = Path.Combine(Path.GetTempPath(), $"mouzi-selection-{Guid.NewGuid():N}.json");
            var json = JsonSerializer.Serialize(selectedPaths);
            await File.WriteAllTextAsync(fileListPath, json, new UTF8Encoding(encoderShouldEmitUTF8Identifier: false))
                .ConfigureAwait(false);

            var startInfo = new ProcessStartInfo
            {
                FileName = mouziExecutable,
                WorkingDirectory = Path.GetDirectoryName(mouziExecutable)!,
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8,
                CreateNoWindow = true,
            };
            startInfo.ArgumentList.Add("--force-rule");
            startInfo.ArgumentList.Add(ruleName);
            startInfo.ArgumentList.Add("--files-from");
            startInfo.ArgumentList.Add(fileListPath);

            using var process = Process.Start(startInfo);
            if (process is null)
            {
                throw new InvalidOperationException(strings["couldNotStart"]);
            }

            var stdoutTask = process.StandardOutput.ReadToEndAsync();
            var stderrTask = process.StandardError.ReadToEndAsync();
            await process.WaitForExitAsync().ConfigureAwait(false);
            _ = await stdoutTask.ConfigureAwait(false);
            var stderr = await stderrTask.ConfigureAwait(false);

            if (process.ExitCode != 0)
            {
                var failedFiles = CountFailedFiles(stderr);
                errorMessage = failedFiles > 0
                    ? strings.GetLocalizedText("filesFailed", ruleName, failedFiles, selectedPaths.Count)
                    : WithDetails(strings.GetLocalizedText("ruleFailed", ruleName), stderr);
            }
        }
        catch (Exception error)
        {
            errorMessage = WithDetails(strings.GetLocalizedText("ruleFailed", ruleName), error.Message);
        }
        finally
        {
            if (fileListPath is not null)
            {
                try
                {
                    File.Delete(fileListPath);
                }
                catch
                {
                    // Best effort cleanup for the temporary selection list.
                }
            }

            if (progress is not null)
            {
                try
                {
                    await progress.CloseAsync().ConfigureAwait(false);
                }
                catch (Exception error)
                {
                    errorMessage ??= WithDetails(strings.GetLocalizedText("ruleFailed", ruleName), error.Message);
                }
            }
        }

        if (errorMessage is not null)
        {
            ShowError(errorMessage);
        }
    }

    private static int CountFailedFiles(string stderr) => stderr
        .Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
        .Count(line => line.StartsWith("mouzi: \"", StringComparison.Ordinal));

    private static string WithDetails(string message, string details) =>
        string.IsNullOrWhiteSpace(details) ? message : $"{message}\n\n{details.Trim()}";

    private static void ShowError(string message) => NativeMethods.MessageBoxW(
        IntPtr.Zero,
        message,
        "Mouzi",
        MessageBoxError | MessageBoxSetForeground);

    private static IReadOnlyList<string>? LoadEnabledRuleNames(string mouziExecutable)
    {
        var lookupId = Interlocked.Increment(ref _nextRuleLookupId);
        // Bound the menu's wait even if starting or terminating the process is slow.
        var ruleNamesTask = Task.Run(() => RunRuleListCommandAsync(mouziExecutable, lookupId));
        if (ruleNamesTask.Wait(RuleListTimeoutMilliseconds)
            && ruleNamesTask.Result is { TimedOut: false } result)
        {
            return result.RuleNames ?? [];
        }

        return CachedRuleNames.TryGetValue(mouziExecutable, out var cached) ? cached.RuleNames : null;
    }

    private static async Task<(IReadOnlyList<string>? RuleNames, bool TimedOut)> RunRuleListCommandAsync(
        string mouziExecutable, long lookupId)
    {
        var timedOut = false;
        try
        {
            var startInfo = new ProcessStartInfo
            {
                FileName = mouziExecutable,
                WorkingDirectory = Path.GetDirectoryName(mouziExecutable)!,
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8,
                CreateNoWindow = true,
            };
            startInfo.ArgumentList.Add("--list-rules");
            startInfo.ArgumentList.Add("--json");

            using var process = Process.Start(startInfo);
            if (process is null)
            {
                return (null, false);
            }

            MouziProcessResolver.TrackRuleListProcess(process);
            try
            {
                var outputTask = process.StandardOutput.ReadToEndAsync();
                var errorTask = process.StandardError.ReadToEndAsync();
                timedOut = !process.WaitForExit(RuleListTimeoutMilliseconds);
                if (timedOut)
                {
                    process.Kill(entireProcessTree: true);
                    return (null, true);
                }

                var output = await outputTask.ConfigureAwait(false);
                _ = await errorTask.ConfigureAwait(false);
                var ruleNames = process.ExitCode == 0 ? ParseEnabledRuleNames(output) : null;
                if (ruleNames is not null)
                {
                    var completedLookup = (lookupId, ruleNames);
                    // An older lookup can finish after a newer one has updated the cache.
                    CachedRuleNames.AddOrUpdate(mouziExecutable, completedLookup,
                        (_, cached) => cached.LookupId < lookupId ? completedLookup : cached);
                }

                return (ruleNames, false);
            }
            finally
            {
                await MouziProcessResolver.WaitForRuleListProcessExitAsync(process).ConfigureAwait(false);
            }
        }
        catch
        {
            return (null, timedOut);
        }
    }

    private static IReadOnlyList<string>? ParseEnabledRuleNames(string output)
    {
        using var document = JsonDocument.Parse(output);
        if (document.RootElement.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var names = new List<string>();
        var nameCounts = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var rule in document.RootElement.EnumerateArray())
        {
            if (!rule.TryGetProperty("name", out var name) || name.ValueKind != JsonValueKind.String)
            {
                continue;
            }

            var value = name.GetString();
            if (string.IsNullOrWhiteSpace(value))
            {
                continue;
            }

            if (rule.TryGetProperty("enabled", out var enabled) && enabled.ValueKind == JsonValueKind.True)
            {
                // A hidden trash rule can still share the name used by --force-rule.
                nameCounts[value] = nameCounts.GetValueOrDefault(value) + 1;
                var targetsTrash = rule.TryGetProperty("action", out var action)
                    && action.ValueKind == JsonValueKind.String
                    && action.ValueEquals("delete");
                if (!targetsTrash)
                {
                    names.Add(value);
                }
            }
        }

        // Hide names shared by multiple enabled rules.
        return names.Where(name => nameCounts[name] == 1).ToArray();
    }

    private static string EscapeMenuText(string value) => value.Replace("&", "&&");

    [PreserveSig]
    public int GetCommandString(
        UIntPtr commandId,
        uint flags,
        IntPtr reserved,
        IntPtr name,
        uint maxCharacters) => E_NOTIMPL;

    [StructLayout(LayoutKind.Sequential)]
    private struct CommandInfo
    {
        public uint Size;
        public uint Mask;
        public IntPtr Window;
        public IntPtr Verb;
        public IntPtr Parameters;
        public IntPtr Directory;
        public int Show;
        public uint HotKey;
        public IntPtr Icon;
    }
}

[ComVisible(true)]
[Guid("000214e8-0000-0000-c000-000000000046")]
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IShellExtInit
{
    [PreserveSig]
    int Initialize(IntPtr folder, IntPtr dataObject, IntPtr classKey);
}

[ComVisible(true)]
[Guid("000214e4-0000-0000-c000-000000000046")]
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IContextMenu
{
    [PreserveSig]
    int QueryContextMenu(
        IntPtr menu,
        uint indexMenu,
        uint idCmdFirst,
        uint idCmdLast,
        uint flags);

    [PreserveSig]
    int InvokeCommand(IntPtr commandInfo);

    [PreserveSig]
    int GetCommandString(
        UIntPtr commandId,
        uint flags,
        IntPtr reserved,
        IntPtr name,
        uint maxCharacters);
}

internal static class NativeMethods
{
    [DllImport("user32.dll", EntryPoint = "CreatePopupMenu", SetLastError = true)]
    internal static extern IntPtr CreatePopupMenu();

    [DllImport("user32.dll", EntryPoint = "AppendMenuW", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool AppendMenuW(
        IntPtr menu,
        uint flags,
        UIntPtr itemId,
        string itemText);

    [DllImport("user32.dll", EntryPoint = "InsertMenuW", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool InsertMenuW(
        IntPtr menu,
        uint position,
        uint flags,
        UIntPtr itemId,
        string itemText);

    [DllImport("user32.dll", EntryPoint = "DestroyMenu", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool DestroyMenu(IntPtr menu);

    [DllImport("shell32.dll", EntryPoint = "DragQueryFileW", CharSet = CharSet.Unicode)]
    internal static extern uint DragQueryFileW(
        IntPtr drop,
        uint fileIndex,
        StringBuilder? fileName,
        uint characters);

    [DllImport("ole32.dll", EntryPoint = "ReleaseStgMedium")]
    internal static extern void ReleaseStgMedium(ref STGMEDIUM medium);

    [DllImport("user32.dll", EntryPoint = "MessageBoxW", CharSet = CharSet.Unicode)]
    internal static extern int MessageBoxW(IntPtr window, string text, string caption, uint type);
}
