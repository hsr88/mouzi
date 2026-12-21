using System.ComponentModel;
using System.Diagnostics;
using System.Reflection;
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
    private const int RuleListTimeoutMilliseconds = 3000;
    private const uint MessageBoxError = 0x00000010;
    private const uint MessageBoxSetForeground = 0x00010000;
    private static readonly Version MinimumMouziVersion = new(0, 3, 0);

    // Set a locale such as "de", "fr", or "ja" to test the Explorer strings.
    // Leave this at null to use Mouzi's saved language.
    private const string? MenuLanguageOverride = null;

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

        _mouziExecutable = GetMouziExecutablePath();
        if (_mouziExecutable is null
            || _selectedPaths.Count == 0
            || !IsMouziRunning(_mouziExecutable))
        {
            _commandCount = 0;
            _menuRuleNames = [];
            return S_OK;
        }

        var ruleNames = LoadEnabledRuleNames(_mouziExecutable);
        if (!IsMouziRunning(_mouziExecutable))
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
        if (mouziExecutable is null || _menuStrings is not { } strings || !IsMouziRunning(mouziExecutable))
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
        try
        {
            if (selectedPaths.Count == 0 || !IsMouziRunning(mouziExecutable))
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

            await progress.CloseAsync().ConfigureAwait(false);
            progress = null;

            if (process.ExitCode != 0)
            {
                var failedFiles = CountFailedFiles(stderr);
                var message = failedFiles > 0
                    ? strings.GetLocalizedText("filesFailed", ruleName, failedFiles, selectedPaths.Count)
                    : WithDetails(strings.GetLocalizedText("ruleFailed", ruleName), stderr);
                ShowError(message);
            }
        }
        catch (Exception error)
        {
            if (progress is not null)
            {
                await progress.CloseAsync().ConfigureAwait(false);
                progress = null;
            }
            ShowError(WithDetails(strings.GetLocalizedText("ruleFailed", ruleName), error.Message));
        }
        finally
        {
            if (progress is not null)
            {
                await progress.CloseAsync().ConfigureAwait(false);
            }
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

    private static string? GetMouziExecutablePath()
    {
        var extensionDirectory = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
        if (string.IsNullOrEmpty(extensionDirectory))
        {
            return null;
        }

        var mouziExecutable = Path.Combine(extensionDirectory, "mouzi.exe");
        try
        {
            return File.Exists(mouziExecutable) && SupportsRuleCommands(FileVersionInfo.GetVersionInfo(mouziExecutable))
                ? mouziExecutable
                : null;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or Win32Exception)
        {
            return null;
        }
    }

    private static bool IsMouziRunning(string mouziExecutable)
    {
        var processName = Path.GetFileNameWithoutExtension(mouziExecutable);
        var processes = Process.GetProcessesByName(processName);
        try
        {
            // The running app may be installed in a different directory than the adjacent CLI copy.
            foreach (var process in processes)
            {
                try
                {
                    if (process.MainModule?.FileVersionInfo is { } version && SupportsRuleCommands(version))
                    {
                        return true;
                    }
                }
                catch (Exception error) when (error is InvalidOperationException or Win32Exception)
                {
                    // The process may have exited or may be inaccessible.
                }
            }
            return false;
        }
        finally
        {
            foreach (var process in processes)
            {
                process.Dispose();
            }
        }
    }

    private static bool SupportsRuleCommands(FileVersionInfo version) =>
        new Version(version.ProductMajorPart, version.ProductMinorPart, version.ProductBuildPart) >= MinimumMouziVersion;

    private static IReadOnlyList<string> LoadEnabledRuleNames(string mouziExecutable)
    {
        var extensionDirectory = Path.GetDirectoryName(mouziExecutable)!;

        try
        {
            var startInfo = new ProcessStartInfo
            {
                FileName = mouziExecutable,
                WorkingDirectory = extensionDirectory,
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
                return [];
            }

            var outputTask = process.StandardOutput.ReadToEndAsync();
            var errorTask = process.StandardError.ReadToEndAsync();
            if (!process.WaitForExit(RuleListTimeoutMilliseconds))
            {
                process.Kill(entireProcessTree: true);
                process.WaitForExit();
                return [];
            }

            var output = outputTask.GetAwaiter().GetResult();
            _ = errorTask.GetAwaiter().GetResult();
            if (process.ExitCode != 0)
            {
                return [];
            }

            using var document = JsonDocument.Parse(output);
            if (document.RootElement.ValueKind != JsonValueKind.Array)
            {
                return [];
            }

            var names = new List<string>();
            foreach (var rule in document.RootElement.EnumerateArray())
            {
                if (!rule.TryGetProperty("enabled", out var enabled)
                    || enabled.ValueKind != JsonValueKind.True
                    || !rule.TryGetProperty("name", out var name)
                    || name.ValueKind != JsonValueKind.String)
                {
                    continue;
                }

                var value = name.GetString();
                if (!string.IsNullOrWhiteSpace(value))
                {
                    names.Add(value);
                }
            }

            return names;
        }
        catch
        {
            return [];
        }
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
