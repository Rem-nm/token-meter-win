# TokenMeter Desktop for Windows (v3.0.2)

Windows 一体化桌面小组件用量看板，采用 **Rust + Tauri v2 + React** 构建。默认托盘静默启动、无边框透明悬浮窗、8 向自由拖放缩放、实时监听本地日志、实时 USD/CNY 汇率、可选多设备同步。

A widget-first Windows desktop usage monitor built with Rust, Tauri 2, and React. Starts quietly in the system tray by default, supports 8-way edge resizing, real-time local log watching, live USD/CNY exchange rates, and optional multi-device sync.

## 安装与使用 / Getting started

从 [Releases](https://github.com/Rem-nm/token-meter-win/releases) 下载 `TokenMeter-Setup.exe`（当前用户安装，缺少 WebView2 时自动引导）或 `TokenMeter-portable.zip`。无需 Python、zstd.exe 或 Node.js。

- **默认托盘启动**：启动后静默驻留系统托盘；单击托盘图标显示/隐藏浮窗，右键菜单可直接切换「开机自启」「启动时自动显示浮窗」「浮窗置顶」「立即刷新」与「退出」。
- **自由缩放与折叠**：拖拽浮窗任意边缘或右下角手柄可自由调整大小（自动适配极简条 / 单列小组件 / 双列宽屏看板），也可点击右上角一键折叠成极简条。
- **全功能内嵌**：顶部可按设备、平台和时段筛选，切换「费用 / Token / 预算」。下滑查看趋势、模型、每日用量和热力图。齿轮按钮打开设置与扫描诊断。
- **实时监听**：使用 Rust `notify` 监听本地日志变化（2 秒防抖自动刷新），同时按配置间隔批量同步至远端服务器。

## 日志来源与隐私 / Data and privacy

通过 [tokscale-core v4.29.0](https://github.com/junhoyeo/tokscale/tree/v4.29.0) 读取 60 多个平台的本地记录，包括 Gemini CLI、OpenCode、Cline、Roo Code、Qwen 和 Kimi。部分平台（如 Cursor）需先有本地用量导出或缓存。扫描不会登录云端账户。设置中可添加多个日志目录或用户主目录，包括 WSL UNC 路径。旧版自定义 Codex 路径自动迁移。

下列来源另有 Windows 兼容处理，沿用原有平台标识和历史记录。

| Provider | Discovered paths on Windows |
| --- | --- |
| Antigravity | `.gemini/antigravity-cli/brain`, `.gemini/antigravity/brain`, `%APPDATA%/Antigravity` |
| Codex | `.codex/{sessions,archived_sessions}`, `%CODEX_HOME%`, `%APPDATA%/Codex`, `%LOCALAPPDATA%/Codex`, Windows Store/MSIX `%LOCALAPPDATA%/Packages/OpenAI.Codex_*`, plus custom paths |
| Claude Code | `.claude/projects`, `%CLAUDE_CONFIG_DIR%/projects` |
| DSH | `.dsh/sessions/**/*.{jsonl,zst,zstd}` |

- 仅上报环境名、提供方、UTC 小时、模型、token 计数与会话 ID，绝不上传原始日志或对话内容。
- API Token 存入 Windows 凭据管理器（`keyring` `windows-native`），不落盘明文。
- 首次启动及随后每天尝试从 LiteLLM 的公开 GitHub 价格表更新本地 `litellm_prices.json`，仅下载价格数据。离线时使用上次缓存和内置估价。未匹配的模型可能显示零费用。预算仅用于本机提醒，费用上限以 USD 保存。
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
