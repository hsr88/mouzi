# Mouzi 0.3.1 • Store package 1.3.1.0 • 2026-12-27

This update reduces memory use when Mouzi runs in the Windows system tray. Closing the tray panel and Settings releases WebView2. Folder monitoring and scheduled organization continue in the native process. The next click reloads the interface.

For certification, open Mouzi, add a temporary folder, and save a move rule for TXT files. Close Settings and the tray panel, then create a TXT file in the folder. After the configured delay, reopen Settings from the tray, check History and try Undo. Choose Quit from the tray to exit. No sign-in is required.

The full-trust desktop process watches folders chosen by the user, applies local rules and keeps an undo history. Startup is optional and disabled by default. Microsoft Store handles updates. This package has a separate profile and no external payment or donation controls.
