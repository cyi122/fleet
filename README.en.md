# Fleet （舰队） — Multi-Agent Account Manager (cyi fork)

<p align="center"><img src="src-tauri/icons/icon.png" alt="舰队 Fleet" width="120" /></p>


[简体中文](README.md) | **English**

[![Release](https://img.shields.io/github/v/release/cyi122/fleet?style=flat-square&label=Release)](https://github.com/cyi122/fleet/releases)
[![Platforms](https://img.shields.io/badge/Platforms-iOS%20%7C%20Android%20%7C%20Windows-2ea44f?style=flat-square)](#download--installation)
[![License](https://img.shields.io/badge/License-Apache--2.0-blue?style=flat-square)](LICENSE)

[Features](#supported-services--key-features) · [Usage Guide](#core-usage-guide) · [Computer Use & MCP](#11-built-in-brain--localremote-computer-use) · [Screenshots](#screenshots) · [Download](#download--installation) · [Development](#local-development)


A cross-platform (iOS / Android / Windows; macOS builds from source) multi-account isolation and multi-agent group orchestration app built with Tauri 2. Installed app name: **舰队 (Fleet)**. Bring Muse, ChatGPT, Doubao, Qwen, DeepSeek, Gemini and more into one group chat. Free and open source, no membership, and no built-in API keys or quota — you add your own keys. Fork of [@ldjx7](https://github.com/ldjx7)'s [multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager), Apache-2.0, attribution retained.

## What's New in v0.3.10 (latest)
- Keyboard / Done: opening a chat no longer pops the keyboard up; it appears when you tap the input, and the Done button above the keyboard no longer gets in the way.
- Multiple bubbles: consecutive messages from a member show as separate bubbles instead of crowding or overwriting each other.
- Banner & unread dots: new-message banners are more accurate; unread dots clear once read and stay until you do.
- Long messages: long replies display and scroll more steadily, without freezing, jumping or truncation.
- Update check: human-readable notes only, no commit log; no false new-version prompt when already current.
- No built-in keys: the app ships with no API keys. Bring your own key for API members; web members just sign in. Downloads: [Releases](https://github.com/cyi122/fleet/releases/tag/v0.3.10) (iOS `.ipa` self-sign / Android `.apk` / Windows `setup.exe` / macOS `.dmg`).

## What's New in v0.3.2

- **Second-bubble fix**: when Muse / Xiaodou send two messages in a row, both arrive (streaming-chunk overwrite and history-pullback mis-anchoring fixed, covered by protocol-frame tests).
- **Group/single isolation**: group chats use dedicated conversations and no longer pollute single-chat history; per-round conclusion summaries sync back to single chat.
- API history filtered per model capability (non-vision models no longer 400 on image history); human-readable errors; context-limit auto-continue; disclaimer footers stripped.
- Streaming one-line collapse, keyboard avoidance, scroll anchoring, unread badges clearing on entry, no more stale update prompts.
- Earlier v0.3.1: ChatGPT web-member group auto-send, one-line reply collapse with avatar filter, dedicated conversation on first group entry, quota/rate-limit notices.

## What's New in v0.3.0

- **New Apple-style UI**: large titles, frosted bottom navigation, group member avatar row with presence dots, gradient bubbles, collapsible group control panel (Commander dispatch / Answer together, pick your commander, round limit; expanded on first open).
- **Official avatars everywhere**: home, groups, bubbles, commander picker, contacts and quota dashboard all use official provider icons.
- **API Vault**: keep all API keys in one place — view / copy / annotate anytime, pick a key when adding a member. Local-only, never uploaded, no lock.
- **Fuzzy model search & recommendations**: type a model name for instant dropdown matches; a recommended model is pre-selected with its reason (free quota / speed / Chinese / reasoning / context); Alibaba Bailian preset added.
- **Unread badges** on avatars, chat list and bottom navigation.
- **Update check**: single entry showing the current version, no GitHub API dependency, human-readable errors with a link to Releases.
- **New icon**: blue / teal / purple triple speech bubbles across iOS / Android / Windows.
- Supported models include **Muse, ChatGPT, Doubao, Qwen, DeepSeek, Gemini, Claude, Grok, Kimi, GLM** web members plus 20+ mainstream API presets.

## Security

- **No server of our own**: no accounts, no telemetry. Network traffic goes only to API providers you add, official sites of web members, GitHub Releases (update check), and sync you configure yourself (off by default).
- **API keys stay local**: member keys and the API Vault are stored on-device only (plaintext in local app data) and never uploaded. Use a device passcode and rotate keys if that matters to you.
- **Web-member sessions**: cookies live in per-account isolated WebView data and are sent only to the corresponding official site.
- **Encrypted backup & sync**: AES-256-GCM with your passphrase; longer is safer, and it cannot be recovered if lost. API keys may not be included in backups — keep your own copy.
- **Phone control (optional)**: off by default, local-network pairing, manually triggered; members never control your phone automatically.
- Report security issues via [Issues](https://github.com/cyi122/fleet/issues).

## Supported Services & Key Features

| Service | Status | Highlights |
| --- | --- | --- |
| **Muse · Meta** | Enabled | Isolated sessions, native Noise/Protobuf direct protocol (with rich-media delivery), email detection, quota breakdown & extra quota sync, Space preview |
| **Hark** | Enabled | Isolated sessions, native messaging & system-browser PKCE login (no cookie copy needed), email detection, daily/monthly quota sync |
| **Cue · Manus (`cue.im`)** | Enabled | Native RPC + Socket.IO streaming, Google OAuth auto-login, multi-role support (official Cloud Agents + isolated local custom roles), daily/extra credits sync |
| **Xiaodou · Doubao (Native)** | Enabled | Pure native streaming protocol for direct & group chats; sign in via SMS OTP, app QR scan, or Cookie without loading the web page |
| **ChatGPT · Dot** | Enabled | Official OpenAI OAuth PKCE (`localhost:1455` auto-callback), native `aeon` protocol for direct/group chat, real-time 5h/weekly limits & Credits sync |
| **ChatGPT / Claude / Gemini / DeepSeek / Kimi / Qwen / Grok / Codex (Web)** | Enabled | Isolated web-login sessions; single chat and group collaboration (web members speak in groups via hidden sessions) |
| **Instinct (Web)** | Enabled | `app.instinct.com` web login (SMS code), isolated session, single & group chat |
| **Built-in Brain / External API / CLI / Custom Sites** | Direct & Group | Built-in Brain with Vision, Computer Use & MCP tools; OpenAI-compatible APIs (auto model fetch), local CLI agents, and isolated custom web apps (ChatGPT, Claude, Gemini, etc.) |

- **Desktop Three-Column Layout, Custom Sorting & Compact Quota Indicators**:
  - Independently collapsible **Navigation** and **Account List** panels, drag-to-resize auto-collapse, and customizable **provider list order** and **group chat list order**.
  - Compact **quota progress bars and reset countdowns** on account rows, with a non-blocking hover card showing full quota, extra quota, and Credits details.
  - Built-in toolbar actions: **Smart Switch** (jump to the account with the most remaining quota on the same platform), **Sort by Quota**, **Refresh Quotas**, **Dashboard**, **+ Custom Site**, and configurable **default download directory**.
- **Built-in Brain & Local / Remote Computer Use**:
  - Configure a primary **Built-in Brain** model (presets for Magpie Local, OpenAI, OpenRouter, Gemini-compatible, DeepSeek, Ollama Local; Vision & automatic model list fetching supported). "Built-in" means the feature, **not quota** — cloud models need your own API key. Mobile devices maintain an independent local Brain without overwriting the desktop Brain.
  - Desktop exposes **10 native Computer Use tools** (accessibility UI tree, screenshot capture, mouse, keyboard, clipboard, app launcher, file read/write, shell execution, browser control, and sending local files back to chat), usable by **Muse / Hark / Cue as well as the Built-in Brain**.
  - Built-in **3-tier safety approval** (auto GUI + confirm Shell/file write, always ask, or auto with app blocklist), foreground app blocklist, per-run max step limit, and emergency stop shortcut **`Cmd/Ctrl+Shift+Esc`**; supports **end-to-end encrypted remote computer control** from synced phones or desktops via Self-Hosted Realtime Sync.
- **Bidirectional MCP Bridge (Local MCP Server + External MCP Clients)**:
  - **Local MCP Server**: Expose Fleet's desktop control tools on `127.0.0.1` via authenticated HTTP JSON-RPC 2.0 (`/mcp`), with one-click config copy for **Claude Code / Codex** (governed by your Computer Use approval policy).
  - **External MCP Clients**: Connect external **Stdio** or **HTTP (JSON / SSE + optional Bearer Token)** MCP servers (presets for Playwright, Desktop Filesystem, HTTP MCP) with one-click tool discovery for the Built-in Brain.
- **OS-Level Multi-Account Container Isolation**: Separate UUID `WKWebsiteDataStore` on macOS & iOS (iOS 17+), isolated WebView2 `UserDataFolder` on Windows, and isolated WebView `MULTI_PROFILE` on Android.
- **Native Lightweight Chat & Direct Protocol Channels (All Platforms)**:
  - **Muse**: GraphQL + `Noise_XX_25519_AESGCM_SHA256` encrypted WebSocket + Protobuf channel with automatic WebView fallback when restricted.
  - **Hark**: Native `/api/conversations/main`, `/api/sync/poll`, and `/api/messages/send` messaging with attachment download and PKCE + Loopback OAuth.
  - **Cue (`cue.im`)**: `UserService` / `SessionService` RPC + Socket.IO streaming with top **Role Bar** (**Sync Agents** for cloud Agents + **+ Role** for isolated local personas with separate history).
  - **Xiaodou / ChatGPT Dot**: Full native protocol channels (Dot includes `/backend-api/wham/usage` real-time quota sync) with lightweight messaging and on-demand WebView switching.
  - **Lightweight Chat Cards (One-Click Switch for Hark / Muse)**: Toggle native lightweight chat from the ⚡ icon on an account row or in **Account Settings** (or batch-switch all Hark/Muse accounts in Settings) to save RAM and switch instantly across dozens of accounts; switch back to **WebView** anytime for interactive verification.
- **Chrome / Edge Browser Companion Extension (Desktop)**:
  - Built-in Chromium extension (`v0.2.7`) letting you query any Fleet account directly from Chrome's side panel, attach page text/tabs/screenshots, or run multi-step browser automation (enforces manual approval before password/payment/delete/submit actions, with a live takeover overlay).
  - **Settings → Integrations** includes **Prepare & Open Extension Folder** for drag-and-drop installation, auto hot-reload when Fleet updates, silent `/health` probing, and full English / Chinese localization.
- **External IM Channels — WeChat iLink & QQ Bot (Desktop)**:
  - Connect **WeChat (QR binding)** or a **QQ Bot (`AppID` / `AppSecret`)** to message any Fleet direct account or group chat remotely from WeChat or QQ.
  - Supports sender allowlists (with one-click allow from recent senders) and **Smart Summary** or **All Member Replies** push modes.
- **Global Notebook with AI Read/Write (All Platforms)**:
  - **Markdown Global Notebook** (local-only by default; syncs only if you enable encrypted multi-device sync) supporting create, edit, pin, tags, Markdown preview, `.md` export, one-click **Save to notebook** on any AI reply, and inserting notes into chats.
  - Optional **Allow AI to Read/Write Notebook** setting lets direct chats, group chats, and the Browser Companion search, create, or append notes; full-note overwrites or deletions require explicit confirmation and support one-click **Undo**.
- **Multi-Account Group Collaboration & Rich Media (All Platforms)**:
  - Mix web-login, native protocol, and external API/CLI members in group chats on all platforms (web members speak in groups via hidden sessions; group records use dedicated conversations and do not pollute single chats), with **Cue role binding** and `@member(provider)` disambiguation.
  - **Commander Dispatch** (a designated Commander breaks down tasks, dispatches members in parallel, and synthesizes results over `1–3` rounds) and **Answer Together** by default, with **Review / A2A Relay** under More, with `@member`, `@provider`, and `@all` routing plus quota-aware fallback.
  - **Rich Media & File Previews**: Drag/paste/upload images, videos, and files (`≤ 20MB`) in both direct and group chats; inline preview for AI-returned images, videos, audio, code/docs, and multi-page **PDF rendering**, with one-click Save to Downloads.
  - Includes **Shared Context & Skills**, per-member system prompts, **Distill Conclusions**, **New Topic**, and custom site selector overrides.
- **Zero-Knowledge Multi-Device Encrypted Sync**:
  - Select specific accounts to sync/export and toggle **Include account proxy and pool settings** (off by default); syncs accounts, login cookies, groups, **proxy pools**, and **Global Notebook** notes.
  - **LAN QR Direct Sync**: Auto-filters TUN/virtual adapters to detect the physical LAN IP with `AES-256-GCM` encryption (auto-expires after 3 minutes or 3 pulls; iOS/Android native camera QR scan).
  - **Optional Cloudflare Encrypted Relay (Off by Default)**: Enable cross-network relay; the prefilled `https://sync.ldjx7.qzz.io` is the upstream author's relay, not this project's server — self-host [`relay-worker/`](relay-worker) and use your own address if that matters; one-time 256-bit key stays strictly in the QR/URI `#fragment`.
  - **Self-Hosted Realtime Sync & WebDAV**: Deploy your own zero-knowledge sync backend via **Docker** (`ghcr.io/ldjx7/diehao-sync-server:latest`, [`sync-server/`](sync-server)) or **Cloudflare Workers** ([`sync-server-cf/`](sync-server-cf), [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/cyi122/fleet/tree/main/sync-server-cf)) for millisecond WebSocket realtime sync of groups, direct chats, notes, and encrypted media; **WebDAV** auto-sync, 3-second post-change push, foreground recovery pull, and `maam-cloud-cfg://` quick-bind QR codes are also supported.
  - **`.maam` Encrypted Backup Files**: Non-destructive incremental merge export/import.
- **Keep-Alive Controls, Quota Polling & Cross-Platform Dynamic Proxy Pools (with Embedded Mobile sing-box)**:
  - Customize **Max keep-alive WebViews (`2–24`)**, **Idle background reclaim timeout**, **Background keep-alive / quota polling interval (`0–120` min)**, and **Keep only the active account alive per proxy**.
  - Per-account `HTTP / HTTPS / SOCKS5` proxies and **Router Proxy Pools across platforms** (embedded native **sing-box** on Desktop, iOS, and Android: Clash/Base64 subscriptions, `vmess/vless/ss/trojan/hysteria2/tuic/anytls`, region filter, real endpoint latency test, **IPv6 routing toggle**, **Bypass system TUN**, **Dynamic rotating mode** with `{account}` / `{session}` sticky IP + one-click **Rotate IP**, and `{rand}` per-connection rotation), plus **Global Pre-Proxy Chaining (`Frontline → Exit IP`)** without enabling a system proxy.
- **Bilingual UI, Font Scaling, Notifications & Shortcuts**:
  - Instant **English / 简体中文** switching, **UI & Font Zoom (`70%–150%`)** synced seamlessly with WebViews, system notifications + 4 built-in alert sounds or custom audio (`≤ 2MB`), `⌘1~9` / `Ctrl+1~9` switching, system tray minimize, and `SHA-256` verified in-app updates.

---

## Core Usage Guide

### 1. Application Settings (Desktop / Mobile)

Open **Settings** from the bottom-left on desktop (5 tabs: **General / AI & Sync / Notifications / Integrations / Network & Debug**) or **Me → Settings** on mobile:

| Setting | Default / Options | Description |
| --- | --- | --- |
| **Language** | `简体中文` / `English` | Switches the main interface immediately. |
| **Font & UI Zoom** | `70%–150%` (`80/90/100/110/125%`) | Live-previews both UI and embedded WebViews (`Cmd/Ctrl + +/-/0`, or `Ctrl + Scroll` inside WebView); cancels cleanly. |
| **Download directory** (Desktop) | System Downloads | Choose a custom local folder for chat attachments and WebView downloads, with one-click reset. |
| **Built-in Brain / Computer Use / MCP** | Sidebar Brain button | Configure the primary Brain model (with Vision), local/remote Computer Use policies & blocklist, Local MCP Server, and external MCP clients. |
| **Minimize to tray on close** (Desktop) | Enabled | Keeps tray icon and background protocol/IM channels running when closing the window. |
| **Auto-approve permission requests** | Enabled | Automatically approves safe read/write tool calls while blocking destructive actions (delete/logout/payment/password change). |
| **Enable direct protocol acceleration** | Enabled | Uses native channels for Hark / Muse / Cue / Xiaodou (Dot always uses native protocol), with automatic WebView fallback. |
| **Allow AI to read/write Global Notebook** | Enabled | Lets direct/group/browser agents read, create, and append notes; full overwrites and deletions require confirmation and can be undone. |
| **Keep only the active account alive per proxy** (Desktop) | Disabled | Releases previous same-provider background WebViews on account switch when sharing an IP (exempts dynamic rotating proxies). |
| **Max keep-alive WebViews / Idle reclaim** (Desktop) | `10` (`2–24`) / `30 min` | Caps concurrent background WebViews and reclaims idle tabs after timeout (`0` disables reclaim). |
| **Muse / Hark batch switch** (Desktop) | Quick action | Switch all Muse / Hark accounts to **Lightweight** mode or back to **WebView** in one click. |
| **Notifications & Sound** | Enabled + `Crystal` (`85%`) | Alerts on direct/group AI replies with 4 built-in sounds or custom `MP3/WAV/M4A/OGG` (`≤ 2MB`). |
| **Keep-alive / Quota interval** (Desktop) | `15 min` (`0–120`) | Controls background refresh/quota polling frequency (`0` = manual only). |
| **Chrome Companion & IM Channels** (Desktop) | Integrations tab | Configure bridge port/token, locate extension folder, and set up WeChat iLink / QQ Bot. |
| **Global shortcut** (Desktop) | `CommandOrControl+Shift+M` | Show/hide the main window from anywhere. |

<p align="center">
  <img src="docs/screenshots/desktop-v05-settings-general.png" alt="Desktop Settings: Language, Zoom, Keep-Alive & Direct Protocol" width="49%" />
  <img src="docs/screenshots/desktop-v05-settings-notify.png" alt="Desktop Settings: Notifications, Sounds, Polling & Shortcuts" width="49%" />
</p>

### 2. API Members, API Vault & Free Keys

1. Pick from 20+ presets (Groq, ModelScope, Bailian, Qwen, Kimi, GLM, SiliconFlow, OpenRouter, …) and enter your own API key; a recommended model is pre-selected with its reason, and manual model entry has fuzzy-search suggestions.
2. No key yet? Open the in-app **free-key guide** (Gemini AI Studio, Groq, ModelScope, OpenRouter, …), create a key, and paste it back. Keys stay on your device — never share them.
3. **API Vault** (Me page): view / hide / copy / annotate all keys in one place and pick one when adding a member. Local-only, never uploaded, no lock.

### 3. ChatGPT Dot & Xiaodou Native Setup

1. **ChatGPT · Dot**: Click `+ Add` next to `ChatGPT · Dot` and choose **Official OAuth Login** to authorize in your system browser (`localhost:1455` callback). 5-hour/weekly limits and Credits sync automatically.
2. **Xiaodou**: Click `+ Add` and connect via **SMS verification**, **Douyin/Doubao/Xiaodou app QR scan**, or **Cookie import**.

### 4. Cue Multi-Roles & Group Binding

1. Open any Cue chat to view the **Role Bar**: **Sync Agents** pulls official Cloud Agents; **+ Role** creates local custom personas with strictly isolated history and topics.
2. When configuring a group chat, bind a specific Cloud Agent or custom persona to any Cue member.

<p align="center">
  <img src="docs/screenshots/desktop-v05-cue-roles.png" alt="Cue Multi-Role Bar" width="84%" />
</p>

### 5. Multi-Account Group Chat & Rich Media

1. Click **Multi-AI Group Chat +** in the sidebar (or **Contacts → My Groups +** on mobile) and select WebView, native protocol, or **API/CLI** members.
2. Configure **Shared Context & Skills**, member prompts, **Commander**, **Distill Conclusions**, or **New Topic** in the top bar.
3. Choose **Commander Dispatch (1–3 rounds)** or **Answer Together** below the input box (Review / A2A Relay under More). Drag/paste images, videos, or files (`≤ 3` files, `≤ 20MB` each); AI-returned images, videos, audio, docs, and **PDFs** preview directly inline with Save to Downloads.

### 6. Proxy Pools, Subscriptions & Pre-Proxy Chaining

1. **Router Proxy Pool (Desktop / iOS / Android with embedded sing-box)**: Open **Proxy Pools** in the sidebar → **+ New Pool**. Add Clash/Base64 subscription URLs or node links (`vmess/vless/ss/trojan/hysteria2/tuic/anytls`) for region filtering, **IPv6 routing**, and real endpoint latency tests, or add manual `HTTP / HTTPS / SOCKS5` rules with port ranges and templates:

   ```text
   http://{account}:TOKEN@127.0.0.1:2260
   socks5://user-session-{session}:pass@us.example.com:1000
   socks5://user-session-{rand}:pass@us.example.com:1000
   http://127.0.0.1:17891-17895
   ```

   - Enable **Dynamic rotating mode** for residential rotating gateways, use `{session}` for sticky per-account IP (with one-click **Rotate IP** in Account Settings), or `{rand}` for per-connection IP rotation.
   - Check **Bypass system TUN** to avoid double-proxying loops with Clash/Shadowrocket.
2. **Global Pre-Proxy Chaining (`Frontline → Exit IP`)**: Select a frontline transit pool or manual proxy at the top of Proxy Pools, then enable **Via Global Pre-Proxy** on target accounts so residential exit IPs are reached through your transit node without enabling a system proxy.
3. **Mobile Proxy Support**: Both iOS and Android embed a native **sing-box** engine for subscription proxy pools and per-account `HTTP / HTTPS / SOCKS5` proxies (Android applies per-account WebView & download proxy routing via `ProxyController`).

<p align="center">
  <img src="docs/screenshots/desktop-v05-proxy-pool.png" alt="Router Proxy Pool & Global Pre-Proxy Chaining" width="84%" />
</p>

### 7. Cookie Import Login (Advanced, Optional)

Normally just sign in inside the app. If a service blocks embedded login, paste cookies exported from your own browser (Netscape `cookies.txt` or JSON) under **+ Add → Import Cookie (Optional)**; only cookies for that service's allowed domains are imported. Cookies are login credentials — export only from your own browser and never share them.

### 8. Multi-Device Encrypted Sync (Desktop ↔ iOS / Android)

1. Choose **LAN QR Sync** (default, physical LAN auto-detected, `AES-256-GCM`), **Cloudflare Zero-Knowledge Relay** (off by default; 256-bit key never leaves QR `#fragment`), **Cloud Auto-Sync** (**Self-Hosted Realtime Sync** via `ghcr.io/ldjx7/diehao-sync-server:latest` or Cloudflare Workers [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/cyi122/fleet/tree/main/sync-server-cf), plus **WebDAV** and `maam-cloud-cfg://` quick-bind QR), or **`.maam` Encrypted Backup Files**.
2. Optionally toggle **Include proxy & proxy pool settings**; syncs accounts, cookies, groups, proxy pools, and notes incrementally.

### 9. Chrome / Edge Browser Companion Extension (Desktop)

1. Go to **Settings → Integrations**, click **Apply & Enable** to start the `127.0.0.1` bridge and generate a pair token.
2. Click **Prepare & Open Extension Folder** to reveal `browser-extension` (or extract `account-manager-browser-extension.zip` from Releases).
3. Open `chrome://extensions` in Chrome or Edge, enable **Developer mode**, and drag the `browser-extension` folder onto the page (or use **Load unpacked**).
4. Open the extension side panel, enter the **Port** and **Pair Token**, and start chatting with your Fleet accounts or running browser automation tasks. Future updates reload automatically when idle.

### 10. External IM Channels & Global Notebook

1. **External IM Channels (Desktop Settings → Integrations)**: Add **WeChat iLink** (scan QR to link) or **QQ Bot** (`AppID` + `AppSecret`), choose a target account or group chat, configure the sender allowlist, and reply remotely from WeChat/QQ.
2. **Global Notebook (Sidebar → Notes)**: Manage Markdown notes, pin/tag items, export `.md`, or click **Save to notebook** on any chat message. AI note edits/deletes require confirmation and support **Undo**.

### 11. Built-in Brain & Local/Remote Computer Use

1. **Built-in Brain (Sidebar → Brain / Mobile Me → Local Brain)**:
   - Configure a primary OpenAI-compatible model (presets: **Magpie Local / OpenAI / OpenRouter / Gemini-compatible / DeepSeek / Ollama Local**), auto-fetch model lists, and enable **Vision** for screen understanding.
   - Mobile keeps its own local Brain config without overriding desktop; tap an online **`💻` Desktop Agent** in the mobile chat list to remotely control your computer.
2. **Local Computer Use (Brain → Computer Control)**:
   - Once **Allow AI assistants to control this computer** is enabled, **Muse / Hark / Cue as well as the Built-in Brain** can invoke 10 desktop tools (`desktop_ui_tree`, `desktop_screenshot`, `desktop_mouse`, `desktop_keyboard`, `desktop_clipboard`, `desktop_open`, `desktop_file`, `desktop_shell`, `desktop_browser`, `desktop_send_file`).
   - Choose among 3 approval modes (**Auto GUI + confirm Shell/file writes**, **Confirm every step**, or **Auto all with app blocklist**), configure a foreground app blocklist & max steps (`0` = unlimited), check macOS Screen Recording / Accessibility permissions, and abort anytime with **`Cmd/Ctrl+Shift+Esc`**.
3. **Encrypted Remote Computer Control**:
   - Sign into **Self-Hosted Realtime Sync** on desktop and enable **Allow synced devices to remotely control this computer** (off by default) to issue tasks, approve high-risk steps, and receive files from your phone or another synced desktop over end-to-end encryption.

### 12. Bidirectional MCP Bridge (Local MCP Server & External MCP Tools)

Manage both directions under Desktop **Brain → MCP Tools**:

1. **Local MCP Server (For Claude Code / Codex)**:
   - Enable the `127.0.0.1` HTTP JSON-RPC 2.0 MCP endpoint (`/mcp`, protocol `2024-11-05`) with custom port and Bearer Token authentication, and click **Copy Claude / Codex Config** to expose Fleet's desktop tools to external coding agents under your Computer Use approval rules.
2. **External MCP Clients (For Built-in Brain)**:
   - Connect **Stdio** or **HTTP (JSON / SSE + optional Bearer Token)** MCP servers (presets for **Playwright Browser**, **Desktop Filesystem**, and **HTTP MCP**), test & discover tools in one click, and let the Built-in Brain invoke them automatically.

---

## Screenshots

> Screenshots below are from the upstream version; the v0.3.x UI differs — judge by the installed app.

<p align="center">
  <img src="docs/screenshots/desktop-v05-overview.png" alt="Desktop Main Workspace" width="90%" />
</p>

<p align="center">
  <img src="docs/screenshots/desktop-group-chat.png" alt="Multi-Agent Group Chat" width="49%" />
  <img src="docs/screenshots/desktop-cookie-import.png" alt="Cookie Import" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/android-muse-accounts.png" alt="Android Muse Accounts" width="210" />
  <img src="docs/screenshots/android-hark-accounts.png" alt="Android Hark Accounts" width="210" />
  <img src="docs/screenshots/android-muse-chat.png" alt="Android Isolated Chat" width="210" />
  <img src="docs/screenshots/android-update-modal.png" alt="Android In-App Updater" width="210" />
</p>

---

## Download & Installation

Download installers from [GitHub Releases](https://github.com/cyi122/fleet/releases):

| Platform | File | Requirements |
| --- | --- | --- |
| macOS | No Release build yet | Build from source (see Local Development, macOS 14.0+) |
| Windows | `fleet-windows-x64-setup.exe` | x64 (Windows 10 / 11) |
| Android | `fleet-android-universal-release.apk` | Universal ABI (Android 7.0+) |
| iOS | `fleet-ios-unsigned.ipa` | Unsigned arm64 IPA (iOS 16.0+, self-sign) |
| Chrome / Edge Companion Extension | `account-manager-browser-extension.zip` | Load unpacked in Developer mode |

> File names follow the actual Release assets; if a platform has no asset in a release, it was not provided that time — do not download same-named packages from third-party sites.

- **Windows**: Click **More info → Run anyway** if SmartScreen prompts. Requires Microsoft Edge WebView2 Runtime (built into Windows 11).
- **Android**: Allow **Install unknown apps** when prompted; relies on Android System WebView `MULTI_PROFILE`.
- **iOS**: The IPA is unsigned — sign it yourself with Sideloadly / SideStore / AltStore (free Apple ID: 7-day expiry, max 3 sideloaded apps; paid certificate: ~1 year, a single explicit App ID holds only one app) and trust the developer profile in **Settings → General → VPN & Device Management**. Export an encrypted backup in the app before overwrite-upgrading. Optional phone control needs the open-source iCTRL packages (iOS 17.4+); see the in-app tutorial under Me → Phone Control.

---

## Local Development

Requirements: Node.js 22+, Rust 1.85+, Go 1.25+ (for mobile embedded sing-box), Android SDK + NDK 26+ for Android, macOS + Xcode for iOS.

```bash
npm ci
npm run tauri -- dev
npm run tauri -- build
bash scripts/build-ios-ipa.sh
cd relay-worker && npx wrangler deploy
cd sync-server && docker compose up -d
cd sync-server-cf && npx wrangler deploy
```

---

## Credits & License

- [qybaihe/botark](https://github.com/qybaihe/botark): Reference for native protocol direct workbench patterns (Muse Noise+Protobuf, Hark, and rich media).
- [Resinat/Resin](https://github.com/Resinat/Resin): Reference for sticky-session `{account}` proxy pool routing and failover design.
- Open-sourced under [Apache-2.0](LICENSE). Free, no membership, no built-in quota.
