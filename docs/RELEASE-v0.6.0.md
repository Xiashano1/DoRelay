# DoRelay v0.6.0

A Windows desktop planner with **two different kinds of checkboxes**: finish a scheduled task once, or check in on a habit for just today. Both are available to local MCP clients and the floating checklist.

### Since the v0.2.0 public release

- Daily habits with date-specific check-ins, rename/archive/restore, and history through MCP. Habits do not create duplicate calendar tasks.
- A resizable, pinnable desktop checklist. Switch between Today and Daily, dock to the left/right/top edge, or hide it completely until you hover over its saved position.
- Custom task lists, undated capture, an inline current-task highlight and separate task details. Browse week, month and year views without selecting a date taking you out of the view.
- Fixed week tasks jumping to Today, date selection jumping out of Year, and a moving confirmation button when removing a list. Removing a custom list preserves its remaining tasks in Inbox.
- Native Windows window controls, collapsible navigation, a single scrollable Settings page, English/Simplified Chinese/Traditional Chinese, theme and font controls.
- Choose the installation and data directories independently. Uninstall keeps user data by default. Optional update checks do not install anything.
- **27 local stdio MCP tools**, including lists and habits, plus a planning guide. No npm installation.

### Downloads and upgrade

Choose the **Windows x64 MSI** for a normal installation; **portable ZIP** to extract and run; or **MCP ZIP** for the server alone. The matching source archive includes dependency sources. Check downloads using `SHA256SUMS.txt`; these previews are unsigned. Before upgrading, quit the old tray process and disconnect MCP. Keep a backup of important data.

---

## 中文说明

这次把“只完成一次的任务”和“每天都能重新打卡的习惯”分开了。更新来自上一个公开版本 v0.2.0：

- 增加每日习惯，可按天打卡、改名、归档及恢复。历史记录保留，不往日历里重复塞任务。
- 桌面浮窗支持拖边框改尺寸、切换今日/每日、固定、三边吸附和完全隐藏。
- 新增自定义清单、无日期任务和独立详情；周、月、年视图中选中日期时保留当前视图。
- 修复了周任务误跳“今日”、年历选日意外切换页面，以及删除清单时确认按钮移位；删除自定义清单后，其余任务保留在收集箱。
- 原生 Windows 窗口按钮、可收起的侧栏、可滚动的设置页，支持跟随系统、简繁中文和英语、自定义字体与主题。
- 安装目录、数据目录分别可选；卸载默认保留数据。可选择检查更新，不会自动升级。
- **27 个本地 MCP 工具**，配有规划指南。桌面版已带 `dorelay-mcp.exe`，无需 npm。

日常使用选 **MSI**；不想安装选 **portable ZIP**；只连 AI 选 **MCP ZIP**。升级前从托盘退出、断开 MCP，并备份重要数据。程序未签名，请比对发行页提供的 SHA-256。

[Compare changes / 查看源码变更](https://github.com/Xiashano1/DoRelay/compare/v0.2.0...v0.6.0)
