<p align="center">
  <img src="website/assets/agentme-app.png" width="96" height="96" alt="Agent Me 应用图标">
</p>

<h1 align="center">Agent Me</h1>

<p align="center"><strong>简体中文</strong> | <a href="README.en.md">English</a></p>

基于 Tauri 2 构建的跨平台（macOS / Windows / Android / iOS）多 AI 账号隔离工作台、实时无感保活与多智能体协同平台。安装后应用名称为 **AgentMe**（仓库：**[YANGXULE1412/Agent-Me](https://github.com/YANGXULE1412/Agent-Me)**）。

## 界面预览

[![macOS 上的 Muse 工作台，左侧显示账号和剩余额度，中间为对话，右侧为定时任务](docs/screenshots/agentme-macos-workspace.png)](docs/screenshots/agentme-macos-workspace.png)

## 核心特性

### 1. 现代桌面工作台与左侧平台收纳
- **Muse 原生小组件（macOS 14 及以上）** 退出旧版并启动新版 AgentMe。在桌面空白处右击，选择「编辑小组件」，搜索 `AgentMe`，添加中号的「Muse 消息 · AgentMe」。如果曾添加「Muse · AgentMe」，请先移除旧组件。
  - 左侧显示主头像和最多三个副头像，点副头像切换摘要，点下方页码循环翻页。点消息或「快捷回复」展开所选会话的浮窗，点大头像进入主客户端。点组件不会发送消息或录音。
  - 添加后，AgentMe 在本机专用缓存中保存当前页的头像、名称、额度、重置时间、地区和主会话最近一条已完成回复的摘要（最多 120 字）。部分内容会隐藏。只有主动选中已回收的网页会话时，才会尝试在后台加载该会话。
  - 刷新时机由 macOS 安排，退出客户端后仍可能看到上次的内容。分享屏幕时请注意保护隐私。移除最后一个组件后，AgentMe 下次检测到时会清除专用缓存。
- **Muse 桌面卡片（macOS、Windows）** 打开「消息」，点击搜索框下方的「桌面卡片」。侧栏收起时，按 `⌘K` 或 `Ctrl+K` 搜索「卡片」，也可以右击菜单栏或托盘图标选择「Muse 桌面卡片」。
  - 点击小头像只切换卡片里的会话，点击大头像进入主窗口。悬停查看剩余额度、重置时间和节点。卡片默认不置顶，可点图钉置顶。
  - 点图钉旁的收起按钮，卡片变成置顶头像栏，显示主头像、最多三个副头像和未读角标。拖动顶部短横条移动，滚动或点底部箭头找其他会话，点任意头像展开该会话，并恢复原来的大小和置顶状态。
  - 网页会话会显示当前话题已加载的文字。展开的卡片在收到回复时更新，也会在可见时定期检查。系统小组件只展示已完成且可识别的回复摘要。网页输入框无法确认时，点大头像进入主窗口回复。
  - 长消息可滚动阅读。点「3 个选项」只跳转，点具体选项直接回复。语音默认「立即发」，可切到「先确认」核对收件人和文字。需要系统语音识别支持和麦克风权限。
  - 卡片会在桌面显示会话内容。共享屏幕前可以点 × 关闭，重新点击入口即可打开。退出 AgentMe 时卡片一起关闭。
- **轻量简洁双主题 UI** 支持亮色和暗色主题。可在顶部独立折叠 **「导航」** 和 **「列表」** 边栏，也可拖拽调整宽度。
- **左侧平台收纳器**：支持在左侧导航栏点击 **「平台」** 弹出勾选面板，自由决定哪些 AI 平台（Muse、Hark、Hey Momo、Cue、小豆、ChatGPT Dot 及自定义站点）固定在左侧栏，未固定的平台也可在面板中点击直达。
- **球形剩余额度进度条**：账号卡片、顶部标题栏与右侧详情抽屉均采用 SVG 环形进度条直观展示剩余额度与重置倒计时；悬浮弹出完整额度、额外额度与 Credits 详情卡。
- **支持全平台接入**：
  - **Muse · Meta**：独立会话隔离、Noise/Protobuf 加密通道（含富媒体回传）、自动读取账号昵称、额度明细同步。
  - **Hark**：独立会话隔离、PKCE 系统浏览器免粘贴授权、每日/每月双上限额度同步。
  - **Hey Momo** 在「平台」中选择 Momo 并新增账号，即可在隔离的内置网页中登录和聊天。桌面版点 Google 登录会打开系统浏览器中的 Momo 官网，浏览器登录状态不会自动传回内置页。要在内置页使用同一账号，请选已绑定的邮箱或手机号接收验证码。桌面群聊仅支持 Momo 本人的对话页和纯文本。已存在草稿时会停止，无法确认发送结果时不会自动重发。
  - **Cue（`cue.im`）**：原生 RPC + Socket.IO 流式协议、Google OAuth 免粘贴登录、多角色（官方 Agent + 自定义角色）。
  - **小豆（豆包原生通道）**：手机验证码、手机扫码、Cookie 三种方式免网页接入。
  - **ChatGPT · Dot**：OpenAI 官方 OAuth PKCE（`localhost:1455` 自动回调）、原生 `aeon` 协议直连与限额实时同步。
  - **外部 API / CLI / 自定义网页站点**：支持 OpenAI 兼容 API、本地 CLI（Claude Code / Codex 等）及任意隔离网页站点。

### 2. Z-Order 实时叠层 + 页面常驻保活（切过去直接打字）
- **Live Deck 实时叠层架构**：后台已预热网页不再 `hide()` 销毁帧缓存，而是保持在右侧真实视口尺寸下于底层待命；切号仅执行微秒级层级置顶与焦距唤醒，免去重复布局重排与等待。
- **Page Visibility 常驻钩子**：自动保持后台网页 `document.visibilityState === "visible"`，防止网页因切走而断开 WebSocket / SSE 连接或停止生成。
- **账号预热与内存管理**。桌面端默认最多保留 `6` 个账号网页，优先加载当前账号、设置为“保持就绪”的账号和常用账号。前台加载期间会暂缓后台预热，内存紧张时会收紧上限。
- **AES-256-GCM 加密 Cookie 保险库**：在系统休眠唤醒、定时巡检及退出软件时自动加密备份与续期会话，并在 **「设置 → 性能与保活」** 顶部提供 **「立即全量保活」** 入口。

### 3. 代理池路由与 Clash 一键节点绑定
- **桌面端节点与测速** 支持导入订阅和本机 Clash 配置。Mac 与 Windows 只打包 [Mihomo](src-tauri/notices/mihomo.txt) 和 Xray，无需另装 Clash。
- **Mihomo 为主，Xray 为辅**。订阅测速、账号连接和前置中转共用选核规则。Mihomo 优先处理兼容线路，包括可转换的 VLESS + XHTTP。仅在遇到需要兼容的 XHTTP 配置时启动 Xray，例如 VMess、Trojan 或部分 VLESS。两者都无法处理的节点会显示「不支持」，不参与自动选择。固定节点不可用时会报错，不会改走直连。
- VLESS 节点会保留订阅里的 `reality-opts.support-x25519mlkem768`。缺少该设置时，仅对 TCP + REALITY + Vision 默认开启。若原订阅明确关闭了开关，旧版导入的节点需要刷新订阅才能恢复原值。
- 代理池逐条显示测速结果和完成进度，优先显示 Mihomo 统一延迟。测速目标为 Google 或 Cloudflare 的 HTTPS 204 页面，账号线路验证单独访问对应服务。对比其他客户端时，请核对测试地址、统一延迟开关和是否绕过 TUN。
- **智能优选**按账号对应的平台检查可达性，再比较近期成功率与平均延迟。首次访问最多等候 400 毫秒的选线结果，未得到结果时先使用池内候选线路。当前线路健康时保持连接，固定节点和动态轮换继续使用各自的规则。
- 如果 Clash 开启 TUN 后，域名节点在本软件中超时，请检查是否启用「绕过 TUN」及物理网卡是否可用。Mihomo 只有在实际绑定物理网卡时才用 `223.5.5.5` 和 `119.29.29.29` 解析相应节点域名，以免物理线路连接到 TUN 返回的虚拟地址。测速和账号连接共用 `singbox_sidecar/mihomo_delay.rs` 中的配置。普通代理池与绕过 TUN 的代理池由 `mihomo_runtime.rs` 分开运行。

### 4. 多 AI 协同群聊、全局笔记本与外部消息通道
- 群聊支持**并行广播**、**串行交叉评审**、**接力协同 (A2A)** 和**指挥**，支持 `@` 点名、多模态文件互传与防循环保护。
- **临时组队**从单聊发起，由当前 AI 担任指挥。核对分工和成员后统一发送，完成后收起过程。原生单聊在原话题显示结论，网页单聊按账号查看本机任务。选择「保留为群聊」才会建立群聊。指挥汇总时每名成员最多提供 2,800 字，完整回复可在「查看分工」中阅读。
- **文档分析**可在本机预览 DOCX、XLSX 与带文字的 PDF。发送前逐人核对原件或正文，Muse、Hark 可接收原件。正文不包含图表或 OCR，超出上限时需要拆分。发送原件会包含文件内的隐藏内容。只向明确选择的成员派发，文档中的 `@` 不会增加收件人。结果未知时请先到原账号核对。
- **Muse 共享空间**从账号详情或手机快捷菜单选择已登录的 Muse 账号，打开官网或粘贴官方邀请链接。加入与权限确认都在官网进行。手机端点开缓存图片或视频可保存至相册，iOS 仅请求添加权限，Android 9 及以下由用户选择保存位置。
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

### 本机工具（桌面端开发版）

在「设置 → 高级与扩展」分别开启，重启后两项都关闭。

- **本机 MCP** 提供 stdio 配置。可信客户端调用 `agentme_status` 后，在 2 分钟内核对编号，选择一个已登录的 Hark 或小豆账号，授权 15 分钟。Hark 可能使用主会话上下文，建议使用专用账号。小豆请求新会话。断开或撤销后需要重新授权，已发出的请求无法收回。客户端没有桌面权限。
- **整机控制**目前支持应用内单聊和群聊发起的窗口切换、隐藏或最小化、恢复和临时草稿编辑。已有应用需能唯一识别。网页回复及覆盖、清空草稿逐步确认。任意输入、外发、删除文件、付款、改权限等未接入。通过托盘或 `Cmd/Ctrl + Alt + Shift + F12` 可急停并清空队列与临时草稿。

## 下载与安装

前往 **[GitHub Releases](https://github.com/YANGXULE1412/Agent-Me/releases)** 下载对应平台安装包：

- **macOS**：下载 `.dmg` 或 `.app.tar.gz`，将 `AgentMe.app` 拖入 `/Applications` 后启动。由于应用未购买 Apple 开发者公证，如系统提示“已损坏”或“无法验证开发者”，可执行：
  ```bash
  xattr -rd com.apple.quarantine /Applications/AgentMe.app
  ```
- **Windows**：下载 `-setup.exe` 安装运行。内置 Mihomo 和 Xray，使用 WebView2 隔离多个账号。
- **Android / iOS** 支持 ARM64 `.apk` 与未签名 `.ipa` 自签安装。手机可选手动代理、包含手动节点的代理池或直连。订阅节点和前置中转需要桌面端，手机会保留同步来的配置并提示重新选择线路。
- **自建零知识同步服务端**：提供 Docker 镜像 `ghcr.io/yangxule1412/agent-me-sync-server:latest`（[`sync-server/`](sync-server)）与 Cloudflare Workers 一键部署（[`sync-server-cf/`](sync-server-cf)）。

---

## 本地开发

环境要求：Node.js 22+、Rust 1.85+（macOS 构建需 Xcode；Android 构建需 Android SDK & NDK）。

```bash
npm ci
node scripts/fetch-mihomo.mjs
node scripts/fetch-xray.mjs
npm run tauri -- dev
npm run tauri -- build --config src-tauri/tauri.desktop.conf.json
```

### Muse 桌面卡片回归

在项目根目录运行 `node scripts/test-muse-card-entry.mjs`，用模拟数据验证主窗口的开启按钮、窄栏布局和命令面板。运行 `node scripts/test-muse-card-interactions.mjs`、`node scripts/test-muse-card-send-mode.mjs` 和 `node scripts/test-muse-card-web.mjs` 检查会话切换、长选项、发送边界、网页多段回复、生成状态和后台刷新。可用 `CHROME_BIN` 指定本机 Chrome 或 Chromium。这些测试不会使用真实账号、录音或发送消息。macOS 的语音权限需在打包后的应用中验证。

### 验证 macOS 小组件

macOS 构建需要 `xcrun`、Swift 编译器和 macOS 14 或更新的 SDK。打包会把扩展放在 `Contents/Helpers/AgentMe Muse.app/Contents/PlugIns/MuseWidget.appex` 下。无窗口的辅助程序负责转发点击和请求系统刷新。开发服务器不会向系统注册扩展。可用以下命令检查数据投影、时间线和安装包。

```bash
node scripts/test-muse-widget.mjs
node scripts/test-muse-card-collapse.mjs
xcrun swiftc -parse-as-library -target "$(uname -m)-apple-macosx14.0" src-tauri/native/muse-widget/Presentation.swift scripts/test-muse-widget.swift -o /tmp/agentme-widget-test
/tmp/agentme-widget-test
node scripts/check-muse-widget.mjs "src-tauri/target/release/bundle/macos/AgentMe.app"
```

通用包检查时在最后一条命令末尾加 `--universal` 并传入对应的应用路径。手工合并架构时分别签名 `mihomo`、`xray`，最后签名外层应用。递归强制重签会清除扩展沙盒权限。可用 `codesign --verify --deep --strict` 递归验证签名。首次试用时从系统组件库添加，分别检查未登录、消息、额度、切换和移除后的行为。

### 本地性能回归

用模拟账号和消息检查搜索顺序、额度与名称更新、切号快照和缩放预览的返回大小，无需登录。请在同一台机器、相同构建模式下对比多次运行的中位数。单项耗时不代表整次交互耗时。

```bash
node scripts/benchmark-search.mjs
node scripts/test-account-switch.mjs
node scripts/test-account-probes.mjs
node scripts/test-page-translation.mjs
node scripts/test-momo-chat.mjs
node scripts/test-route-selection.mjs
node scripts/test-muse-network.mjs
node scripts/test-teamwork.mjs
node scripts/test-chat-scroll.mjs
node scripts/test-document-preview.mjs
node scripts/test-local-controls.mjs
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib --quiet
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib --release --features tauri/custom-protocol benchmark_account -- --ignored --nocapture --test-threads=1
```

`test-document-preview.mjs` 使用已安装的 Chrome 或 Chromium，可用 `CHROME_BIN` 指定路径。在 macOS 上运行 `xcrun swift scripts/test-webview-readiness.swift` 可离线检查 WebKit 的渲染探针。配合 Rust 测试 `initial_proxy_load_tests` 检查后台预热 28 秒后首次切入是否重新获得 30 秒，以及旧回调和反复切换是否干扰新页面。

| 排查场景 | 主要入口 |
| --- | --- |
| 自动选线或旧测速结果 | `src-tauri/src/proxy_bridge/automatic.rs` 按账号和代理池版本区分样本。每次最多探测 3 个候选，平台探测共用 4 个并发名额。界面缓存见 `src/views/routePicker.ts` |
| 官网访问和相册 | `session_manager/muse_network.rs` 校验账号和链接，`session_manager/group_chat.rs` 校验缓存文件，`plugins/account-session` 负责原生保存 |
| 组队与附件 | `src/views/teamActions.ts` 和 `src/utils/documentPreview.ts` 准备确认内容，`session_manager/teamwork.rs` 负责派发和保留。临时任务不进同步包 |
| MCP 授权和桌面急停 | `src/views/localControls.ts` 与 `session_manager/local_controls/` 分别处理交互、连接、队列和系统适配。用模拟客户端和模拟执行器回归 |

#### 本地存储对比

运行 `node scripts/benchmark-storage.mjs`（Node 22.13+）。以下为一台 Apple Silicon Mac 上的合成样本。32 个账号、20,000 条消息，每次翻页读取 50 条。每种方案用 20 个新进程测量，保留系统文件缓存。各项依次列出中位数和 P95。

| 方案 | 账号读取 ms | 翻页 ms | 追加一条 ms | 追加字节数 | 峰值内存 MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| 整份 JSON | 13.420 / 13.636 | 0.016 / 0.018 | 17.213 / 18.748 | 6,651,877 / 6,654,883 | 117.8 / 117.9 |
| 分页 JSON | 0.062 / 0.083 | 0.092 / 0.106 | 4.583 / 5.144 | 3,341 / 6,347 | 42.1 / 42.1 |
| SQLite | 0.476 / 0.531 | 0.093 / 0.116 | 0.292 / 0.367 | 4,152 / 24,752 | 43.2 / 43.3 |

整份 JSON 翻页时数据已在内存。JSON 写入量按文件大小计算，SQLite 仅统计 WAL 增量，不含检查点。模拟原子替换或事务提交前中断，三种方案都能读回上一次完整结果。该测试仅测存储和 Node 进程内存，未计入原生窗口、渲染或网络。首屏可优先评估账号索引与历史分离，频繁追加消息可进一步评估 SQLite。本次保留现有 JSON 格式。

另用无头 Chrome 加载实际前端，在新页面中通过模拟 IPC 提供同一批账号。从启动 Node 读取进程计时，到可见账号行被点击并触发切换请求为止。20 轮的中位数和 P95 分别为整份 JSON 86.62 / 89.51 ms、分页 JSON 72.46 / 75.24 ms、SQLite 73.05 / 77.35 ms。此项为独立的模拟后端实验，不包含浏览器启动、脚本编译、原生窗口创建或登录网络耗时，不能推算安装版的冷启动时间。

#### 切号和缓存排查

聊天滚动位置由 `src/main.ts` 的 `saveChatMessageScrollPositions` 和 `restoreChatMessageScrollPositions` 维护。消息按页渲染，使用实际高度。查看历史时按消息 ID 和可见偏移恢复位置，拖动滚动条时暂缓重建当前消息区。用 `node scripts/test-chat-scroll.mjs` 在已安装的 Chrome 或 Chromium 中检查发送、连续回复、拖动、加载历史和 Android 页面缩放。可通过 `CHROME_BIN` 指定浏览器路径。

切号时，`storage.rs` 的 `ChatHistory` 在快照与保存任务间共享记录，写入时复制。存盘与同步仍使用原有 JSON 数组。若切号时消息回退，检查 `session_manager/mod.rs` 的 `for_account_switch` 与 `src/utils/accountSwitch.ts` 的 `restoreSwitchHistory`、`reconcileHistory`。群聊和私聊分别校验版本，省略的列表仅在版本一致时复用，否则重新读取完整状态。切号回复和补读结果都保留较新的消息列表，并按消息重放更新的流式内容。新版本的空数组表示清空。

若 Muse 额度不一致，检查 `session_manager/webview_scripts.rs` 的 `visibleMuseQuota`。对照设置页的周额度、额外额度和重置日期。周额度用完后，额外额度是否耗尽会影响账号可用性。运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib visible_muse_weekly` 可用中英文模拟页面验证。

额度详情的 `observedAtMs` 来自实际采集。重复读取缓存不会重置时间。`src/utils/quota.ts` 把没有时间或超过 15 分钟的样本标成缓存。后台到达的旧数据不能覆盖更新的样本。验证时对照侧栏、悬浮提示、账号详情及手机联系人页，确认周额度已用 3% 时剩余 97%。

排查账号首次显示慢时，分别测量启动到对话内容出现、点击账号到网页可交互的时间。前端在 `src/main.ts` 的 `bootstrap` 并行注册事件。桌面端在 `session_manager/webview_lifecycle.rs` 检查前台账号、容器绑定、导航代次、网址和输入控件，符合条件时可在图片加载完成前显示网页。Windows 代理窗口仍等待原生导航结果。移动端在需要校验已有资料时才枚举资料列表。

桌面端的 `WarmHistory` 参考近 7 天内最多 32 条成功使用记录和本次运行的前台切换。闲置回收默认 30 分钟，最近使用的少量网页可多保留一个周期。设为 0 可关闭按时间回收。检查 `has_active_work` 时覆盖群聊、单聊回复、浏览器操作和任务结束后超出上限的情形。Android 的 `RecentAccountPages` 根据可用内存保留 0 至 2 个最近页面。iOS 的 `AccountWebViewController` 在收到内存警告时降低已确认页面的例行检查频率。

Momo 的入口由 `providers.rs` 维护。登录页和聊天页共用地址，三端身份探针依据登录表单与对话输入框判断状态。桌面群聊由 `session_manager/momo_chat.js` 核对页面、收件人和回显。网页改版时用 `scripts/test-account-probes.mjs` 和 `scripts/test-momo-chat.mjs` 回归，再在测试账号中验证。

桌面代理排查顺序为 `singbox_sidecar/mihomo_config.rs` 的协议转换、`mihomo_runtime.rs` 的节点和中转端口、`mihomo_delay.rs` 的 URL 测速与状态校验，最后检查 `src/views/routePicker.ts` 的显示缓存。`singbox_sidecar` 是沿用的模块名，旧版 JSON 订阅仍可导入。准备好 Mihomo 和 Xray 后，可运行以下命令检查本地模拟线路、统一延迟和兼容配置。该命令跳过真实代理口测速。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --offline --locked --lib packaged_core_ -- --ignored --test-threads=1 --skip packaged_core_checks_selected_loopback_proxy
```

切换节点后若仍提示旧节点失效，检查 `src/utils/routeChecks.ts` 和 `proxy_bridge.rs` 的 `route_revision`。单账号保存后只复测该账号。代理池面板与账号详情都通过 `src/main.ts` 的 `testSavedAccountRoute` 手动测速。验证时让后台检测与手动测速交错返回，确认侧栏和详情采用手动结果。更换节点、原地编辑代理池或切换前置线路后，旧测速结果应失效。

节点在其他软件可用、账号页面却反复打不开时，区分节点测速、账号本地转发和网页导航。检查 `proxy_bridge.rs` 的 `accept_bridge_client`，确认连接在进入队列后被重置，原端口仍可接收下一个连接。Windows 还要检查 `platform.rs` 的 `WindowsNavigation`，旧导航的失败回调不能关闭新页面。运行 Rust 测试 `bridge_listener_survives` 和 `windows_navigation_ignores`，再用原绑定线路实机复测。

`verifyRouteSwitch` 单独验证所选线路到服务入口的连通性。登录状态和桌面 Muse 插件状态来自该账号已有的观测结果。原线路仍可选时，3 分钟内可切回。若实际线路在保存后才确定，最多再核验一次。验证时在首个请求返回前切回，确认较晚到达的旧结果不会改变当前线路状态。

Muse 插件在线数是所有账号的汇总。若当前账号报错，查看右栏对应行，代理隧道故障时先核对该账号的节点或系统代理。可单独重连失败账号。批量修改代理池后，`session_manager/mod.rs` 的 `pool_route_changed` 判断固定节点是否受影响，`session_manager/muse_browser_share.rs` 的 `prepare_muse_restarts` 只替换已登录账号的现有通道。运行 `node scripts/test-account-switch.mjs` 验证多账号提示和过期检测结果。

Muse 昵称不更新时，先检查 `src-tauri/src/session_manager/agent_name.js`。四端共用这段脚本，识别聊天顶部头像下方和资料卡头像与状态之间的名字。仅在有聊天输入框且没有可靠昵称时，才用「聊天 — 昵称」格式的页面标题兜底。桌面端在两次常规检查之间只检查前台账号的昵称标签和接口值是否变化。预热、连接状态和未读数不能替代已确认的昵称。

继续检查 `webview_lifecycle.rs` 的 `apply_detected_agent_name_locked`、`sync_ops.rs` 的 `merge_synced_account_identity` 和前端 `sidebarAccountName`。左栏优先显示 Muse 昵称，手动备注仍可搜索。运行 `node scripts/test-account-probes.mjs`、`node scripts/test-account-switch.mjs` 和 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib agent_name` 验证连续改名、短暂打开资料卡、切号及重启后的显示。Windows 实机验收时，在聊天页和资料卡各改名一次，再切回原账号核对左栏和窗口标题。

若左栏可切号但个别 Muse 网页无法输入或关闭资料页，先区分整页无响应和图片加载慢。检查 `webview_scripts.rs` 的 `appendRawEmails` 和 `webview_lifecycle.rs` 的 `identity_probe_channel`。长段内嵌图片数据曾导致网页主线程长时间忙于文本匹配。原生端等待超时后，脚本可能还在执行，同一页面需等回调完成或释放后再检测。运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --lib identity_probe` 覆盖长文本、超时、切页和迟到的回调。手动重载网页前先保留未发送的草稿。

Android 的 `AccountWebActivity.kt` 和 iOS 的 `AccountWebViewController.swift` 各自内嵌检测脚本。主页面和弹窗分别限制在途检测，切换文档时忽略旧回调。运行 `node scripts/test-account-probes.mjs` 用模拟页面检查桌面和两个移动端的脚本，真机另测切号、前后台切换和重载后的输入响应。

桌面右栏的 `renderMuseTabActivities` 在任务栏按标签显示最近一次本机操作，点击对应状态可切换标签。后台任务不切换当前页。新建标签与网页加载分开确认，30 秒未收到结果时显示“结果未确认”。复测两个账号交错操作、重建标签、断线和关闭标签，确认旧回执不会覆盖新页面。单步操作完成仅代表本机收到回执，整项任务以 Muse 对话为准。

在桌面内置浏览器点刷新旁的翻译图标，当前页的普通正文和滚动加载的新文字会分批发送给 Google 翻译为简体中文。跳过表单、密码框和编辑区，敏感信息也可能出现在普通正文中，请勿在敏感页面开启。再次点击恢复原文，切走暂停新批次，换网址后需重新开启。仅处理主文档文字，不处理图片和嵌入网页。遇到限流可稍后重试。排查入口为 `src/utils/pageTranslation.ts` 和 `src-tauri/src/session_manager/page_translation.{js,rs}`，默认测试只用模拟内容。

下载入口没有更新红点时，先确认 `updater.rs` 返回的 `hasUpdate`，再检查 `runCheckForUpdates`、`railPanel.ts` 和 `desktop-wx.css`。收起侧栏会隐藏按钮的文字，红点独立显示。复测有新版、版本追平及检查暂时失败时上次有效结果的保留。

Windows 检查更新时若白块只覆盖账号网页区域，检查 `webview_lifecycle.rs` 的 `initial_account_child_position` 和 `attach_desktop_account_webview_once`。WebView2 子窗口先在可视区外创建，加入窗口后再按当前账号和弹窗状态布局。冷启动时打开更新弹窗，连续重新检查并等待后台账号预热，确认弹窗始终可见，关闭后仍能切换账号。

单独执行 `benchmark_account_switch` 可测量切号快照生成和 JSON 编码。设置环境变量 `AGENTME_BENCH_FULL_REPLY=1` 可在同一版本下对照完整返回。该开关仅用于测试。

`manager-state-changed` 的首次事件携带完整聊天列表。后续由 `session_manager/mod.rs` 的 `prepare_snapshot_event` 分别判断群聊、私聊是否变化，前端沿用切号时的版本校验与补读逻辑。`benchmark_account_events` 用 32 个账号和 2 万条消息对比首次事件与仅更新额度时的 JSON 大小，并记录后续事件准备和编码的耗时中位数。

---

## 参考与致谢

- 基于 [ldjx7/multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager) 演进重构。
- 原生协议直连思路参考 [qybaihe/botark](https://github.com/qybaihe/botark)，代理池粘性会话分流参考 [Resinat/Resin](https://github.com/Resinat/Resin)。
- 本项目基于 [Apache-2.0](LICENSE) 协议开源。

## Agent Me 建议群

<p align="center">欢迎用 QQ 扫码入群，分享使用体验、反馈问题或提出功能建议。</p>
<p align="center">
  <a href="docs/agentme-qq-feedback.jpg"><img src="docs/agentme-qq-feedback.jpg" width="320" alt="Agent Me 建议群的 QQ 入群二维码"></a>
</p>
