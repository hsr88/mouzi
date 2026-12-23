using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Mouzi.ExplorerExtension;

internal static class MouziProfile
{
    private const int SqliteOk = 0;
    private const int SqliteRow = 100;
    private const int SqliteOpenReadOnly = 0x00000001;
    private const string SqliteLibrary = "winsqlite3.dll";

    /// <summary>
    /// Read the language setting from the Mouzi profile database. Returns null if the database cannot be read.
    /// </summary>
    /// <param name="mouziExecutable"></param>
    /// <returns></returns>
    internal static string? ReadLanguage(string mouziExecutable)
    {
        try
        {
            var roamingAppData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
            var version = FileVersionInfo.GetVersionInfo(mouziExecutable).ProductVersion;
            if (string.IsNullOrEmpty(roamingAppData) || string.IsNullOrEmpty(version))
            {
                return null;
            }

            // Mirrors app_data_dir and database_path in Mouzi's Windows build.
            var profile = version.Contains("beta", StringComparison.Ordinal) ? "mouzi-beta" : "mouzi";
            return ReadLanguageFromDatabase(Path.Combine(roamingAppData, "mouzi", profile, "data", "mouzi.db"));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException
            or DllNotFoundException or EntryPointNotFoundException or BadImageFormatException)
        {
            return null;
        }
    }

    internal static string? ReadLanguageFromDatabase(string databasePath)
    {
        IntPtr database = IntPtr.Zero;
        IntPtr statement = IntPtr.Zero;
        try
        {
            // SQLite's default busy timeout is zero, so a busy profile falls back immediately.
            if (Open(databasePath, out database, SqliteOpenReadOnly, IntPtr.Zero) != SqliteOk
                || Prepare(database, "SELECT language FROM settings LIMIT 1", -1, out statement, IntPtr.Zero) != SqliteOk
                || Step(statement) != SqliteRow)
            {
                return null;
            }

            return Marshal.PtrToStringUTF8(ColumnText(statement, 0));
        }
        finally
        {
            if (statement != IntPtr.Zero)
            {
                _ = FinalizeStatement(statement);
            }
            if (database != IntPtr.Zero)
            {
                _ = Close(database);
            }
        }
    }

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_open_v2", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int Open([MarshalAs(UnmanagedType.LPUTF8Str)] string path, out IntPtr database, int flags, IntPtr vfs);

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_prepare_v2", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int Prepare(IntPtr database, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, int length, out IntPtr statement, IntPtr tail);

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_step", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int Step(IntPtr statement);

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_column_text", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern IntPtr ColumnText(IntPtr statement, int column);

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_finalize", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int FinalizeStatement(IntPtr statement);

    [DllImport(SqliteLibrary, EntryPoint = "sqlite3_close", CallingConvention = CallingConvention.Cdecl)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int Close(IntPtr database);
}
