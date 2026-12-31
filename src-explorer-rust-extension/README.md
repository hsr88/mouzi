# Mouzi Explorer extension in Rust

This is the x64 Windows COM DLL for the classic file context menu.
It uses `IShellExtInit` and `IContextMenu`. Windows 11 may show it under
**Show more options**. Build with Rust and the MSVC toolchain. The DLL links
the C runtime statically and uses the Win32 APIs supplied by Windows 10 and 11.

## Behavior

- The handler finds the single compatible `mouzi.exe` path running in the
  current Windows session. Multiple processes at the same path count as one
  installation. It filters out its own CLI processes and checks again before
  invoking a rule. The minimum Mouzi product version is `0.3.0` and the CLI
  must support `--list-rules --json` and `--force-rule --files-from`.
- The submenu shows enabled rules in CLI order. Rules that send files to the
  Recycle Bin are hidden. All enabled rules count when excluding ambiguous
  names, including hidden Recycle Bin rules. The rule command uses the original
  name, including any ampersands.
- Each menu waits up to one second for `--list-rules --json`. A timeout uses
  the last successful result for that executable path or hides the submenu
  if there is no cached result. Every successful lookup can refresh the
  cache, including late results and empty lists. An explicit CLI error or
  an empty list shows a disabled item. The cache lives in the shell process.
- On a click, a worker fetches the complete rule list again and waits up to
  ten seconds. The selected rule must still be available in the Explorer menu
  and have the same action and destination as when the menu was built. A
  change, unavailable rule, timeout, or lookup error stops the operation and
  shows a message. A successful lookup refreshes the menu cache.
- The extension reads the current language from Mouzi's stable or beta SQLite
  profile in read-only mode. The DLL embeds 11 language packs for the menu,
  progress window, and error messages. English is the fallback.
- The full Explorer selection goes into one temporary UTF-8 JSON file.
  The handler starts `--force-rule` on a worker thread and deletes the file
  after the process exits. A Win32 marquee window is displayed while it runs.
  Failure messages come from the exit code and stderr. Success closes the
  window without a completion dialog.

The [CLI documentation](../README.md#list-rules-from-the-command-line) describes
the rule list used to populate the menu.

## Build and try it

The Windows NSIS installer offers the Explorer context menu as an optional
component. Run the installer again in maintenance mode to change the selection.
Automatic updates reuse the saved selection. The installer stores the DLL in a
versioned directory below Mouzi's installation directory and offers to restart
Explorer when an existing registration changes.

Run the following from this folder in 64-bit PowerShell. A manual Explorer
restart or sign-out is useful when switching DLL versions. The scripts can
request a restart explicitly with `-RestartExplorer`, which closes open
Explorer windows for the current session.

```powershell
cargo build --release --locked
.\install.ps1 -Action Install
```

The DLL is at `target/x86_64-pc-windows-msvc/release/mouzi_explorer_rust_extension.dll`.
Start the intended Mouzi installation and right-click one or more files. For
development, `.\rebuild-dev.ps1` builds and stages a debug DLL. Remove the
registration with `.\deregister-dev.ps1` or `.\install.ps1 -Action Remove`.

The scripts install each build into a versioned directory under
`%LOCALAPPDATA%\MouziExplorerRust` by default, register COM for the current user,
and notify Explorer. `-InstallDirectory` selects a different root. Pass the
same root when removing or restarting that installation. Locked old DLLs are
scheduled for cleanup at sign-in or retried on the next script run.

## Checks

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The automated checks exercise the COM factory, Explorer's Unicode file
selection data object, rule filtering, cache ordering, locale fallback and
the CLI selection file lifecycle. For a read-only smoke test of the built
DLL, set `MOUZI_EXPLORER_SMOKE_EXE` and `MOUZI_EXPLORER_SMOKE_DLL` to absolute
paths and run `cargo test --locked running_mouzi_supplies_the_classic_menu -- --ignored`
with that Mouzi executable already running in the same Windows session.
This loads the DLL and builds a Windows popup menu without registration.

For live testing, use disposable files with a known rule and check the first
and subsequent menu opens, the progress window, and the result of the rule.
