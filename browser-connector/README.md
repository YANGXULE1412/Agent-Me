# 在 Muse 对话中操作 AgentMe 右栏（0.8.9）

AgentMe 0.8.9 默认通过内置官方协议原生直连，让已登录的 Muse 账号直接操作右侧内置浏览器（macOS 使用 WKWebView，Windows 使用 WebView2），无需安装外部 Chrome 扩展，也无需额外填写中转地址或设备密钥。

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

## 可选独立入口：外部 MCP 中转（Sync Server / Connector）

如需让外部 MCP 客户端通过中转服务访问 AgentMe 右栏，可以使用自建中转（`sync-server` / `sync-server-cf` 或独立脚本 `browser-connector/server.mjs`）：

1. 运行 `node browser-connector/server.mjs`（默认监听 `127.0.0.1:8787`），或部署 `sync-server` / Cloudflare `sync-server-cf`。
2. 调用 `/v1/browser/device/register` 注册配对密钥；多 Muse 成员共用设备时在 `members` 数组中为每个成员分配独立的 `account` 与 `museKey`，服务端会按 Bearer 凭据严格绑定调用身份（`/mcp` 或 `/mcp/<account>`）。
3. 桌面端调用 `/browser/device/start`、`/browser/device/poll`、`/browser/device/result` 建立并维持租约。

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
