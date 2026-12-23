# Agent Me

[简体中文](README.md) | **English**

Cross-platform (macOS / Windows / Android / iOS) multi-account AI isolation cockpit, always-live session workbench, and multi-agent collaboration suite built with Tauri 2. Installed app name: **AgentMe** ([YANGXULE1412/Agent-Me](https://github.com/YANGXULE1412/Agent-Me)).

## Screenshots

[![Muse on macOS with account quotas on the left, chat in the center, and scheduled tasks on the right](docs/screenshots/agentme-macos-workspace.png)](docs/screenshots/agentme-macos-workspace.png)

<p align="center">
  <a href="docs/screenshots/desktop-group-chat.png"><img src="docs/screenshots/desktop-group-chat.png" width="61%" alt="Four AI agents reviewing a technical proposal in a desktop group chat"></a>
  <a href="docs/screenshots/android-muse-accounts.png"><img src="docs/screenshots/android-muse-accounts.png" width="18%" alt="Muse accounts and remaining quotas on Android"></a>
  <a href="docs/screenshots/android-muse-chat.png"><img src="docs/screenshots/android-muse-chat.png" width="18%" alt="Muse chat on Android"></a>
</p>

<p align="center"><sub>macOS workspace · Multi-agent group chat · Android accounts and chat</sub></p>

## Key Features

- **Modern Cockpit UI & Left-Rail Collector** supports light and dark themes, collapsible sidebar and list columns, and SVG rings showing remaining quota. The **Platform Collector** lets you choose which AI platforms stay pinned on the left rail.
- **Native Account Isolation & Multi-Provider Support**: Dedicated `WKWebsiteDataStore` / WebView2 `UserDataFolder` / Android `MULTI_PROFILE` isolation for **Muse**, **Hark**, **Hey Momo**, **Cue**, **Xiaodou**, **ChatGPT Dot**, plus OpenAI-compatible APIs, local CLI agents, and custom websites.
- **Zero-Wait Live Deck Keep-Alive**:
  - Background warm WebViews stay rendered at real viewport dimensions behind the active layer (`Live Deck`) instead of calling `.hide()` or tearing down GPU frames.
  - Injects an always-visible `document.visibilityState` hook so background AI chats stay WebSocket-connected and keep working, then brings your target account to front in `<5ms` with automatic composer focus.
  - Backed by an AES-256-GCM **Encrypted Cookie Vault** for persistent keep-alive across sleep/wake and restarts.
- **Momo sign-in on desktop** opens the official Momo site in your system browser when you choose Google. Browser sign-in does not transfer to the embedded page. Use a verification code sent to your linked email or phone to sign in there.
- **Clash Discovery, Proxy Pools & Per-Account Nodes**: Auto-detect local Clash Verge / Mihomo / ClashX setups or import subscription URLs, test node latency, and bind independent proxy nodes and timezones per account. Desktop builds use [Mihomo](src-tauri/notices/mihomo.txt) first for supported routes and latency checks, including compatible VLESS over XHTTP. Xray starts only for XHTTP configurations that require it. Unsupported nodes are excluded from automatic selection. A pinned node that cannot run returns an error without switching to a direct connection. Results appear as nodes finish. When bypassing an active TUN via a physical interface, Mihomo uses 223.5.5.5 and 119.29.29.29 for the affected node hostnames to avoid dialing virtual addresses.
- **Multi-AI Group Chat, Notebook & IM Channels**: Parallel, Review, A2A Relay, and Commander orchestration modes; shared Global Markdown Notebook; WeChat iLink (QR) & QQ Bot bridges.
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

---

## Acknowledgements & License

- Agent Me builds on [ldjx7/multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager).
- The native protocol integration draws on [qybaihe/botark](https://github.com/qybaihe/botark), and proxy pool routing draws on [Resinat/Resin](https://github.com/Resinat/Resin).
- Licensed under [Apache-2.0](LICENSE).
