# DoRelay

[English](README.md) · [下载 Windows 版](https://github.com/Xiashano1/DoRelay/releases) · [让 AI 接入](docs/MCP.zh-CN.md)

**把有日期的任务放进日历，把每天要做的事放进习惯清单。** DoRelay 是一款 Windows 本地日程工具，可以单独用，也可以让支持 MCP 的 AI 和你一起安排任务。不用注册账号，不依赖 WebView，也不需要为 DoRelay 单独购买模型 API。

![每日任务：当日打卡状态及完成进度，图中均为虚构示例](docs/images/habits-zh.png)

## 下载哪个？

在 [GitHub Releases](https://github.com/Xiashano1/DoRelay/releases) 选择同一版本的 **Windows x64** 文件：

| 你的用途 | 下载的文件 |
| --- | --- |
| 自己日常使用 | **`…-windows-x64.msi`** 安装版。可选安装位置和桌面快捷方式，以后从开始菜单打开 **DoRelay**。 |
| 不安装，解压试用 | **`…-windows-x64-portable.zip`** 免安装版。先解压**整个文件夹**，再打开 `dorelay.exe`。 |
| 只想让 AI 读写计划 | **`…-mcp-windows-x64.zip`**。安装版和免安装版已经附带 MCP，不必重复下载。只有 MCP 时不会弹出桌面提醒。 |
| 核对完整性或自己编译 | **`SHA256SUMS.txt`** 是校验值；**`…-corresponding-source.zip`** 是与发行版对应的源码、脚本和 Rust 依赖源码。 |

预览版**没有代码签名**。可在 PowerShell 用 `Get-FileHash .\文件名 -Algorithm SHA256` 与发行页公布的值比对。不必关闭 Windows 的安全保护；如果缺少 VCRUNTIME140.dll，请安装[微软官方 x64 运行库](https://learn.microsoft.com/zh-cn/cpp/windows/latest-supported-vc-redist/)。

## 第一次使用

1. **先记下来。** 没安排日期的事，可以放进收集箱或自建清单。以后给它设个日期，同一条任务就会出现在日历里，不用复制。
2. **安排今天。** 今日页面支持全天任务、一个时间点或 `09:30-10:15` 这样的时间段；当前要做的任务直接在对应行高亮。也可以按周、月、年浏览。
3. **每天打卡。** “每日任务”用于重复的习惯。今天完成不会勾掉明天的那一项，也不用每天创建新任务。暂时不做可以归档，过去的记录还在。
4. **把清单留在桌边。** 在设置中打开浮窗，拖动标题区可吸附到屏幕左侧、右侧或顶部，拖边框或角落可调整大小。用顶部按钮切换今日任务和每日任务。图钉锁定后浮窗保持展开；解锁后可以缩成一条细边，也可以完全隐藏，鼠标靠近原来的边缘位置即可唤出。
5. **关窗口不等于退出。** 按 **Ctrl + Alt + 空格** 可呼出或隐藏主界面；关闭窗口后托盘仍会提醒。要完全退出，在系统托盘里右键选择“退出 DoRelay”。

只想看看效果？运行 `dorelay.exe --demo` 打开示例工作区，用的是内存中的虚构数据，关闭后重置，不读取你的日程。

<img src="docs/images/drawer-zh.png" width="330" alt="靠边浮窗切到每日任务，四条习惯中的一条已打卡">

### 界面一览

| 清单里的任务 | 字体、主题与缩放 |
| --- | --- |
| ![自定义清单与任务](docs/images/lists.png) | ![语言与外观设置](docs/images/settings.png) |

以上截图取自 DoRelay 的虚构示例工作区，不含真实账号数据。

## 让 AI 接入

选择能在**本机启动 stdio MCP 服务**的客户端，把命令设为 `dorelay-mcp.exe` 的**完整路径**，参数留空。**不用 npm 或 npx**，也不开 HTTP 端口。纯网页聊天仅凭一个本地文件路径无法启动程序。

第一次可以这样问：**“只读一下我今天的安排和每日习惯，告诉我接下来做什么，不要修改。”** 服务内置规划说明、查询工具和带版本检查的修改工具。先让 AI 读取规划指南、列出拟调整的安排，再决定是否授权写入。[完整接入教程](docs/MCP.zh-CN.md)包括查找 exe、配置示例和故障排查。

## 设置和数据

- 语言、主题默认跟随 Windows，也可以手选简体中文、繁體中文或 English，自定义主题色、字体、动画速度和硬件加速。
- 程序和数据分开。默认数据库在 `%LOCALAPPDATA%\DoRelay\dorelay.sqlite3`；免安装版默认也用这个目录。设置里能查看或更改数据位置，桌面端和 MCP 共用它。
- 升级前请从托盘退出并断开正在运行的 MCP 服务。卸载默认保留数据；只有在交互卸载时主动选择并再次确认，才会删除当前数据，单独的备份不会被删除。
- DoRelay 不上传你的日程；但你连接的 AI 客户端**可能将读到的内容发送给其模型服务商**。只连接你信任的客户端。检查更新会访问 GitHub，自动检查默认关闭，不会自动下载或安装。

[源码构建](docs/BUILD.md) · [发行说明](https://github.com/Xiashano1/DoRelay/releases) · [问题反馈](https://github.com/Xiashano1/DoRelay/issues)

技术栈：Rust + Slint + SQLite。组合桌面应用为 **GPL-3.0-only**；独立核心库、MCP、规划 Skill、文档和自写脚本为 **Apache-2.0**。[许可证](LICENSE.md) · [第三方声明](THIRD_PARTY.md)。
