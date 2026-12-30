# TokenMeter Desktop for Windows (v2.0)

Windows 一体化桌面小组件用量看板，采用 **Rust + Tauri v2 + React** 构建。默认托盘静默启动、无边框透明悬浮窗、8 向自由拖放缩放、实时监听本地日志、实时 USD/CNY 汇率、可选多设备同步。

A widget-first Windows desktop usage monitor built with Rust, Tauri 2, and React. Starts quietly in the system tray by default, supports 8-way edge resizing, real-time local log watching, live USD/CNY exchange rates, and optional multi-device sync.

## 安装与使用 / Getting started

从 [Releases](https://github.com/Rem-nm/token-meter-win/releases) 下载 `TokenMeter-Setup.exe`（当前用户安装，缺少 WebView2 时自动引导）或 `TokenMeter-portable.zip`。无需 Python、zstd.exe 或 Node.js。

- **默认托盘启动**：启动后静默驻留系统托盘；单击托盘图标显示/隐藏浮窗，右键菜单可直接切换「开机自启」「启动时自动显示浮窗」「浮窗置顶」「立即刷新」与「退出」。
- **自由缩放与折叠**：拖拽浮窗任意边缘或右下角手柄可自由调整大小（自动适配极简条 / 单列小组件 / 双列宽屏看板），也可点击右上角一键折叠成极简条。
- **全功能内嵌**：在浮窗顶部切换「总览 / 明细 / 设置」即可完成开机自启、实时汇率、服务器同步、预算与日志目录诊断。
- **实时监听**：使用 Rust `notify` 监听本地日志变化（2 秒防抖自动刷新），同时按配置间隔批量同步至远端服务器。

## 日志来源与隐私 / Data and privacy

| Provider | Discovered paths on Windows |
| --- | --- |
| Antigravity | `.gemini/antigravity-cli/brain`, `.gemini/antigravity/brain`, `%APPDATA%/Antigravity` |
| Codex | `.codex/{sessions,archived_sessions}`, `%CODEX_HOME%`, `%APPDATA%/Codex`, `%LOCALAPPDATA%/Codex`, Windows Store/MSIX `%LOCALAPPDATA%/Packages/OpenAI.Codex_*`, plus custom path (including WSL UNC paths) |
| Claude Code | `.claude/projects`, `%CLAUDE_CONFIG_DIR%/projects` |
| DSH | `.dsh/sessions/**/*.{jsonl,zst,zstd}` |

- 仅上报环境名、提供方、UTC 小时、模型、token 计数与会话 ID，绝不上传原始日志或对话内容。
- API Token 存入 Windows 凭据管理器（`keyring` `windows-native`），不落盘明文。
- 实时汇率默认每 6 小时从 `open.er-api.com`（备用 `api.frankfurter.dev`）拉取 USD→CNY，可在设置中关闭并手动指定。

## 开发与构建 / Development

```sh
cargo test -p tokenmeter-core
cargo clippy -p tokenmeter-core --all-targets -- -D warnings
npm ci
npx tsc --noEmit
npm test
npm run build
npm run tauri -- build --bundles nsis
```
