<p align="center">
  <img src="website/assets/agentme-app.png" width="96" height="96" alt="Agent Me app icon">
</p>

<h1 align="center">Agent Me</h1>

<p align="center"><a href="README.md">简体中文</a> | <strong>English</strong></p>

Cross-platform (macOS / Windows / Android / iOS) multi-account AI isolation cockpit, always-live session workbench, and multi-agent collaboration suite built with Tauri 2. Installed app name: **AgentMe** ([YANGXULE1412/Agent-Me](https://github.com/YANGXULE1412/Agent-Me)).

## Screenshots

[![Muse on macOS with account quotas on the left, chat in the center, and scheduled tasks on the right](docs/screenshots/agentme-macos-workspace.png)](docs/screenshots/agentme-macos-workspace.png)

## Key Features

- **Modern Cockpit UI & Left-Rail Collector** supports light and dark themes, collapsible sidebar and list columns, and SVG rings showing remaining quota. The **Platform Collector** lets you choose which AI platforms stay pinned on the left rail.
- **Native Account Isolation & Multi-Provider Support**: Dedicated `WKWebsiteDataStore` / WebView2 `UserDataFolder` / Android `MULTI_PROFILE` isolation for **Muse**, **Hark**, **Hey Momo**, **Cue**, **Xiaodou**, **ChatGPT Dot**, plus OpenAI-compatible APIs, local CLI agents, and custom websites.
- **Zero-Wait Live Deck Keep-Alive**:
  - Background warm WebViews stay rendered at real viewport dimensions behind the active layer (`Live Deck`) instead of calling `.hide()` or tearing down GPU frames.
  - Injects an always-visible `document.visibilityState` hook so background AI chats stay WebSocket-connected and keep working, then brings your target account to front in `<5ms` with automatic composer focus.
  - Backed by an AES-256-GCM **Encrypted Cookie Vault** for persistent keep-alive across sleep/wake and restarts.
- **Momo sign-in on desktop** opens the official Momo site in your system browser when you choose Google. Browser sign-in does not transfer to the embedded page. Use a verification code sent to your linked email or phone to sign in there.
- **Clash Discovery, Proxy Pools & Per-Account Nodes**: Auto-detect local Clash Verge / Mihomo / ClashX setups or import subscription URLs, test node latency, and bind independent proxy nodes and timezones per account. Desktop builds use [Mihomo](src-tauri/notices/mihomo.txt) first for supported routes and latency checks, including compatible VLESS over XHTTP. Xray starts only for XHTTP configurations that require it. Unsupported nodes are excluded from automatic selection. A pinned node that cannot run returns an error without switching to a direct connection. Results appear as nodes finish. When bypassing an active TUN via a physical interface, Mihomo uses 223.5.5.5 and 119.29.29.29 for the affected node hostnames to avoid dialing virtual addresses.
- On desktop, Mihomo routes with the same DNS policy share an HTTP listener on `127.0.0.1`. AgentMe generates separate credentials for each route and rotates them when the core is replaced. Account WebViews, connection tests and Xray may use additional local ports.
- VLESS imports preserve the subscription’s `reality-opts.support-x25519mlkem768` setting. When absent, it defaults to enabled only for TCP with REALITY and Vision. Refresh older imports to recover an explicit off setting.
- **Automatic routing** checks the account’s target service, recent success rate and average latency. Healthy connections remain in place. Fixed routes and rotating pools keep their existing behavior.
- **Temporary teams** let the current assistant delegate a task to confirmed participants. Inspect the result in the original native topic or the account’s web task panel. Keep the team as a group only when needed.
- **Documents and media** support local DOCX, XLSX and text PDF previews. Check the recipient list and each delivery format before sending. Original documents include hidden content. Mobile devices can save cached images and videos to Photos or a user-selected destination on older Android versions.
- **Muse Network** opens the official page or invitation under the selected account. Joining and permissions stay on the official site.
- **Group chat** supports Parallel, Review, A2A Relay and Commander modes. The shared Markdown notebook and WeChat iLink and QQ Bot bridges remain available.
- **Local tools in desktop development builds** start disabled. Authorize a trusted MCP client for one Hark or Xiaodou account for 15 minutes. Hark may use existing conversation context. Desktop control has a separate switch and currently supports running apps and temporary drafts. Stop it from the tray or press `Cmd/Ctrl + Alt + Shift + F12`.
- **Chrome Browser Companion**: One-click launch local Chrome with auto-paired extension (`browser-extension/`) and **One-Click Chrome Cookie Import** right inside AgentMe.
- **Automation, Failover & In-App 7-Day Metrics**: Customizable low-quota alerts (`10%` default) with automatic standby failover, per-account **Scheduled Tasks** (daily or interval), and an in-app **7-Day Call & Latency Ranking** tab.
- **Multi-Source In-App Updater**: Checks `GitHub Releases`, `GitHub Raw` (`updates/latest.json`), `jsDelivr CDN`, and `GitHub Latest API` with HTTPS host validation and SHA-256 verification.

---

## Downloads & Installation

Grab builds from **[GitHub Releases](https://github.com/YANGXULE1412/Agent-Me/releases)**:

- **macOS**: Drag `AgentMe.app` into `/Applications`. Because builds are not Apple-notarized, if Gatekeeper warns the app cannot be opened, run:
  ```bash
  xattr -rd com.apple.quarantine /Applications/AgentMe.app
  ```
- **Windows**: Run the `-setup.exe` installer (bundles Mihomo, Xray and isolated WebView2 profiles).
- **Android / iOS**: ARM64 `.apk` and unsigned `.ipa` builds.
- **Self-Hosted Sync**: Docker image `ghcr.io/yangxule1412/agent-me-sync-server:latest` ([`sync-server/`](sync-server)) or Cloudflare Workers ([`sync-server-cf/`](sync-server-cf)).

---

## Development

Requires Node.js 22+ and Rust 1.85+.

```bash
npm ci
node scripts/fetch-mihomo.mjs
node scripts/fetch-xray.mjs
npm run tauri -- dev
npm run tauri -- build --config src-tauri/tauri.desktop.conf.json
```

See the [local regression checks](README.md#本地性能回归) for the synthetic routing, collaboration, permission and WebKit tests. Run `node scripts/benchmark-storage.mjs` with Node 22.13+ to compare whole-file JSON, paged JSON and SQLite with synthetic accounts and messages. The app retains its JSON store.

---

## Acknowledgements & License

- Agent Me builds on [ldjx7/multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager).
- The native protocol integration draws on [qybaihe/botark](https://github.com/qybaihe/botark), and proxy pool routing draws on [Resinat/Resin](https://github.com/Resinat/Resin).
- Licensed under [Apache-2.0](LICENSE).

## Agent Me Feedback Group

<p align="center">Scan the code with QQ to join the group, report bugs, or suggest features.</p>
<p align="center">
  <a href="docs/agentme-qq-feedback.jpg"><img src="docs/agentme-qq-feedback.jpg" width="320" alt="QR code to join the Agent Me feedback group on QQ"></a>
</p>
