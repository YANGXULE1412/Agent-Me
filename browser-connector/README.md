# 在 Muse 对话中操作 AgentMe 右栏

AgentMe 桌面版默认通过内置的原生通道连接 Muse，让已登录的 Muse 账号直接操作右侧内置浏览器（macOS 使用 WKWebView，Windows 使用 WebView2），无需安装外部 Chrome 扩展，也无需额外填写中转地址或设备密钥。

## 默认用法：原生浏览器直连

1. 登录至少一个 **Muse** 账号后，点击主窗口右上角的 **「内置浏览器」** 展开右侧浏览栏。
2. 右栏顶部标签栏右侧会显示 **「Muse 插件 · N 在线」** 状态胶囊；点击可展开控制面板：
   - **开启官方原生直连**（默认开启）：应用启动或账号登录完成后自动连接全部已登录 Muse 账号；
   - **全部重连**：如网络切换或睡眠恢复后需要重建通道，点击一次即可重新发起直连；
   - **已登录 Muse 通道状态**：实时展示每个 Muse 账号的直连状态与独立标签页计数。
3. 直接在任意已登录的 Muse 对话中让它打开网页、搜索、读取或填写表单即可。每个账号操作各自归属的独立标签页，密码、验证码及支付卡号等敏感字段会自动脱敏；站点阻止规则会在导航发出前生效。

## 非 Muse 账号的右侧控页开关

Cue、Hark、Dot 等非 Muse 账号打开右栏后，标签栏右侧提供独立的 **「自动控页 · 开 / 关」** 切换按钮：
- **开**：包含网址或明确网页操作意图的提问会转为控制右栏网页；
- **关**：普通对话正常发送给模型，仅显式以 `/web `、`/browser ` 或 `@浏览器 ` 开头的指令才会操控右栏网页。

## 右栏宽度与网页操作

拖动分隔条或改变窗口大小时，右栏按剩余空间排版。工具栏放不下时会换行，网页从工具栏下方开始显示。普通网页保持原比例，有固定最小宽度的网页会在超出右栏时缩小，拉宽后恢复。站点自行设置缩放比例时优先保留站点设置。Muse 可以读取和操作网页，内置通道不提供网页截图或保存截图。

若网页右侧被截断，先检查 `src/views/builtinBrowserPane.ts` 和 `src/styles/builtin-browser.css` 的工具栏高度，再核对 `src/main.ts` 中的 `syncBuiltinBrowserLayoutToBackend` 和 `src-tauri/src/builtin_browser_fit.js`。验证时分别打开自适应页面和固定宽度页面，来回拖动分隔条，检查最右列、点击位置及恢复后的字号。

页面加载后，若容器内部新增或移除宽表格，右栏会重新测量内容。页面裁剪了横向溢出时，测量会排除屏幕外的菜单。若划词按钮偏离选区，检查 `src-tauri/src/builtin_browser.rs` 中 `showSelBubble` 的坐标和缩放补偿。

已有标签页时，拖动分隔条的中间帧会传入 `previewOnly`。后端 `set_builtin_browser_layout` 继续校验线路并调整窗口，省去逐帧读取网址和标题。松手或取消拖动后，即使尺寸与最后一帧相同，也应刷新一次完整状态。排查时同时核对宽度、活动标签的地址和标题。

## 排查新标签页空白

「在线」表示账号通道已连接。确认一次操作成功，需要看到同一标签页的地址变成目标地址或其跳转地址，并能从该页读回内容。若界面提示结果未知，先重新读取当前标签，避免重复提交表单。标签页被回收后恢复失败时，可再次点击该标签或刷新。如果重建了视图，先重新准备页面并读取控件。

## 可选的外部 MCP 中转

默认的桌面直连无需配置 MCP。以下接口供独立客户端集成使用。各入口的设备与工具请求都需要各自的 Bearer 凭据。请勿把凭据写进文档、代码或日志。

| 实现 | 配对方式 | 设备端 POST | MCP 入口 |
| --- | --- | --- | --- |
| `sync-server` 或 `sync-server-cf` | `POST /v1/browser/device/register` | `/browser/device/start`、`/browser/device/poll`、`/browser/device/result`、`/browser/device/stop` | `/browser/mcp` 或 `/mcp`，也支持在路径末尾添加成员标识 |
| `browser-connector/server.mjs` | 启动前通过环境变量 `AGENTME_BROWSER_PAIRS` 配置，不提供注册接口 | `/device/start`、`/device/poll`、`/device/result`、`/device/stop` | `/mcp` |

独立脚本要求 `AGENTME_BROWSER_PAIRS` 是非空 JSON 数组。每组包含主账号的 AgentMe UUID `account`、设备端的 `deviceKey` 和主账号的 `museKey`。可选的 `members` 数组最多包含 63 个成员，每个成员提供独立的 `account` 和 `museKey`。账号不可跨组重复。每个密钥都必须唯一，由 32 至 160 个英文字母、数字、下划线或短横线组成。

配置好环境变量后运行 `node browser-connector/server.mjs`。脚本只监听 `127.0.0.1`，默认端口为 `8787`，可用 `PORT` 更改。设备端还需要实现上述租约和结果回传流程。

## 本地验证

```bash
# 独立中转服务单测
node --test browser-connector/server.test.mjs

# 自建 Rust 中转与同步集成测试
cd sync-server && cargo test

# Cloudflare Durable Object Worker 中转测试
cd sync-server-cf && npm test

# 桌面端原生桥与共享逻辑单元测试
cd src-tauri && cargo test
```
