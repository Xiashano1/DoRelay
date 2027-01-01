# DoRelay

[简体中文](README.zh-CN.md) · [Windows downloads](https://github.com/Xiashano1/DoRelay/releases) · [Connect your AI](docs/MCP.md)

**A local Windows planner for the things you schedule and the things you do every day.** Give an AI client access to the same plan through MCP, or use DoRelay on its own. No account, embedded browser, or model API key is required by DoRelay.

![Daily habits with today's check-ins in the native Windows app; all entries are examples](docs/images/habits.png)

## Choose your download

Get the matching **Windows x64** files from [GitHub Releases](https://github.com/Xiashano1/DoRelay/releases).

| I want to… | Download |
| --- | --- |
| Use DoRelay every day | **`…-windows-x64.msi`**. Choose your install folder and whether to create a desktop shortcut. Open **DoRelay** from Start. |
| Try it without an install | **`…-windows-x64-portable.zip`**. Extract the **whole folder**, then run `dorelay.exe`. |
| Connect an AI without a desktop UI | **`…-mcp-windows-x64.zip`**. The installer and portable app already include this server; you do not need both. |
| Verify a download or rebuild it | **`SHA256SUMS.txt`** for hashes; **`…-corresponding-source.zip`** for the matching source, scripts and vendored Rust dependencies. |

This preview is **not code-signed**. Compare the download's hash (PowerShell: `Get-FileHash .\<downloaded-file> -Algorithm SHA256`) to the matching line in the release. If Windows reports a missing VCRUNTIME140.dll, use Microsoft's [official x64 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/). Do not switch off system protection.

## A first day with DoRelay

1. **Capture an idea.** Add it to the Inbox or a custom list. Without a date it stays out of your calendar. Add a date to schedule the same item, without making a copy.
2. **Plan a time.** Use Today for all-day items, start times, or blocks such as `09:30-10:15`. Browse your week, month or year without leaving the current view just to select a date. The current actionable task is highlighted inline.
3. **Check in on a habit.** Daily habits have their own checklist. Checking off a habit today does not complete tomorrow's entry. Archive a habit to stop showing it without losing its check-ins.
4. **Keep the list at hand.** Turn on the floating checklist in Settings. Drag its header to the left, right or top edge to dock it, drag an edge or corner to resize, and switch between Today and Daily. A pinned panel stays open; otherwise it retracts to a thin tab, or hides completely if you choose. Hover over its docked edge segment to bring it back.
5. **Close the window, not your reminders.** Press **Ctrl + Alt + Space** to show or hide the main panel. Closing the panel leaves the tray host running; choose **Quit DoRelay** in the tray to stop reminders completely.

To explore without touching your plans, run `dorelay.exe --demo`. Its sample workspace is in memory and resets on exit.

<img src="docs/images/drawer-en.png" width="330" alt="Floating Daily habits panel, pinned open with one of four sample habits completed">

### Inside the app

| Task lists | Appearance settings |
| --- | --- |
| ![Unscheduled tasks in a custom project list](docs/images/lists.png) | ![Native appearance settings, including font and scale](docs/images/settings.png) |

The screenshots show synthetic tasks rendered by DoRelay, not a personal account.

## Connect your AI

Use a client that can launch a **local stdio MCP server**. Set its command to the **absolute path** of `dorelay-mcp.exe`, with no arguments. There is nothing to install with npm, and the server does not open an HTTP port. A hosted chat cannot start a program on your PC merely from its file path.

Start read-only: **“Look at today's plan and daily habits. Tell me what's next; don't change anything.”** The server provides planning instructions, read tools, revision-aware writes and prompts. Have the client read the planning guide and preview proposed changes before you approve them. See the [step-by-step MCP guide](docs/MCP.md) for executable discovery, configuration examples and troubleshooting.

## Settings and data

- Language and theme follow Windows by default. Choose English, Simplified Chinese or Traditional Chinese, change the accent color or fonts, and adjust animation speed and hardware acceleration in Settings.
- Program files and user data are separate. The default database is `%LOCALAPPDATA%\DoRelay\dorelay.sqlite3`. Even the portable ZIP uses that per-user folder by default. Settings shows the active location and lets you change it; both the desktop app and MCP use the configured location.
- Before upgrading, quit DoRelay from the tray and stop any connected MCP process. Uninstall keeps your data by default; interactive removal of active data requires an explicit choice and confirmation. Independent backups are not removed.
- The app does not upload your plan. An AI client **may send the information it reads to its provider**. Connect only clients you trust. Checking for updates contacts GitHub; automatic checks are optional and off by default. Updates are not downloaded or installed automatically.

[Build from source](docs/BUILD.md) · [Release notes](https://github.com/Xiashano1/DoRelay/releases) · [Report an issue](https://github.com/Xiashano1/DoRelay/issues)

Built with Rust, Slint and SQLite. The combined desktop application is **GPL-3.0-only**. The independent core, MCP adapter, planning skill, documentation and original scripts are **Apache-2.0**. [Licenses](LICENSE.md) · [Third-party notices](THIRD_PARTY.md).
