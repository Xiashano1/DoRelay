<div align="center">

# DoRelay

**让 AI 帮你制定计划，让 DoRelay 提醒你下一步做什么。**

面向人和 AI 的轻量、本地优先的 Windows 原生待办与日程工具。

[English](README.md) · [下载安装](https://github.com/Xiashano1/DoRelay/releases) · [MCP 接入教程](docs/MCP.zh-CN.md) · [许可证](LICENSE.md)

</div>

![今日任务：直接高亮当前应做的任务，时间区间与全天任务统一排列](docs/images/today.png)

## 为什么做 DoRelay？

很多 AI 可以帮你制定计划，但计划往往停留在聊天窗口。DoRelay 希望让计划变成真正可执行的任务：你只需要打开一个小面板，就能明确今天几点要做什么、现在该做什么，到了时间电脑也会提醒你。

- **原生、轻量**：Rust + Slint，不额外启动 WebView；Ctrl + Alt + 空格快速唤起。
- **今日、周、月、年历**：支持全天任务、指定时间、时间区间、跨日期修改、完成和撤销。
- **明确主线**：当前可执行的任务直接高亮在列表中；下一项到时自动成为候选。
- **本地提醒**：关闭面板不影响托盘后台，到点可完成、推迟或收起提醒。
- **可自定义外观**：浅色 / 深色、自定义主题色、减少动态效果和提醒偏好。
- **AI 可接入**：原生 MCP 服务包含 12 个工具、规划上下文、Agent Skill 和规划提示；不绑定某一家 AI。
- **数据由你掌握**：SQLite 存储，支持版本校验、原子批量修改；应用本身不上传任务、不收集遥测。

## 下载与安装（Windows x64）

前往 [GitHub Releases](https://github.com/Xiashano1/DoRelay/releases)，进入对应版本。

| 文件 | 用途 |
| --- | --- |
| `DoRelay-v0.2.0-windows-x64.msi` | 安装版。安装至当前用户目录，创建开始菜单入口，可从 Windows 应用列表卸载。 |
| `DoRelay-v0.2.0-windows-x64-portable.zip` | 免安装版。完整解压到一个文件夹，直接运行 `dorelay.exe`。 |
| `DoRelay-v0.2.0-mcp-windows-x64.zip` | 独立 MCP 服务及教程。只需 AI 接入时可使用；桌面提醒仍需要桌面程序。 |
| `SHA256SUMS.txt` | 下载文件的 SHA-256 校验值。 |
| `DoRelay-v0.2.0-corresponding-source.zip` | 与发行包匹配的源码、构建脚本及 Rust 依赖源码。 |

安装包与便携包都包含 `dorelay.exe` 和 `dorelay-mcp.exe`。使用预编译版本不需要 Rust、Python、Node.js、npm 或额外 WebView。

程序依赖标准 Microsoft Visual C++ x64 运行库。如果系统提示缺少 VCRUNTIME140.dll，请安装[微软官方 Visual C++ x64 运行库](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)。

目前属于未签名的早期预览发行版，Windows 可能提示未知发布者。请先核对下载来自本仓库，并比对 SHA-256，再自行判断是否信任；不需要关闭系统保护。

### 首次使用

1. 双击程序或从开始菜单打开 DoRelay。
2. 在今日任务录入标题，时间可留空、输入 `09:30`，或输入 `09:30-10:15`。
3. 完成任务点击圆形复选标记，也可手动指定主线。到时间会自动弹出提醒。
4. 按 Ctrl + Alt + 空格可以唤起或收起窗口，关闭主窗口仍可保留提醒；完全退出请在系统托盘右键选择「退出 DoRelay」。

升级前退出旧托盘程序并断开正在使用 MCP 的客户端。卸载不会主动删除独立存放的任务数据库。

## 界面展示

| 深色今日任务 | 本周日程 |
| --- | --- |
| ![深色模式](docs/images/dark.png) | ![本周](docs/images/week.png) |
| **月历** | **年历** |
| ![月历](docs/images/month.png) | ![年历](docs/images/year.png) |

![设置：浅深模式、自定义颜色、减少动画、提醒设置](docs/images/settings.png)

以上均为程序真实渲染截图，使用的是演示任务。

## 如何让 AI 接入？

**不需要 npm，也不需要 npx。** DoRelay 本身就带有 Rust 编译的原生 MCP 服务器。

1. 确认安装或解压后的 `dorelay-mcp.exe` 路径。
2. 在你的本地 AI 客户端中新增 **stdio MCP** 服务，名称填 `dorelay`，命令填该 exe 的绝对路径。
3. 先让 AI 读取当天任务，检查连接是否成功。需要修改任务时，再授权。

例如 Codex CLI（安装版默认路径）：

```powershell
$mcp = Join-Path $env:LOCALAPPDATA 'Programs\DoRelay\dorelay-mcp.exe'
Test-Path $mcp
codex mcp add dorelay -- "$mcp"
codex mcp list
```

你也可以直接把下面的 [完整 MCP 接入教程](docs/MCP.zh-CN.md) 交给 AI，包括 Codex、Antigravity、Claude Code、通用 JSON/TOML 配置、可复制的安装提示词、Agent Skill 与故障排查。DeepSeek 等模型需要通过支持本地 stdio MCP 的客户端或 Harness 使用；模型名本身不保证支持 MCP。纯云端网页不能直接运行电脑里的 exe。

## 性能与数据

后台托盘进程等待事件与提醒时间，不持续渲染隐藏窗口；面板打开时才创建原生 UI。周、月历只读取必要摘要和准确数量，无变化时不重复刷新。默认使用软件渲染，避免无必要地唤醒独立显卡；如需尝试 GPU 原生渲染，可先退出托盘再用 `dorelay.exe --gpu` 启动。

开发机器上一次实测：后台约 11 MiB，软件渲染下打开面板的总内存约 223 MiB。不同系统、字体与数据数量会影响结果。

数据默认位于 `%LOCALAPPDATA%\DoRelay\dorelay.sqlite3`，免安装版也使用这个用户数据目录。若需要独立数据文件，可让 GUI 和 MCP 指向同一个绝对 `DORELAY_DB` 路径。DoRelay 自己不联网发送任务，但 AI 客户端可能将它读取的信息交给对应模型服务，请只连接可信的客户端。

## 开发与贡献

Windows x64、Rust MSVC 工具链、C++ Build Tools 与 Windows SDK：

```powershell
git clone https://github.com/Xiashano1/DoRelay.git
cd DoRelay
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
```

构建方法、安装包制作与源码包说明见 [BUILD.md](docs/BUILD.md)。桌面程序采用 GPL-3.0-only，独立 Core 与 MCP 适配器、Agent Skill、文档及脚本采用 Apache-2.0；第三方依赖保留原许可证。[许可证说明](LICENSE.md)。

目前仍是 Windows x64 早期预览，v1.0.0 是未来稳定版目标。欢迎在 [Issues](https://github.com/Xiashano1/DoRelay/issues) 反馈问题或提出建议。
