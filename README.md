# TokenMeter Desktop for Windows

Windows 桌面用量看板，采用 Tauri 2、Rust 和 React 构建。支持简体中文界面、本机离线统计、可选的多设备同步、托盘和桌面小组件。

A Windows desktop usage dashboard with a Simplified Chinese interface, offline accounting, optional multi-device sync, a system tray and a floating widget.

## 安装与使用 / Getting started

从 [Releases](https://github.com/Rem-nm/token-meter-win/releases) 选择 `TokenMeter-Setup.exe` 进行当前用户安装，或解压 `TokenMeter-portable.zip` 并运行 `token-meter.exe`。两种版本都使用 Windows 用户数据目录。需要 Windows 10/11 x64 和系统 WebView2 运行时。不需要 Python、zstd.exe 或 Node.js。

Choose the per-user NSIS installer or extract the portable archive and run `token-meter.exe`. Both versions use the same local Windows profile. The target is Windows 10/11 x64 with the system WebView2 runtime. The NSIS installer can bootstrap WebView2 if missing. All log parsing and decompression run in the native executable.

- 默认使用本机 `win-pc`，启动时扫描，之后每 5 分钟更新。点「预览演示数据」可查看离线样例。关闭主窗口会隐藏到托盘，点击托盘图标可恢复，右键「退出」结束程序。
- 「总览」中点提供方筛选，再点一次取消。「明细」可切换列表与 53 周热力图，选择「全部」时段加载更早年份。周一在上，四档颜色根据当前指标非零值的四分位数计算。
- 「预算与设置」可配置每日和每月费用上限、汇率、同步间隔及小组件。预算以 USD 保存，0 表示不限。预测按当月截至更新日的平均费用估算。启用开机自启后以 `--autostart` 静默启动。拖动小组件标题栏移动，拖动边框调整大小。

Local scans start on launch and repeat every five minutes by default. Choose **预览演示数据** for synthetic usage. Closing the dashboard leaves the app running. Use the tray icon to restore the window or **退出** to exit. The optional logon entry uses the current user's Run key. Drag the widget header to move it. Its size, position, visibility, opacity and topmost preference persist.

Filter by provider in **总览** and switch between lists and the calendar in **明细**. Choose **全部** for older years. The Monday-first heatmap shades nonzero values by quartile. Daily and monthly spending limits under **预算与设置** are advisory and stored in USD. Zero disables a limit. Month-end projection uses average daily spend through the update date.

## 数据和隐私 / Data and privacy

| Provider | Sources relative to the user profile |
| --- | --- |
| Antigravity | `.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl`, legacy `.gemini/antigravity/brain` and `%APPDATA%/Antigravity` |
| Codex | `.codex/sessions/**/*.jsonl` |
| Claude Code | `.claude/projects/**/*.jsonl` |
| DSH | `.dsh/sessions/**/*.{jsonl,zst,zstd}` |

默认无需联网。可选填写服务器根地址（示例 `https://usage.example.com`）及 API Token，点击「测试连接」并保存。请为每台设备设置唯一环境名，避免覆盖其他设备。首次同步会上传全部已发现历史的小时汇总及会话 ID，不上传原始日志或对话。选择「清除连接」后保存可停用上报并删除旧凭据。请勿分享应用数据目录。

Server setup is optional. Give each device a unique environment name. **测试连接** checks health and an authenticated 24-hour summary. Saving starts automatic uploads. The device selector offers local data, all devices and reported environments. Unreachable servers fall back to local figures with a visible notice. Demo rows are never uploaded.

- Only environment, provider, UTC hour, model, usage counters and session IDs are sent. The first upload includes all discovered history. Changed or deleted logs replace previous totals, including zero replacements. Failed batches retry on the next scan. Keep separate environments for separate writers.
- HTTP is limited to loopback, RFC1918 addresses, Tailscale addresses and subdomains, and IPv6 ULA. Use HTTPS on public networks. Redirects are rejected. The token is stored in Windows Credential Manager. Storage errors are reported without a plaintext fallback.
- `%LOCALAPPDATA%/com.tokenmeter.desktop` contains preferences, window geometry, source paths, per-file aggregates, session IDs, sync checkpoints and pending keys. Keep this directory private. The portable app also uses this directory.
- Reports follow the server's UTC+8 calendar. Pricing uses the longest matching model prefix in [pricing.json](crates/tokenmeter-core/pricing.json). Unknown models contribute tokens at zero estimated cost. Local CNY conversion uses the configured rate. Remote reports supply their own rate.

## 开发与验证 / Development

使用 Rust stable、Node.js 24、Visual Studio C++ Build Tools、Windows SDK 和 WebView2。核心库可在 Linux 或 Windows 上单独测试。

Use stable Rust with the MSVC toolchain, Node.js 24, Visual Studio C++ Build Tools, the Windows SDK and WebView2 for desktop builds. Run from the repository root.

```sh
cargo test -p tokenmeter-core
cargo clippy -p tokenmeter-core --all-targets -- -D warnings
npm ci
npx tsc --noEmit
npm test
npm run build
npm run tauri dev
```

`npm run dev` alone opens the browser preview with simulated usage. The standalone Rust tests use synthetic fixtures and a frozen reference result. In a checkout next to `../win-sync/win_token_sync.py`, the parity test also runs that reference with Python and its Zstandard decoder. These are development-only tools.

```sh
npm run tauri -- build --bundles nsis
```

[Windows CI](.github/workflows/build-windows.yml) checks the core and frontend, builds NSIS, and archives the executable with this README. Push a `v*` tag to publish both release assets. Before release, test single-instance activation, tray close and quit, credential storage, silent logon, widget restoration across DPI changes, installer upgrades and the extracted portable build on Windows.
