# Connect DoRelay to an AI / 接入 AI

1. **Locate the server.** Install or extract DoRelay on Windows x64. Use the full path to the **MCP** executable, `dorelay-mcp.exe`, not the desktop executable. / 安装或完整解压后，找到 `dorelay-mcp.exe` 的完整路径，不是桌面程序的路径。
2. **Configure a local stdio server.** Name: `dorelay`; command: the executable path; arguments: empty. The client starts the server. No npm, npx, model API key or network port is needed by DoRelay. / 在支持本地 stdio MCP 的客户端添加同名服务，命令填完整路径，参数留空，由客户端启动；不需要 npm。
3. **Start read-only.** “Read today’s tasks and habits; tell me what comes next. Do not change anything.” / “只读我今天的任务和习惯，告诉我接下来做什么，不改动。” To use reminders, run the desktop app as well. / 若需要桌面提醒，还要运行桌面端。

[English setup guide](docs/MCP.md) · [中文接入教程](docs/MCP.zh-CN.md) · [Planning skill](skills/dorelay-planner/SKILL.md)

A connected AI client can read and edit the plan; review its proposed changes. / 只连接信任的客户端，修改前先预览并确认。
