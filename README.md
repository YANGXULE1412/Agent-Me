# Agent Me

**简体中文** | [English](README.en.md)

基于 Tauri 2 构建的跨平台（macOS / Windows / Android / iOS）多 AI 账号隔离工作台、实时无感保活与多智能体协同平台。安装后应用名称为 **AgentMe**（仓库：**[YANGXULE1412/Agent-Me](https://github.com/YANGXULE1412/Agent-Me)**）。

---

## 核心特性

### 1. 现代桌面工作台与左侧平台收纳
- **轻量简洁双主题 UI**：参考 cockpit-tools 视觉规范重塑亮色/暗色主题；支持顶部独立折叠 **「导航」/「列表」** 边栏及拖拽宽度自适应。
- **左侧平台收纳器**：支持在左侧导航栏点击 **「平台」** 弹出勾选面板，自由决定哪些 AI 平台（Muse、Hark、Cue、小豆、ChatGPT Dot 及自定义站点）固定在左侧栏，未固定的平台也可在面板中点击直达。
- **球形剩余额度进度条**：账号卡片、顶部标题栏与右侧详情抽屉均采用 SVG 环形进度条直观展示剩余额度与重置倒计时；悬浮弹出完整额度、额外额度与 Credits 详情卡。
- **支持全平台接入**：
  - **Muse · Meta**：独立会话隔离、Noise/Protobuf 加密通道（含富媒体回传）、自动读取账号昵称、额度明细同步。
  - **Hark**：独立会话隔离、PKCE 系统浏览器免粘贴授权、每日/每月双上限额度同步。
  - **Cue（`cue.im`）**：原生 RPC + Socket.IO 流式协议、Google OAuth 免粘贴登录、多角色（官方 Agent + 自定义角色）。
  - **小豆（豆包原生通道）**：手机验证码、手机扫码、Cookie 三种方式免网页接入。
  - **ChatGPT · Dot**：OpenAI 官方 OAuth PKCE（`localhost:1455` 自动回调）、原生 `aeon` 协议直连与限额实时同步。
  - **外部 API / CLI / 自定义网页站点**：支持 OpenAI 兼容 API、本地 CLI（Claude Code / Codex 等）及任意隔离网页站点。

### 2. Z-Order 实时叠层 + 页面常驻保活（切过去直接打字）
- **Live Deck 实时叠层架构**：后台已预热网页不再 `hide()` 销毁帧缓存，而是保持在右侧真实视口尺寸下于底层待命；切号仅执行微秒级层级置顶与焦距唤醒，免去重复布局重排与等待。
- **Page Visibility 常驻钩子**：自动保持后台网页 `document.visibilityState === "visible"`，防止网页因切走而断开 WebSocket / SSE 连接或停止生成。
- **智能输入框自动聚焦 & 预测预热**：默认保活 `6` 个暖窗、保留最近 `4` 个活跃会话、`80ms` 悬浮与按下预热，切换过去即可直接输入发送。
- **AES-256-GCM 加密 Cookie 保险库**：在系统休眠唤醒、定时巡检及退出软件时自动加密备份与续期会话，并在 **「设置 → 性能与保活」** 顶部提供 **「立即全量保活」** 入口。

### 3. 代理池路由与 Clash 一键节点绑定
- **桌面端 Clash 发现与订阅导入**：支持自动识别本机 Clash Verge / Mihomo / ClashX 配置并读取策略组，或导入订阅链接测速挑选节点，依托内置 `sing-box` 侧车实现每个账号单独绑定独立出口节点、独立代理链与时区伪装，互不串线。

### 4. 多 AI 协同群聊、全局笔记本与外部消息通道
- **4 种群聊编排模式**：**并行广播**、**串行交叉评审**、**接力协同 (A2A)**、**指挥官派活**，支持 `@` 点名、多模态文件互传与防循环保护。
- **全局 Markdown 笔记本**：AI 生成内容可一键摘录、保存或追加写入全局笔记本，支持跨端加密同步。
- **Chrome 浏览器伴侣扩展（`browser-extension/`）**：支持 **一键启动本机 Chrome 并自动配对加载**、**Chrome Cookie 一键导入 AgentMe**、侧边栏跨账号问答及带高危审批的网页自动化操作。
- **在 Muse 对话中操作右栏**。桌面端内置 AgentMe 的浏览器工具。已配对的多个 Muse 可以从各自的对话轮流读取、点击和输入，也可以在同一个右栏中新开或切换已共享的标签页。[连接与使用](browser-connector/README.md)
- **微信 iLink / QQ 机器人**：绑定后可直接通过微信或 QQ 远程操控 Agent Me 群聊与单聊账号。

### 5. 自动化调度、故障转移与软件内 7 天排行
- **低额告警与自动故障转移**：可自定义剩余额度告警阈值（默认 `10%`），当主号限额或失效时自动平滑切换同平台最佳可用备用号（覆盖单聊、群聊与定时任务）。
- **单号定时巡检 / 每日任务**：复用后台 60 秒调度器（零额外定时消耗），支持每天定点或固定间隔触发指令、限额自动切备用号与系统完成通知。
- **软件内「7天统计排行」**：实时统计最近 7 天各账号调用次数、成功率与平均/峰值响应耗时排行（纯软件内看板展示）。

### 6. 多源可验证应用内更新
- 桌面端与移动端均内置更新检查器，自动按顺序从以下更新源拉取 `latest.json` 并校验 SHA-256：
  1. GitHub Releases (`YANGXULE1412/Agent-Me`)
  2. GitHub Raw (`raw.githubusercontent.com/YANGXULE1412/Agent-Me/main/updates/latest.json`)
  3. jsDelivr CDN (`cdn.jsdelivr.net/gh/YANGXULE1412/Agent-Me@main/updates/latest.json`)
  4. GitHub Releases Latest API 兜底

---

## 下载与安装

前往 **[GitHub Releases](https://github.com/YANGXULE1412/Agent-Me/releases)** 下载对应平台安装包：

- **macOS**：下载 `.dmg` 或 `.app.tar.gz`，将 `AgentMe.app` 拖入 `/Applications` 后启动。由于应用未购买 Apple 开发者公证，如系统提示“已损坏”或“无法验证开发者”，可执行：
  ```bash
  xattr -rd com.apple.quarantine /Applications/AgentMe.app
  ```
- **Windows**：下载 `-setup.exe` 安装运行（内置 `sing-box` 与 WebView2 多账号数据隔离目录）。
- **Android / iOS** 支持通用 `.apk` 与未签名 `.ipa` 自签安装。手机可选手动代理、包含手动节点的代理池或直连。订阅节点和前置中转需要桌面端，手机会保留同步来的配置并提示重新选择线路。
- **自建零知识同步服务端**：提供 Docker 镜像 `ghcr.io/yangxule1412/agent-me-sync-server:latest`（[`sync-server/`](sync-server)）与 Cloudflare Workers 一键部署（[`sync-server-cf/`](sync-server-cf)）。

---

## 本地开发

环境要求：Node.js 22+、Rust 1.85+（macOS 构建需 Xcode；Android 构建需 Android SDK & NDK）。

```bash
npm ci
npm run tauri -- dev
npm run tauri -- build --config src-tauri/tauri.desktop.conf.json
```

### 本地性能回归

用模拟账号和消息检查搜索顺序、额度与名称更新、切号快照和缩放预览的返回大小，无需登录。请在同一台机器、相同构建模式下对比多次运行的中位数。单项耗时不代表整次交互耗时。

```bash
node scripts/benchmark-search.mjs
node scripts/test-account-switch.mjs
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib --release --features tauri/custom-protocol benchmark_account -- --ignored --nocapture --test-threads=1
```

切号时，`storage.rs` 的 `ChatHistory` 在快照与保存任务间共享记录，写入时复制。存盘与同步仍使用原有 JSON 数组。若切号时消息回退，检查 `session_manager/mod.rs` 的 `for_account_switch` 与 `src/utils/accountSwitch.ts` 的 `restoreSwitchHistory`、`reconcileHistory`。群聊和私聊分别校验版本，省略的列表仅在版本一致时复用，否则重新读取完整状态。切号回复和补读结果都保留较新的消息列表，并按消息重放更新的流式内容。新版本的空数组表示清空。

若 Muse 额度不一致，检查 `session_manager/webview_scripts.rs` 的 `visibleMuseQuota`。对照设置页的周额度、额外额度和重置日期。周额度用完后，额外额度是否耗尽会影响账号可用性。运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib visible_muse_weekly` 可用中英文模拟页面验证。

单独执行 `benchmark_account_switch` 可测量切号快照生成和 JSON 编码。设置环境变量 `AGENTME_BENCH_FULL_REPLY=1` 可在同一版本下对照完整返回。该开关仅用于测试。

---

## 参考与致谢

- 基于 [YANGXULE1412/multi-agent-account-manager](https://github.com/YANGXULE1412/Agent-Me)（原上游项目架构与协议实现）演进重构。
- 界面与配色参考 [jlcodes99/cockpit-tools](https://github.com/jlcodes99/cockpit-tools)。
- 原生协议直连思路参考 [qybaihe/botark](https://github.com/qybaihe/botark)，代理池粘性会话分流参考 [Resinat/Resin](https://github.com/Resinat/Resin)。
- 本项目基于 [Apache-2.0](LICENSE) 协议开源。
