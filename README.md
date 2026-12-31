# DoRelay

**A lightweight, local-first desktop planner for humans and AI agents, powered by MCP.**

DoRelay gives you one place to see what to do now, what comes next, and when to start each task. AI agents can read the same local plan and make authorized changes using the Model Context Protocol (MCP). The native desktop window does not load a WebView.

> **v0.1.0 — public source preview, Windows x64.** The source is available; prebuilt GitHub release assets are not included in this initial source publication. The stable-release target is v1.0.0.

## What it does

- See today's tasks and current priority, with untimed, point-time and interval schedules. The currently actionable task is highlighted inline; navigate week, month and year calendars and click a date to edit the day.
- Add, edit, move tasks between dates, complete, postpone, or choose a daily priority. Editing a task keeps its identity and supports undo.
- Press **Ctrl + Alt + Space** or click the tray icon to show/hide the dashboard.
- Receive local reminders; complete, snooze for the configured duration (5, 10, 15 or 30 minutes), or dismiss without marking a task done.
- Use the local Settings page for light/dark appearance, custom accent color (presets, hex and RGB), reduced motion, completed-task visibility, and default snooze duration; preferences save immediately and stay on the device. The neutral workspace and subtly tinted sidebar are native surfaces, not live desktop blur.
- Use a native Rust + Slint UI, a small Windows background host, and SQLite.
- Connect compatible AI clients through twelve stdio MCP tools, including agent onboarding, two planning prompts, and atomic batch creation/adjustments.
- Persist task revisions and detect stale updates; no external account, telemetry, or AI API key is needed by DoRelay itself.

## Build and run

Requirements: Windows x64, stable Rust with the MSVC toolchain, Microsoft C++ Build Tools and a Windows SDK. The first build downloads Rust dependencies. Python is optional for the test and dependency-notice scripts.

From a clean checkout:

```powershell
git clone https://github.com/Xiashano1/DoRelay.git
cd DoRelay
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
```

The build script runs core tests and a native GUI self-check, then creates `dist/v0.1.0/` containing `dorelay.exe`, `dorelay-mcp.exe`, licensing information and the Agent Skill. It refuses to overwrite an existing output directory; supply `-OutputName dev-YYYYMMDD-HHMMSS` for a separate development snapshot.

Alternatively, run `cargo build --locked --release --workspace` and find the executables in `target/release/`.

Double-click `dorelay.exe`. The frameless workspace has integrated minimize, maximize/restore and close buttons. Closing the panel hides it to the tray rather than stopping reminders. No installation or automatic startup is performed. Closing or hiding the dashboard releases its UI process while the tray host continues to manage reminders; choose **Exit DoRelay** from the system tray menu to stop them. A second launch shows the current instance. If the global shortcut is already in use, use the tray icon.

Software rendering is the default to avoid unnecessarily waking a discrete GPU. After exiting the active tray host, you can start `dorelay.exe --gpu` to try the optional native FemtoVG/OpenGL renderer, or `dorelay.exe --software` to explicitly use software rendering. Neither uses a WebView. The background host waits for Windows events and reminder deadlines; closing the panel releases the native rendering process. An open panel skips unchanged refresh ticks and duplicate IPC notifications, while week/month calendars read bounded task samples with exact counts rather than copying all archived tasks into UI memory.

## AI integration (MCP)

Use a client that can launch local stdio MCP servers. Point it at the **absolute path** to your own built `dorelay-mcp.exe`. Example JSON configuration (adapt to your client's format):

```json
{
  "mcpServers": {
    "dorelay": {
      "command": "C:\\path\\to\\DoRelay\\dist\\v0.1.0\\dorelay-mcp.exe",
      "args": []
    }
  }
}
```

For TOML-style clients:

```toml
[mcp_servers.dorelay]
command = 'C:\path\to\DoRelay\dist\v0.1.0\dorelay-mcp.exe'
```

The server advertises short initialization instructions, a read-only planning context and guide, and two standard MCP prompts (`plan_day`, `replan_day`). Clients that support Agent Skills can also load the included [DoRelay planner skill](skills/dorelay-planner/SKILL.md) using their own installation method. Connecting a server does not automatically install a skill or guarantee every host forwards instructions or prompts to its model.

### Tools

| Tool | Purpose |
| --- | --- |
| `get_planning_context` | Read local clock/timezone, selected date, paginated tasks, task and focus revisions, current/next/upcoming tasks, and planning rules. |
| `get_planning_guide` | Return the embedded Agent Skill without reading or changing tasks. |
| `list_tasks` | Read one local date's tasks and revisions. |
| `add_task` | Create one authorized local task. |
| `add_tasks_batch` | Atomically create 1–100 tasks on one date; optional request_id makes matching retries safe. |
| `update_task` | Edit one task with its fresh revision. |
| `update_tasks_batch` | Atomically adjust 1–100 different unfinished tasks; requires each fresh id and revision. |
| `set_task_done` | Complete or reopen a task with a fresh revision. |
| `snooze_task` | Postpone an unfinished task by a number of minutes from the local current time. |
| `get_next_task` | Read daily current, next, upcoming and pinned priorities plus focus_revision. |
| `set_focus_task` | Set an AI-designated daily priority with fresh task and focus revisions. |
| `clear_focus_task` | Clear a priority with the fresh focus revision and restore automatic ordering. |

A current task is an unfinished task on **today's local date** whose scheduled time has arrived, or that has no scheduled time. A valid ready priority wins; otherwise ready timed tasks are ordered by time then ID, followed by untimed tasks in insertion order. A future priority never makes the task current prematurely.

DoRelay uses YYYY-MM-DD dates and 24-hour HH:MM start/reminder times. A task can also have an optional HH:MM-HH:MM interval, returned as duration_minutes with the start time; there is no separate lock flag. AI clients should respect existing appointments, fixed tasks, and user authorization. Revision conflicts reject stale writes, and batch adjustment is all-or-nothing. Creation and adjustment batches are separate transactions. Read-only context is bounded to one explicitly requested date and at most 100 list results per page.

Example user requests:

- “What should I work on now? Don't change my plan.”
- “Move my unfinished afternoon tasks to after the meeting.”
- “Add these three tasks to today and make the first one the priority.”

DoRelay does not run a model, autonomously schedule model calls, or wake an AI client. Fetching an MCP prompt or guide never edits tasks. Client-side approval and user authorization remain necessary for changes. The MCP protocol has been exercised over real stdio; not every particular host's integration or skill-loading behavior has been verified.

## Data and privacy

Tasks use SQLite WAL in `%LOCALAPPDATA%\DoRelay\dorelay.sqlite3`. The GUI and MCP process share that database. Override it with an absolute `DORELAY_DB` path for both processes.

**Early internal-preview compatibility:** if the new default database does not exist and an old `%LOCALAPPDATA%\DayCue\daycue.sqlite3` file exists, DoRelay opens that existing file in place; it does not move, overwrite, or copy your old data. The previous `DAYCUE_DB` override is accepted as a lower-priority alias. If both default paths exist, the new one takes precedence; use an explicit override to select the other. Exit the old preview's tray host before launching DoRelay to get the new UI. Existing tasks and tool revisions are compatible; the event namespace remains backward-compatible on purpose.

DoRelay itself makes no network calls, sends no telemetry and needs no login. A connected MCP client receives the task data it requests and may send it to its AI provider. Connect only clients you trust. The app does not edit AI client configuration. Back up the database using SQLite's backup support or after exiting the GUI and disconnecting MCP clients; do not copy an active WAL database casually.

## Development and tests

The workspace separates its reusable Rust core, independent MCP server, and native desktop UI. Keep Cargo.lock and the core/MCP interface changes in source control; exclude generated executables, local build caches, temporary QA data and personal databases.

```powershell
cargo test --locked --release --workspace
cargo build --locked --release --workspace
python scripts/smoke_mcp.py dist/v0.1.0/dorelay-mcp.exe
python scripts/agent_onboarding.py dist/v0.1.0/dorelay-mcp.exe
```

The optional Windows flow and probe scripts use independent temporary databases, and the flow creates a separate, non-activated Windows desktop for opening the native window and testing reminders. The compatibility script supports old preview binaries when explicitly supplied. Python QA dependencies for Windows flow/probe include pywin32 and psutil; the screenshot script uses Pillow.

Experimental builds use separate `dist/dev-*` snapshot folders and do not increment the public product version for every change. DoRelay starts at v0.1.0 for the public preview, with v1.0.0 reserved for the stable release. No cross-device sync, AI scheduling service, or mobile client is included in this preview.

## License

The desktop application and the combined desktop distribution are **GPL-3.0-only**, using Slint's GPL option. The independent core and MCP crates, original Agent Skill, documentation and supporting scripts are **Apache-2.0**. See [LICENSE.md](LICENSE.md), [LICENSES](LICENSES/) and [THIRD_PARTY.md](THIRD_PARTY.md). System-installed fonts are referenced, not bundled. Dependencies retain their original licenses; a redistribution must include the corresponding source and appropriate notices.

---

## 中文简介

**DoRelay 是一款面向人和 AI 的本地原生待办与主线规划工具。** 它希望把“我现在应该做什么、下一件事是什么、几点要开始”变成一个随时可唤出的轻量面板。

- 不使用 WebView，Windows 托盘后台，按 Ctrl + Alt + 空格显示或收起。
- 到点自动弹出提醒，可完成、按设置推迟或仅确认提醒。
- 可以手动指定当天主线，当前任务在列表中高亮；MCP 上下文保留主线来源，未到时间的未来任务不会被提前高亮。
- 提供标准 MCP 工具、初始化指引、可读取的 Agent Skill 与规划提示。授权的 AI 可先读今天上下文、原子批量新增/调整任务，并确认实际保存状态。
- 本地 SQLite 存储，不需要订阅、云端账户或 API Key；MCP 客户端自身的模型调用仍取决于它的配置。
- 首次公开源码预览是 v0.1.0，而不是之前内部迭代的计数。构建方式、MCP 配置与许可证见上文。

连接 MCP 并不等于授权修改任务，DoRelay 不会自行唤醒 AI 或修改第三方 AI 配置。具有工具和提示支持的宿主可使用相关能力，但不同客户端的实际界面与 Skill 支持可能不同。
