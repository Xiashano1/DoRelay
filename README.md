<div align="center">

# DoRelay

**Your day, guided by you and your AI.**

A lightweight, local-first Windows planner that turns AI-generated plans into real tasks, calendar entries and timely desktop reminders.

[简体中文](README.zh-CN.md) · [Download](https://github.com/Xiashano1/DoRelay/releases) · [MCP setup](docs/MCP.md) · [License](LICENSE.md)

</div>

![DoRelay Today — the current task is highlighted inline; time ranges and regular tasks stay in one list](docs/images/today.png)

## What makes DoRelay different?

- **A real desktop planner.** A native Rust + Slint window, not a browser wrapper or WebView. Press **Ctrl + Alt + Space** to open or hide it.
- **One shared plan.** Schedule all-day tasks, start times and time blocks. Navigate day, week, month and year views; complete, reschedule or undo edits.
- **Know what to do now.** The next actionable task is highlighted directly in the list. An AI or the user can set today's priority; future tasks cannot become current before their scheduled time.
- **Reminders that stay local.** A small Windows tray host keeps reminders running after the main window closes.
- **Connect your own AI.** The included native MCP server exposes 12 tools, structured planning context, a reusable planning skill and two prompts. No Node.js, npm, Python, separate AI API key or cloud service is required to run DoRelay.
- **Your data, on your device.** SQLite storage, revision-safe edits and atomic batches. The app does not run a model or send telemetry.

## Download and start

Get the Windows x64 files from [Releases](https://github.com/Xiashano1/DoRelay/releases).

| Package | Choose this if... |
| --- | --- |
| `DoRelay-v0.2.0-windows-x64.msi` | You want a normal Windows installation, Start menu shortcut and uninstall entry. No administrator privileges are intended for the per-user install. |
| `DoRelay-v0.2.0-windows-x64-portable.zip` | You want to extract the folder and run the app without installing it. |
| `DoRelay-v0.2.0-mcp-windows-x64.zip` | You only want the native MCP server and its planning guide. The desktop app is still needed for desktop reminders. |
| `SHA256SUMS.txt` | You want to check the downloaded files. |
| `DoRelay-v0.2.0-corresponding-source.zip` | You want the matching source and vendored Rust dependencies for this binary release. |

**Install:** run the MSI, then open DoRelay from the Start menu. **Portable:** extract the entire ZIP to a folder you control, then double-click `dorelay.exe`. The current UI is in Simplified Chinese; English project and setup instructions are provided.

The executables use the standard Microsoft Visual C++ x64 runtime. If Windows reports a missing VCRUNTIME140.dll, install the [official Microsoft Visual C++ Redistributable (x64)](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/).

The packages are unsigned previews. Windows may display a publisher warning; verify the repository and SHA-256 before deciding whether to trust a download. Do not disable system protection.

Closing the window keeps reminders active in the tray. To fully exit, right-click the DoRelay tray icon and choose **退出 DoRelay**. Quit old tray hosts and disconnect MCP clients before upgrading. Uninstalling the application does not delete the separate local task database.

## See the workspace

| Day planning in dark mode | Weekly overview |
| --- | --- |
| ![Dark mode](docs/images/dark.png) | ![Weekly overview](docs/images/week.png) |
| **Month calendar** | **Year overview** |
| ![Month calendar](docs/images/month.png) | ![Year overview](docs/images/year.png) |

![Settings — light/dark, custom accent color, reduced motion and reminder preferences](docs/images/settings.png)

All screenshots come from the native application using sample tasks, not personal data.

## Connect an AI in three steps

1. Install or extract DoRelay. Locate `dorelay-mcp.exe`. It is already a native executable; **no npm or npx install** is needed.
2. Add it as a **local stdio MCP server** in your AI client. For a standard installation, the path is under `%LOCALAPPDATA%\Programs\DoRelay`. For portable use, point to its extracted folder.
3. Start with a read-only request: “Read my plan for today and tell me what I should do next. Do not change anything.” Then explicitly approve the changes you want.

Example for the Codex CLI (PowerShell, with the standard installation path):

```powershell
$mcp = Join-Path $env:LOCALAPPDATA 'Programs\DoRelay\dorelay-mcp.exe'
Test-Path $mcp
codex mcp add dorelay -- "$mcp"
codex mcp list
```

See the [complete MCP guide](docs/MCP.md) for Codex, Antigravity, Claude Code, generic MCP configuration, copyable AI instructions, and troubleshooting. It also explains how to use the bundled [planning skill](skills/dorelay-planner/SKILL.md). Clients must actually support launching a **local stdio** process; a hosted-only web client cannot run a Windows executable merely from its path.

## Architecture and performance

```
User / AI client
    |                    |
    | native UI          | JSON-RPC over stdio
    v                    v
DoRelay desktop      dorelay-mcp.exe
    |                    |
    +-------- SQLite ----+
    |
Windows tray host / reminders
```

The Windows host waits for events and reminder deadlines, rather than continuously rendering an invisible window. The GUI process starts on demand and closes when hidden; calendar summaries are bounded and unchanged refresh ticks are skipped. The software renderer is the default to avoid unnecessarily waking a discrete GPU. Optional `--gpu` uses the native OpenGL renderer; neither mode uses a WebView.

On one Windows x64 development machine, the previous optimization snapshot measured approximately 11 MiB resident memory with the panel closed and 223 MiB for host + visible software-rendered panel. Measurements depend on fonts, drivers and data; these are not universal specifications.

## Data and privacy

Tasks and preferences are stored in SQLite under `%LOCALAPPDATA%\DoRelay\dorelay.sqlite3`. The portable edition needs no installation, but uses this same per-user data folder by default. Both GUI and MCP can instead use the same absolute `DORELAY_DB` environment variable. Earlier DayCue preview data is used in place only if the new database does not exist; no database is automatically overwritten or moved.

DoRelay itself does not upload your plans. A connected AI client may send requested task information to its own provider. Connect only a client you trust, review write requests, and do not expose the database or local MCP process to the public internet.

## Build from source

Windows x64, stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK are required to build. Python is needed for packaging and optional QA; end users do **not** need it.

```powershell
git clone https://github.com/Xiashano1/DoRelay.git
cd DoRelay
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
```

The script runs tests and a native self-check, then builds to `dist/v0.2.0`. Use `-OutputName dev-YYYYMMDD-HHMMSS` for a separate snapshot; the script never overwrites an existing output directory.

See [build and packaging details](docs/BUILD.md) for building the MSI and ZIPs, verification and offline corresponding-source builds.

## License

The combined desktop app is **GPL-3.0-only**. The independent core, MCP adapter, planning skill, documentation and original scripts are **Apache-2.0**; dependencies retain their own terms. See [LICENSE.md](LICENSE.md), [LICENSES](LICENSES/) and [THIRD_PARTY.md](THIRD_PARTY.md). System fonts are referenced, not bundled.

DoRelay is an early public preview for Windows x64, not a finished v1.0 product. Feedback and bug reports are welcome in [Issues](https://github.com/Xiashano1/DoRelay/issues).
