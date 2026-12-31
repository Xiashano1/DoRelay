## DoRelay v0.2.0 · First downloadable preview

Native Windows planner and local MCP server. No WebView, Node/npm or additional model service required by DoRelay.

**What's new**
- Day, week, month and year views; point and interval scheduling.
- Minimal frameless window, inline current-task highlight, light/dark and custom colors.
- Native local reminders, configurable snooze, task editing, cross-date changes and undo.
- 12 MCP tools, planning context, Agent Skill, prompts, and revision-safe atomic edits.
- Less redundant refreshing, bounded calendar data and read-only startup fast path.
- Bilingual project documentation and step-by-step MCP setup.

**Choose a download**
- Windows x64 MSI — standard per-user installation.
- Windows x64 portable ZIP — extract and run.
- MCP-only ZIP — native server and guide.
- Corresponding source ZIP — build input, source, and vendored Rust dependencies.
- SHA256SUMS.txt — verify downloaded artifacts.

If Windows reports a missing VCRUNTIME140.dll, use the [standard Microsoft VC++ x64 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/).

This is an early unsigned preview. Review the repository and hashes before running an executable. Close any previous tray host and disconnect MCP clients before upgrading. Your task database is separate from the application install folder.

## 中文说明

DoRelay 首个可下载安装的预览版。原生 Rust + Slint 桌面、今日/周/月/年视图、时间区间、当前任务行高亮、自定义主题、托盘提醒；包含 12 个 MCP 工具、规划 Skill 和中英文接入指南。**MCP 不需要 npm/npx**，客户端直接启动随包提供的 dorelay-mcp.exe。

请按需下载 MSI 安装版、portable 免安装 ZIP、MCP-only ZIP 或对应源码包。使用 SHA256SUMS.txt 核对文件。此预览版未做代码签名，升级前退出旧托盘并断开 MCP 连接；数据保留在独立的本地数据库中。
