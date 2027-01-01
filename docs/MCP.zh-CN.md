# DoRelay MCP 接入教程

[English](MCP.md) · [返回首页](https://github.com/Xiashano1/DoRelay/blob/main/README.zh-CN.md)

## 第一步：拿到原生 MCP 服务

从 [GitHub Releases](https://github.com/Xiashano1/DoRelay/releases) 下载安装版或免安装版，其中都包含 `dorelay-mcp.exe`。也可以只下载独立 MCP 压缩包。

**不需要 npm、npx、Node.js 或 Python，不需要额外的 DoRelay API Key。** DoRelay 的 MCP 服务用 Rust 编译，通过标准输入输出（stdio）和本地 AI 客户端通信。AI 客户端会自动启动服务器；直接双击 MCP exe 不会打开界面。界面和到点提醒由单独的 `dorelay.exe` 托盘程序负责。

安装版默认路径：`%LOCALAPPDATA%\Programs\DoRelay\dorelay-mcp.exe`。免安装版则使用实际解压后的路径。

在 PowerShell 中测试路径：

```powershell
$dir = Get-ItemPropertyValue 'HKCU:\Software\DoRelay\Installer' InstallDir -ErrorAction SilentlyContinue
if (-not $dir) { $dir = Join-Path $env:LOCALAPPDATA 'Programs\DoRelay' }
$mcp = Join-Path $dir 'dorelay-mcp.exe'
Test-Path $mcp
# 免安装版示例：$mcp = 'C:\Tools\DoRelay\dorelay-mcp.exe'
```

## 第二步：接入你使用的 AI

### Codex CLI / 本地 Codex 配置

```powershell
codex mcp add dorelay -- "$mcp"
codex mcp list
```

也可以手动将下面内容合并到原来的 Codex TOML 配置文件中（将路径替换为真实路径，保留其他服务器）。

```toml
[mcp_servers.dorelay]
command = 'C:\Tools\DoRelay\dorelay-mcp.exe'
args = []
```

需要时重新打开 AI 会话，确认 MCP 工具已加载。参考 [Codex 官方 MCP 文档](https://developers.openai.com/codex/mcp)。

### Google Antigravity

打开 MCP Servers 设置，进入本地 stdio 配置文件（当前版本提供 Copy Config File Path）。把下方通用 JSON 的 `dorelay` 项合并到现有的 `mcpServers`，重新加载并检查连接状态。参考 [Antigravity 官方 MCP 文档](https://antigravity.google/docs/mcp/)。

### Claude Code

```powershell
claude mcp add --transport stdio --scope user dorelay -- "$mcp"
claude mcp list
```

仅用于当前项目时可选择 local scope。参考 [Claude Code 官方 MCP 文档](https://code.claude.com/docs/en/mcp)。

### DeepSeek、Harness 以及其他 AI 客户端

只要宿主支持在本机启动 stdio MCP 服务器，就可以尝试接入。模型名称本身不代表它支持 MCP。不同客户端的配置位置可能不同，通用 JSON 如下：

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

替换为真实的 exe 绝对路径；JSON 的 Windows 反斜杠要写成双反斜杠。不要覆盖已有的 MCP 配置。

DoRelay 实现的是[本地 stdio MCP](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)，不是远程 HTTP 服务。纯云端网页不能只凭电脑上的路径直接运行 exe。请使用支持本地 MCP 的客户端，不要为了接入而直接公开本机数据库或服务器。

## 直接把这段话交给 AI

> 请从 https://github.com/Xiashano1/DoRelay/releases 帮我在本机 Windows x64 安装 DoRelay。下载官方便携包，核对 SHA256SUMS.txt，将文件解压到我指定的文件夹，不要绕过系统安全提示或覆盖其他配置。找到 dorelay-mcp.exe，按当前客户端支持的本地 stdio MCP 格式给我展示配置，待我确认后再应用。列出已安装版本实际提供的工具，先调用 get_planning_context 只读读取今天的任务，未经授权不要创建或修改任何任务。

## 第三步：让 AI 开始协助你

例如：

- “读取我的今天任务和当前时间，告诉我现在应该干什么，不要修改任何任务。”
- “帮我设计下午的时间安排，先给我看草案。”
- “我确认这个安排，帮我批量添加，并把第一件事设置为主线。”
- “今天临时有事，读取未完成任务并提出新的计划，等我批准后再更新。”

MCP 在初始化时提供说明、规划上下文，以及 `plan_day`、`replan_day` 提示。支持 Agent Skill 的客户端可以按自己的 Skill 安装方式加载 [规划 Skill](../skills/dorelay-planner/SKILL.md)。也可以直接调用 `get_planning_guide` 读取内置指引，不需要额外安装 Skill。接入并不等于授权写操作，也不保证每一个宿主都会把初始化说明完整转交给模型。

### 日程和清单工具（共 20 个，另有 7 个习惯工具见下文）

| 工具 | 功能 |
| --- | --- |
| `get_planning_context` | 当前本地时间、时区、指定日期任务与主线状态 |
| `get_planning_guide` | 只读读取内置规划 Skill |
| `list_tasks` | 查询某一天的任务 |
| `get_next_task` | 读取当前、下一件、未来与已指定主线的任务 |
| `add_task` | 新建一项授权任务 |
| `add_tasks_batch` | 原子批量新增 1–100 项，支持幂等请求 |
| `update_task` | 按当前 ID 和版本修改任务 |
| `update_tasks_batch` | 原子批量调整 1–100 项未完成任务 |
| `set_task_done` | 完成或恢复任务 |
| `snooze_task` | 推迟任务 |
| `set_focus_task` | 指定当天主线 |
| `clear_focus_task` | 清空主线，恢复自动排序 |

修改前应先读取最新 revision，避免覆盖其他操作。晚于当前时间的定时任务不会提前高亮；时间区间支持跨午夜，并归属开始日期。

## 常见问题

- **缺少 VCRUNTIME140.dll**：安装[微软官方 Visual C++ x64 运行库](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)。
- **MCP 连不上**：检查完整 exe 路径、是否完整解压、是否在同一台 Windows 机器运行，重新加载客户端。不要为了运行未知发布者软件而关闭系统保护。
- **AI 和界面看到不同任务**：确保运行于同一 Windows 用户，或二者都使用完全相同的绝对 `DORELAY_DB` 路径。免安装版默认也共用本地数据库。
- **只有 MCP 没提醒**：MCP 是数据接口，需要运行桌面程序并保留托盘后台才能弹出提醒。
- **AI 不知道怎样用**：请先让它调用 `get_planning_guide` 和 `get_planning_context`，或使用包含的 Skill。
- **隐私方面**：DoRelay 本身不向网络上传数据、不调用模型；连接的 AI 客户端可能把读取的任务内容交给自己的模型服务。请仅接入可信客户端，保留对写操作的授权控制。不要将私有数据库公开。

### 清单 MCP 接口 (v0.3.0)

| 工具 | 用途 |
| --- | --- |
| `get_task_lists` | 查看清单名称、ID、任务数 |
| `get_list_items` | 分页读取指定清单的任务、备注和版本 |
| `create_task_list` | 创建清单 |
| `rename_task_list` | 重命名自定义清单 |
| `remove_task_list` | 删除清单，任务保留在收集箱 |
| `add_list_item` | 添加有日期或未排期任务 |
| `update_list_item` | 修改或移动清单任务，需版本号 |
| `delete_list_item` | 仅在明确授权后删除任务 |

## 每日任务（习惯）

习惯和普通任务各自独立，不会每天复制一条日历待办。用 `list_daily_habits` 按本地日期分页读取；用 `set_habit_done` 传入习惯 ID、明确日期、最新 revision 和 done，只打卡或撤销这一天。次日自然恢复未完成，不清除历史。用 `list_habit_definitions`、`create_habit`、`rename_habit`、`set_habit_archived` 管理习惯；停用不会删除打卡记录。`get_habit_history` 仅返回指定习惯在所选日期范围内（含首尾，最多 366 天）的打卡日期。
