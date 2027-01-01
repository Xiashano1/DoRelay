# Connect DoRelay to an AI client

[中文教程](MCP.zh-CN.md) · [Home](https://github.com/Xiashano1/DoRelay)

## 1. Get the executable

Download a Windows x64 installation or portable package from [Releases](https://github.com/Xiashano1/DoRelay/releases). Both include `dorelay-mcp.exe`. The standalone MCP ZIP includes just the server, docs and planning skill. DoRelay implements **local MCP stdio** with Rust; no npm, npx, Node.js, Python, HTTP port, API key or additional AI subscription is required by the server itself.

The AI client launches it as a subprocess, communicating on stdin/stdout. Do not double-click the MCP exe to look for a window. The separate `dorelay.exe` is responsible for the GUI and notifications.

Find the absolute executable path. A default MSI installation uses `%LOCALAPPDATA%\Programs\DoRelay\dorelay-mcp.exe`; for a portable folder choose its real location. In PowerShell:

```powershell
$dir = Get-ItemPropertyValue 'HKCU:\Software\DoRelay\Installer' InstallDir -ErrorAction SilentlyContinue
if (-not $dir) { $dir = Join-Path $env:LOCALAPPDATA 'Programs\DoRelay' }
$mcp = Join-Path $dir 'dorelay-mcp.exe'
Test-Path $mcp
# or: $mcp = 'C:\Tools\DoRelay\dorelay-mcp.exe'
```

## 2. Add the server to your preferred host

### Codex CLI or local Codex configuration

```powershell
codex mcp add dorelay -- "$mcp"
codex mcp list
```

Alternatively add this to the existing Codex TOML configuration, using your actual absolute path. Do not overwrite unrelated servers:

```toml
[mcp_servers.dorelay]
command = 'C:\Tools\DoRelay\dorelay-mcp.exe'
args = []
```

Restart the client session if needed. See the [official Codex MCP guide](https://developers.openai.com/codex/mcp).

### Antigravity

Open its MCP Servers settings and use the local stdio configuration file (the current UI offers **Copy Config File Path**). Merge the JSON entry below into the existing `mcpServers` object. Reload the client and check the connection status. See [official Antigravity MCP documentation](https://antigravity.google/docs/mcp/).

### Claude Code

```powershell
claude mcp add --transport stdio --scope user dorelay -- "$mcp"
claude mcp list
```

Use local scope instead of user scope if you want it only for the current project. See [Claude Code MCP docs](https://code.claude.com/docs/en/mcp).

### Other local clients and agent harnesses

For an app that accepts a  standard `mcpServers` JSON object (including compatible DeepSeek-based harnesses), merge this entry, replacing the path:

```json
{
  "mcpServers": {
    "dorelay": {
      "command": "C:\\Tools\\DoRelay\\dorelay-mcp.exe",
      "args": []
    }
  }
}
```

The client may use a different settings location or wrapper key. Consult its own documentation. DoRelay supports the [standard stdio transport](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports), not a remote HTTP endpoint. Hosted-only web chat cannot access a local Windows executable by entering a path. The server does not expose a network port.

### A copyable request for your AI

> Please set up DoRelay from https://github.com/Xiashano1/DoRelay/releases on this Windows x64 computer. Download the official portable ZIP, verify it against SHA256SUMS.txt, and extract it into a folder I choose. Do not bypass security warnings or overwrite existing settings. Locate dorelay-mcp.exe and show me the exact configuration for this client's local stdio MCP support. After I approve that configuration, connect it and list the tools supported by the installed version. First call get_planning_context read-only; do not create or modify tasks without my permission.

## 3. Verify and begin

Ask your AI:

- “Read my current local date, time and today's tasks. **Do not change anything.**”
- “What is my current priority task?”
- “Propose a schedule for this afternoon, but wait for my approval.”
- After you approve: “Add these three tasks for today and mark the first as the main priority. Confirm they were saved.”

The server supplies initialization instructions, read-only guide and planning context, and `plan_day` and `replan_day` prompts. For hosts that support Agent Skills, install or load [`skills/dorelay-planner/SKILL.md`](../skills/dorelay-planner/SKILL.md) following their instructions. The guide is also available through `get_planning_guide` without installing a skill; skill installation is optional. Connecting MCP alone does not authorize changes or guarantee that every host forwards all instructions to its model.

| Tool | Purpose |
| --- | --- |
| `get_planning_context` | Local clock/timezone, selected date, paginated tasks, focus/revisions, rules |
| `get_planning_guide` | Embedded read-only Agent Skill |
| `list_tasks` | Read tasks on a specific date |
| `get_next_task` | Current, next, upcoming and pinned tasks |
| `add_task` | Add one authorized task |
| `add_tasks_batch` | Atomically create 1–100 tasks, optional idempotency key |
| `update_task` | Edit by fresh id/revision |
| `update_tasks_batch` | Atomically adjust 1–100 unfinished tasks |
| `set_task_done` | Complete or reopen a task |
| `snooze_task` | Postpone a task |
| `set_focus_task` | Set daily priority with fresh revisions |
| `clear_focus_task` | Clear priority and restore automatic ordering |

Read fresh revisions before changing a task. A future timed task is not current before its scheduled start. A time range belongs to its starting date; an overnight end time is supported.

## Troubleshooting / privacy

- **Missing VCRUNTIME140.dll:** install the [official Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/).
- **Connection fails:** check the executable path, extract all files, restart the client, and confirm it runs on the same Windows computer. An unsigned executable may need your own trust decision, not disabled security settings.
- **AI and UI show different tasks:** start them under the same Windows user or configure both processes with precisely the same absolute `DORELAY_DB` environment variable. By default they share a per-user SQLite database. A portable package also uses this data location.
- **No popup:** the MCP server alone is not the tray host. Run `dorelay.exe` and leave the tray host active; check the task has a scheduled start and is unfinished.
- **Unexpected changes:** revoke/disable the MCP connection in the AI client and inspect the tasks. Only use trusted clients and review write approvals. The server is local, but AI providers may receive content read by their clients. It does not itself call any model or upload data. No automatic client configuration, automatic server installation, secret collection, network listener or credential is required.

### Lists (v0.3.0)

| Tool | Purpose |
| --- | --- |
| `get_task_lists` | Read list IDs, names, pending and total counts |
| `get_list_items` | Read paginated items in one list, including undated tasks and notes |
| `create_task_list` | Create a custom list |
| `rename_task_list` | Rename a custom list using its revision |
| `remove_task_list` | Remove list, preserve all tasks in Inbox |
| `add_list_item` | Create a dated or unscheduled item with notes |
| `update_list_item` | Edit or move item using fresh task revision |
| `delete_list_item` | Delete one task only with explicit authorization |

## Daily habits

Recurring routines are separate from calendar tasks. Use `list_daily_habits` (local date, paginated) and `set_habit_done` (id, date, revision, done). New local days start unchecked; older check-ins persist. Manage definitions with `list_habit_definitions`, `create_habit`, `rename_habit` and `set_habit_archived`. `get_habit_history` reads only recorded dates in the requested inclusive range (up to 366 days). No npm or scheduler is needed.
