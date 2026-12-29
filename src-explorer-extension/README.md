# Mouzi Explorer COM extension

This is a minimal 64-bit COM context-menu handler for Windows Explorer. It adds
an **Apply Mouzi rule** submenu to the classic file context menu and populates
it with enabled rule names returned by the running
`mouzi.exe --list-rules --json`. A name must identify exactly one enabled rule.
Rules that send files to the Recycle Bin (`delete`) are omitted. Enabled trash
rules still count when checking for duplicate names.
This requires a Mouzi build whose JSON output includes all rules.
Selecting a rule passes the selected files to
that same executable as a temporary UTF-8 JSON file through
`--force-rule <name> --files-from <file>`. The list is removed when processing exits. Explorer does
show an indeterminate progress window during processing. On a per-file failure
it displays the number of failed files; successful processing closes the
progress window without a completion message. Mouzi's stderr output and
nonzero exit code supply that result.

The handler implements the Shell `IShellExtInit` and `IContextMenu` interfaces
and is hosted by the .NET COM host generated during build. On Windows 11, the
classic handler may appear under **Show more options**.

## Requirements

- 64-bit Windows 10 or 11.
- .NET 10 SDK (x64) for building and .NET 10 Desktop Runtime (x64) for running
  the registered COM extension.
- A standalone Mouzi 0.3.0 or later build, which includes `--list-rules --json`
  and `--force-rule --files-from`. Run Mouzi once to initialize or migrate the
  profile before applying rules from Explorer.

The extension considers compatible `mouzi.exe` processes in Explorer's Windows
session. Multiple processes from the same executable path count as one
installation. The submenu is available only when exactly one compatible path
can be resolved. If both stable and beta installations are running in the same
session, close one before using the submenu. The extension rechecks the path
before applying a rule.

The NSIS Windows installer offers the optional Explorer context menu. Run the
same installer again and choose to add/reinstall components to enable or disable
the extension later. Automatic updates retain the saved selection.

The installer checks for the x64 .NET 10 Desktop Runtime and downloads the
Microsoft-signed runtime when necessary during an interactive installation.
The extension is registered for the current Windows user. It is installed in
a versioned directory below Mouzi's installation directory, so an update can
complete while Explorer is still using the previous version. The installer
notifies Explorer of the registration change and offers to restart it when an
existing registration changes. The installer attempts to schedule cleanup of
locked old files for the next sign-in. If the files remain locked or scheduling
fails, a subsequent installer run retries the cleanup.

The scripts below register and unregister the extension for development.

## Language

When Explorer builds the submenu, the extension reads `settings.language` from
Mouzi's profile database in read-only mode. It uses the profile of the running
`mouzi.exe`, including the separate profile for beta builds. Menu labels,
progress messages and errors use the extension's embedded `Locales/*.json`
files. English is used if the profile or its selected language is unavailable.
Rule names are displayed as saved in Mouzi.

## Build

Run the development script from a 64-bit PowerShell session:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\rebuild-dev.ps1
```

The script stops Explorer to release the previous in-process DLL, builds the
x64 COM host, registers the COM class and menu entry for the current user, then
starts Explorer again.
It also restarts Explorer if the build or registration fails.

When run from elevated PowerShell, both development scripts retain the desktop
shell's unelevated access token before stopping Explorer and use that token for
the restart. A failed token capture aborts before stopping the existing shell.
From an unelevated session, the scripts can restart Explorer directly.
They verify that the original Explorer processes have exited. If Windows
restarts Explorer automatically, the rebuild checks that its output files are
available before compiling the extension.

Start the intended compatible Mouzi build in the current Windows session
before using the context menu. The extension resolves the running executable's
path at runtime.

To remove the development registration, run this from a 64-bit
PowerShell session:

```powershell
.\deregister-dev.ps1
```

This removes the current-user menu entry and COM class registration directly
from the registry and restarts Explorer.

Explorer waits up to one second for each rule lookup. The extension keeps the
last successful list per Mouzi executable path in memory. On timeout, it uses
that list or omits the submenu if no list has been cached yet. A lookup that
finishes successfully after the menu timeout can still update the cache for
the next menu. A successful empty list replaces the cached list. If lookup
returns an error before the timeout or the available list is empty, the submenu
displays a disabled **No active rules available** item in the selected language.
To debug managed code, open the context menu and attach Visual Studio to the
64-bit `explorer.exe` process. Shell extensions run inside Explorer, so keep this
placeholder isolated to a development account or VM while iterating.
