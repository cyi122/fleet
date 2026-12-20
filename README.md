# 舰队（叠号 cyi 修改版） (Multi-Agent Account Manager — cyi fork)

<p align="center"><img src="src-tauri/icons/icon.png" alt="舰队 Fleet" width="120" /></p>


> 本仓库是 [@ldjx7](https://github.com/ldjx7) 原项目 [叠号](https://github.com/ldjx7/multi-agent-account-manager) 的二次修改版，遵循 Apache-2.0 协议，保留原作者署名与许可证。感谢原作者开源。
>
> This is a modified fork of the original project by [@ldjx7](https://github.com/ldjx7): [multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager), licensed under Apache-2.0 with original attribution retained. Thanks to the original author for open-sourcing it.
>
> cyi 修改版主要改动 / Changes in this fork: 20+ 主流大模型 API 预置（Groq、魔塔、通义、Kimi、GLM、硅基流动等）/ 20+ mainstream LLM API presets; 移除作者赞助、交流群与内置额度入口，不内置任何 API Key/额度，需填自己的 / removed donation, community and built-in quota entries; no built-in API keys or quota — you add your own; 群聊模式简化为「指挥官派活 / 一起回答」，组长可自选 / simplified group modes with selectable commander; 外部链接跳系统浏览器、中文系统弹窗、拖动排序与收起选项等移动端体验修复 / mobile UX fixes.
>
> 本应用免费，没有会员，不内置任何 API Key/额度，API 成员需填你自己的 API Key。/ This app is free with no membership and no built-in API keys or quota; API members use keys you add yourself.


**简体中文** | [English](README.en.md)

[![Release](https://img.shields.io/github/v/release/cyi122/fleet?style=flat-square&label=Release)](https://github.com/cyi122/fleet/releases)
[![Platforms](https://img.shields.io/badge/Platforms-iOS%20%7C%20Android%20%7C%20Windows-2ea44f?style=flat-square)](#下载与安装)
[![License](https://img.shields.io/badge/License-Apache--2.0-blue?style=flat-square)](LICENSE)

[支持服务](#支持服务与核心特性) · [使用说明](#核心功能使用说明) · [界面预览](#界面预览) · [下载与安装](#下载与安装) · [本地开发](#本地开发)

基于 Tauri 2 构建的 AI 助手多账号隔离、多智能体群聊编排应用，支持 **iOS / Android / Windows**，安装后应用名称为 **舰队**。把 Muse、ChatGPT、豆包、千问、DeepSeek、Gemini 等主流大模型拉进同一个群，一起干活。

## v0.3.10 最新版
- 键盘／Done：进会话不再自动弹键盘，点输入框才弹；键盘上方的 Done／完成按钮不再挡事，收起键盘更顺手。
- 多气泡：成员连发多条消息时逐条拆开显示，不再挤成一团或互相覆盖。
- 横幅与红点：新消息横幅提醒更准；未读红点看过就消，没看的不漏。
- 长消息：长回复的显示和滚动更稳，不再卡住、跳动或看不全。
- 检查更新：更新说明只说人话，不再把提交记录贴出来；已经是最新版时不再误报有新版。
- 不内置 Key：应用不内置任何 API Key。API 成员请填自己的 Key，网页成员登录即可。下载见 [Releases](https://github.com/cyi122/fleet/releases/tag/v0.3.10)（iOS `.ipa` 需自签 / Android `.apk` / Windows `setup.exe` / macOS `.dmg`）。

## v0.3.8
- 修复首字问题；协议网页切换。
- 已知问题：存在卡顿；刷新按钮缺失。

## v0.3.2 修复版

- 第二气泡根治：Muse / 小豆连发两条消息时两条都到（小豆流式分片覆盖、Muse 历史回拉定位错位均已修复并有协议帧测试）。
- 群聊与单聊隔离：群聊走专属对话，不再污染单聊记录；每轮结论摘要同步回单聊。
- API 历史按模型能力过滤（非视觉模型不再因图片历史报 400）；错误提示改人话；上下文超限自动续聊；回复尾部免责声明自动剥离。
- 流式回复一行收纳、键盘避让、单聊滚动锚定、未读角标进会话清零；启动更新弹窗不再误报旧版本。
- 此前 v0.3.1：ChatGPT 网页成员群聊自动发送、成员回复一行收纳与头像筛选、网页成员首次进群新开专属对话、额度/限流人话提示。

## v0.3.0 新版亮点

- **全新 Apple 风格界面**：大标题、毛玻璃底部导航、群聊顶部成员头像横排（在线状态点）、蓝紫渐变气泡、可收起的群聊控制面板（指挥官派活 / 一起回答、谁当队长、轮次上限，首次默认展开）。
- **官方头像全覆盖**：主页、群聊、气泡、组长选择、联系人、额度看板等所有显示头像处都用官方图标，没有官方图标的才用字母。
- **API 保险箱**：所有 API Key 统一保管，随时查看 / 复制 / 备注，添加成员时可直接选用；纯本地保存，不上传、不设锁。
- **模型模糊搜索与推荐**：手动输入模型名即时下拉匹配；默认选中推荐模型并标注理由（免费额度 / 速度 / 中文 / 推理 / 上下文）；新增阿里百炼预设。
- **未读角标**：头像、会话列表与底部导航红点数字，通知响了就能找到是哪条。
- **检查更新**：入口合一并显示当前版本号，不再依赖 GitHub API，查不到时给出人话提示与发布页入口。
- **新图标**：蓝 / 青 / 紫三气泡，iOS / Android / Windows 三端统一。
- 支持的大模型包括 **Muse、ChatGPT、豆包（小豆）、通义千问、DeepSeek、Gemini、Claude、Grok、Kimi、GLM** 等网页成员，以及 20+ 主流 API 预置（Groq、魔塔、百炼、硅基流动、OpenRouter 等）。

## 支持服务与核心特性

| 服务 | 状态 | 说明 |
| --- | --- | --- |
| **Muse · Meta** | 已启用 | 独立会话隔离、原生 Noise/Protobuf 协议通道（含富媒体回传）、邮箱识别、额度明细与额外额度同步、Space 预览 |
| **Hark** | 已启用 | 独立会话隔离、原生协议收发与系统浏览器 PKCE 免粘贴登录、邮箱识别、每日/每月双上限额度同步 |
| **Cue · Manus（`cue.im`）** | 已启用 | 原生 RPC + Socket.IO 流式协议、Google OAuth 免粘贴登录、多角色（官方 Agent 同步 + 自定义角色独立会话与群聊绑定）、每日/额外积分同步 |
| **小豆 · 豆包（原生通道）** | 已启用 | 纯原生协议流式单聊与群聊协作，支持手机号验证码、手机扫码、Cookie 三种方式免网页接入 |
| **ChatGPT · Dot** | 已启用 | OpenAI 官方 OAuth PKCE（`localhost:1455` 自动回调）、原生 `aeon` 协议直连单聊/群聊、5 小时/周限额与 Credits 额度实时同步 |
| **ChatGPT（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作（与 Dot 原生通道并存） |
| **Claude（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作 |
| **Gemini（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作 |
| **DeepSeek（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作 |
| **Kimi（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作 |
| **通义千问（网页成员）** | 已启用 | 网页登录隔离会话，单聊与群聊协作 |
| **Grok（网页成员）** | 已启用 | grok.com 网页登录隔离会话，单聊与群聊协作 |
| **Instinct（网页成员）** | 已启用 | app.instinct.com 网页登录（手机号验证码）隔离会话，单聊与群聊协作 |
| **Codex（网页成员）** | 已启用 | chatgpt.com/codex 网页登录隔离会话，单聊与群聊协作 |
| **内置大脑 / 外部 API / CLI / 自定义站点** | 单聊/群聊可用 | 内置大脑支持视觉识图、电脑操控与 MCP 工具调用；支持 OpenAI 兼容 API（自动拉取模型列表）、本地 CLI 协同及添加 ChatGPT / Claude / Gemini 等自定义隔离站点 |

- **内置大脑 & 本地 / 远程电脑操控（Computer Use）**：
  - 支持配置主大模型作为 **内置大脑**（预置 Magpie 本地、OpenAI、OpenRouter、Gemini 兼容、DeepSeek、Ollama 本地等选项，支持 Vision 视觉识图与自动拉取模型列表）。注意：「内置」指功能内置，**不含任何额度**，云端模型需填你自己的 API Key。
  - 内置 **三级安全审批策略**（键鼠自动+高危审批 / 每步确认 / 仅黑名单拦截）、前台应用黑名单、单次最大轮次上限与急停快捷键 **`Cmd/Ctrl+Shift+Esc`**；配合自建实时同步可开启 **端到端加密跨设备远程控电脑**（手机远程指挥电脑执行任务并回传文件）。
- **双向 MCP 桥接（桌面端）**：本地 MCP Server 把桌面操控工具开放给 Claude Code / Codex 等外部客户端；也可连接外部 Stdio / HTTP MCP 工具供内置大脑调用，均受电脑操控审批策略约束。
- **原生级多账号隔离**：macOS 与 iOS 17+ 使用独立 UUID（iOS 最低安装版本 16.0） `WKWebsiteDataStore`，Windows 使用独立 WebView2 `UserDataFolder`，Android 使用独立 WebView `MULTI_PROFILE`。
- **原生轻量单聊 & 协议直连通道（全端）**：
  - **Muse**：基于 GraphQL 网关与 `Noise_XX_25519_AESGCM_SHA256` 加密 WebSocket + Protobuf 协议直连对话与多媒体回传，受限或异常时自动回退 WebView。
  - **Hark**：基于 `/api/conversations/main`、`/api/sync/poll`、`/api/messages/send` 实现原生收发与附件抓取；支持拉起系统默认浏览器完成 PKCE + Loopback OAuth 自动授权并写入 `.hark.com` Cookie。
  - **Cue（`cue.im`）**：基于 `UserService` / `SessionService` RPC 与 Socket.IO 流式通道实现原生单聊、群聊与积分同步，支持顶部 **角色栏**（一键 **「同步 Agent」** 拉取官方云端 Agent，或点击 **「+ 角色」** 创建独立历史的本地自定义角色，避免串聊）。
  - **小豆 / ChatGPT Dot**：全协议原生直连通道（Dot 支持 `localhost:1455` 官方 OAuth 回调与 `/backend-api/wham/usage` 实时限额同步），无需驻留对应网页即可收发与参与群聊。
  - **轻量单聊卡片（Hark / Muse 一键切换）**：支持在账号行 ⚡ 图标或「账号设置」中开启原生轻量单聊（直接对话、自动审批与交互授权卡片、Markdown 链接外链跳转、导出对话与全文搜索），也支持在设置中一键将 Muse / Hark 全部切至轻量模式，释放右侧/后台 WebView 内存；遇到复杂网页操作可一键切回网页端。
- **全局笔记本与 AI 读写（全端）**：
  - **Markdown 全局笔记本**（默认只存本地，开启多端加密同步后才跨端），支持新建、置顶、标签分类、Markdown 预览、导出 `.md`、引用插入单聊/群聊上下文，以及一键收藏 AI 回复。
  - 可在设置中开启 **「允许 AI 读写全局笔记本」**，让单聊、群聊与浏览器伴侣自动读取目录、检索或追加笔记；改写或删除整篇笔记前强制弹窗确认并支持一键 **撤销**。
- **字体与界面缩放 & 中英文切换**：
  - 支持在设置中选择 **「界面语言」**（简体中文 / English 实时生效）。
  - 支持 **「字体与界面缩放」**（`70%–150%`，常用档位 `80% / 90% / 100% / 110% / 125%`），实时预览且取消自动回滚，主界面与右侧内置网页零空隙同步缩放。
- **消息提醒与通知音效**：
  - 支持协议直聊与群聊 AI 回复 **弹出系统通知**、**播放提示音**、**提示音音量（10%–100%）** 与 **仅窗口后台或非当前会话时提醒**。
  - 内置 **4 套无版权原创提示音**（**清脆琉璃 / 轻快气泡 / 温暖木琴 / 柔和钢琴**），并支持上传 `MP3 / WAV / M4A / OGG`（`2MB` 以内）自定义音频与一键试听。
- **移动端微信 / QQ 风格布局（iOS / Android）**：
  - 底部提供 **「消息」「联系人」「我的」** 三栏导航，支持右上角 `+` 快捷菜单；「联系人」采用 QQ 风格可折叠分组（我的群聊 / Muse / Hark / Cue / 小豆 / Dot / API·CLI 成员 / 自定义站点）与即时搜索；单聊与群聊采用全屏沉浸布局、左右对称头像与居中 5 分钟/跨日时间分段；全局同步、设置、主题、代理池管理与检查更新统一收拢于 **「我的」** 页面。
- **多账号群聊协作 & 富媒体收发（全端）**：
  - 移动端（iOS / Android）原生协议成员、API 成员与**网页成员**（ChatGPT、千问等，隐藏会话发送）均可参与群聊；支持 **Cue 角色绑定** 及 `@成员(渠道)` 消除跨渠道同名账号歧义。群聊记录走各成员专属对话，不污染单聊。
  - 默认 **指挥官派活**（指定指挥官自动拆解任务、并行派发成员执行并汇总，支持 `1–3` 轮）与 **一起回答** 两种模式，**评审流 / A2A 接力** 收在「更多」里，支持 `@成员`、`@渠道` 与 `@全体` 点名路由；按渠道自动选号时基于剩余额度智能选择并支持失败自动冷却切换。
  - **富媒体与附件体验升级**：单聊与群聊均支持拖拽/粘贴上传图片、视频与文件，协议渠道收到的图片、视频、音频、文档与代码支持直接在聊天气泡内预览（含内置 **PDF 多页在线预览**）、复制全文与一键保存到下载目录。
  - 支持 **共享上下文 & 技能（Skills）**、**成员角色设定**、**沉淀本轮结论**、**新建话题**、**站点选择器适配器自定义覆盖** 等进阶编排能力；Windows WebView2 支持文件拖拽与下载接管。
- **多端端到端加密同步**：
  - **支持按账号勾选同步/导出** 与独立 **「包含账号代理与代理池配置」** 开关（默认关闭，跨设备推荐关闭），可一并增量合并 **代理池与全局笔记本**。
  - **局域网直传扫码**：自动过滤代理 TUN / 虚拟网卡并识别真实物理局域网 IP，使用 `AES-256-GCM` 端到端加密，3 分钟或最多 3 次拉取后自动关闭；iOS / Android 支持原生相机扫码一键拉取合并。
  - **可选 Cloudflare 零知识加密中转通道（默认关闭）**：跨网或开启代理不便局域网直连时可手动开启（默认地址是上游作者的中转 `https://sync.ldjx7.qzz.io`，不是本项目服务器；介意请自建 [`relay-worker/`](relay-worker) 后改填自己的地址）；本地生成一次性 256-bit 密钥且仅含于二维码/同步串中，服务端仅暂存密文、3 分钟或拉取后立即销毁。
  - **自建实时同步服务 & WebDAV 无感同步**：支持部署自己的 **Docker 同步镜像**（`ghcr.io/ldjx7/diehao-sync-server:latest`，[`sync-server/`](sync-server)）或 **Cloudflare Workers 一键部署**（[`sync-server-cf/`](sync-server-cf)，[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/cyi122/fleet/tree/main/sync-server-cf)），实现 WebSocket 毫秒级实时收发群聊/单聊/笔记与端到端加密媒体互通；也保留 **WebDAV**（坚果云/Nextcloud/AList/NAS）加密自动同步、3 秒变更自动推送、切回前台自动恢复及 `maam-cloud-cfg://` 配置二维码一键绑定。
  - **`.maam` 加密备份文件**：支持导出与导入账号配置、代理、时区、群聊及隔离容器 Cookie 登录态；落盘采用只增不删的增量合并，保留本地已有数据。
- **工具权限自动审批 & 登录态校验恢复（全端）**：
  - 自动识别协议直连及保活网页中的安全读写授权请求并拦截删除/注销/退出/支付等高危操作；自动检测掉线/异常受限页并提供一键 **清理重登**。
- **多端代理池进阶（含移动端内置 sing-box）、IPv6、动态轮换 IP & 全局前置二级中转**：
  - 支持每个账号独立 `HTTP / HTTPS / SOCKS5` 代理，以及 **路由器代理池**（iOS / Android 内置 sing-box 引擎，支持机场订阅 Clash/Base64 与 `vmess / vless / ss / trojan / hysteria2 / tuic / anytls` 节点解析、地区过滤、按目标平台入口真实测速、**IPv6 路由开关**、**绕过系统 TUN 直连节点**、单账号固定节点、**动态轮换模式**、Resin `{account}` / `{session}` 粘性会话与 `{rand}` 每次请求换 IP、账号行一键 **「换 IP」** 以及故障自动切换）。
  - 支持 **全局前置线路代理（二级中转）**：可在代理池或单账号开启 `前置线路 → 落地 IP` 双层链式代理，本机无需开启 Clash / 小火箭系统代理即可经前置节点访问落地代理。
- **快捷切号、托盘与更新**：
  - 支持 `⌘1~9` / `Ctrl+1~9` 及 `⌘↑`/`⌘↓`/`⌘[`/`⌘]` 快捷切号，全局呼出/隐藏快捷键，关闭最小化到系统托盘，Cookie 有效期展示与一键复制，以及应用内 GitHub Releases `SHA-256` 校验覆盖更新。

---

## 核心功能使用说明

### 1. 应用设置全览（移动端）

前往 **「我的 → 应用设置」** 即可统一配置界面、协议、通知与保活策略：

| 设置项 | 默认值 / 选项 | 说明 |
| --- | --- | --- |
| **界面语言** | `简体中文` / `English` | 切换后实时生效，主要界面支持中英文。 |
| **字体与界面缩放** | `70%–150%`（常用 `80/90/100/110/125%`） | 实时预览主界面与内置网页字号（零空隙联动），点「取消」自动回滚。 |
| **内置大脑 / 电脑控制 / MCP** | 左侧栏「内置大脑」入口 | 统一配置主大模型（含视觉识图）、本地/远程电脑操控审批策略与黑名单、本地 MCP Server 及外部 MCP 扩展工具。 |
| **自动审批权限请求** | 开启 | 自动允许协议单聊/群聊及保活网页中的安全读写授权，拦截删除、注销、退出登录、支付、改密等高危操作。 |
| **启用协议直连加速** | 开启 | 覆盖 Hark / Muse / Cue / 小豆（Dot 固定原生协议），异常或受限时自动回退右侧 WebView。 |
| **允许 AI 读写全局笔记本** | 开启 | 允许单聊、群聊与浏览器伴侣读取、新建或追加笔记；改写或删除整篇前仍需人工确认且支持撤销。 |
| **消息提醒与提示音** | 通知 + `清脆琉璃`（音量 `85%`） | 覆盖协议直聊与群聊 AI 回复，支持「仅窗口后台或非当前会话时提醒」、4 套内置音效（清脆琉璃 / 轻快气泡 / 温暖木琴 / 柔和钢琴）、音量调节、自定义上传音频（`2MB` 以内）与「测试通知 / 试听」。 |
| **多账号独立代理池** | 快捷入口 | 直接跳转管理路由器代理池与全局前置中转线路。 |

<p align="center">
</p>

### 2. API 成员、API 保险箱与免费 Key

1. 添加 API 成员时从 20+ 预置里选服务商（Groq、魔塔、百炼、通义、Kimi、GLM、硅基流动、OpenRouter 等），填你自己的 API Key；模型默认选中推荐项（标注免费额度 / 速度 / 中文 / 推理 / 上下文理由），手动输入模型名有模糊搜索下拉。
2. 没有 Key 时打开应用内 **免费 Key 指南**（Gemini AI Studio、Groq、魔塔、OpenRouter 等），注册后创建 Key 复制回来填入即可。Key 只保存在你的设备上，不要发给任何人。
3. **API 保险箱**（「我的」页入口）：所有 Key 统一保管，可查看 / 隐藏 / 复制 / 备注 / 编辑；添加成员时可直接从保险箱选用并自动填入。纯本地保存、不上传、不设锁。

### 3. ChatGPT Dot 与小豆原生协议接入

1. **ChatGPT · Dot**：点击 `ChatGPT · Dot` 右侧 `+ 新增`，选择 **官方 OAuth 登录** 拉起系统浏览器完成 OpenAI 授权后自动回调 `localhost:1455` 接入 `aeon` 原生通道；账号栏自动同步 **5 小时限额、周限额与 Credits 余额**（鼠标悬浮账号行展示完整明细），支持直接单聊或加入多 AI 群聊。
2. **小豆（豆包原生通道）**：点击 `+ 新增` 可通过 **手机号验证码（打开官方安全认证窗口）**、**抖音 / 豆包 / 小豆 App 扫码** 或 **粘贴 Cookie** 接入，纯协议直连无需加载豆包网页端。

### 4. Cue 多角色（Agent 同步 + 自定义角色）与群聊绑定

1. **官方 Agent vs 自定义角色**：进入任意 Cue 会话顶部可见 **角色栏**：
   - **「同步 Agent」**：从 Cue 云端拉取账号下配置的官方 Agent 列表（每个官方 Agent 使用各自云端独立对话）。
   - **「+ 角色」**：创建本地自定义角色（指定名称与系统设定/人设）。每个自定义角色拥有 **完全隔离的本地消息记录与 Topic**，切换角色时不会与主会话或其他角色串聊。
2. **群聊角色绑定**：在创建或编辑多 AI 群聊时，已登录的 Cue 成员可在成员角色设置中绑定指定官方 Agent 或自定义角色，让同一 Cue 账号以特定专业身份参与并行/评审/A2A 协作。

<p align="center">
  <img src="docs/screenshots/desktop-v05-cue-roles.png" alt="Cue 多角色栏：官方 Agent 与本地自定义角色独立会话（隐私已打码）" width="84%" />
</p>

### 5. 多账号群聊协作 & 富媒体收发

1. 在 **「联系人 → 我的群聊 +」** 或顶部 `+` 菜单发起群聊，勾选网页或协议成员（含 Cue / 小豆 / Dot / Hark / Muse）或添加 **「API/CLI」** 外部模型。
2. 在顶部工具栏可设置 **共享上下文 & 技能**、编辑成员角色与绑定 Cue 角色、**指定群聊指挥官**、**沉淀本轮结论**、开启 **新话题** 或配置 **站点适配器**。
3. 在输入框下方选择 **指挥官派活（1–3 轮）/ 一起回答** 模式（评审流 / A2A 接力在「更多」里），可拖拽或粘贴图片、视频、PDF 等文件（单次最多 3 个、单文件 `≤ 20MB`），并用 `@成员`、`@渠道` 或 `全体成员` 发起协作。
4. AI 回传的图片、视频、音频与文档支持直接内联预览（含多页 **PDF 在线渲染**）、复制全文与保存到下载目录。

### 6. 代理池、订阅测速与全局二级中转代理（移动端）

#### 方式一：内置「路由器代理池」（推荐，支持订阅解析、测速与多对多绑定）

1. 在左侧栏切换到 **「代理池」** 或从 **设置 → 管理代理池** 打开弹窗，点击 **「+ 新建池」**，支持两种节点来源：
   - **订阅节点（iOS / Android 内置 sing-box）**：直接粘贴机场订阅链接（Clash YAML / Base64）或 `vmess://` / `vless://` / `ss://` / `trojan://` / `hysteria2://` / `tuic://` / `anytls://` 节点链接并点击 **「拉取解析」**；支持关键词/地区过滤（如 `美国|日本|新加坡`）、勾选启用节点、开启 **IPv6 路由**，并在内置随机本机端口隔离转发，不修改系统代理。
   - **手动节点 & 动态轮换代理**：支持每行一条 `HTTP / HTTPS / SOCKS5` 节点、端口区间展开，以及开启 **「动态轮换模式」**（适配按请求/连接自动换 IP 的住宅代理，自动免除同代理保活冲突）；支持 `{account}` / `{session}`（按账号粘性会话，编辑账号时可一键 **「换 IP」**）与 `{rand}`（每次连接随机换 IP）模板占位符：

     ```text
     http://{account}:TOKEN@127.0.0.1:2260
     socks5://user-session-{session}:pass@us.example.com:1000
     socks5://user-session-{rand}:pass@us.example.com:1000
     http://127.0.0.1:17891-17895
     ```

2. 点击 **「测速」** 按当前所选服务入口真实探测延迟并支持按延迟排序或「仅留可用」；勾选 **「绕过系统 TUN 直连节点」** 可避免与本机小火箭/Clash 形成双层死循环代理；在右侧勾选批量绑定的账号并可选 **「联动默认时区」**。
3. 账号也可在 **「账号设置 → 池内指定节点」** 中固定使用池内某个节点，或在池内开启故障自动转移切换；搭配 [Resin](https://github.com/Resinat/Resin) 的 `http://{account}:TOKEN@host:port` 模板即可实现零端口维护的粘性 IP 分配。

#### 方式二：全局前置线路代理（二级链式代理：前置线路 → 落地 IP）

1. 当需要让家宽/静态住宅落地 IP 经由高速中转线路访问，且本机不想开启系统全局代理时，在 **「路由器代理池」** 顶部勾选 **「全局前置线路代理（二级中转，免开本机系统代理）」**。
2. 选择一个中转代理池（或特定池内节点）或直接手填前置节点地址（如 `http://127.0.0.1:7890` / `socks5://...`），按需勾选 **「绕过系统 TUN 直连节点」** 后点击 **「保存前置线路」**。
3. 打开对应账号的 **「账号设置」**，勾选 **「经全局前置线路中转（二级链式代理：前置线路 → 落地 IP）」**，舰队会在本地自动建立链式隧道完成「前置线路 → 落地 IP」双层访问。

<p align="center">
  <img src="docs/screenshots/desktop-v05-proxy-pool.png" alt="路由器代理池与全局前置线路二级中转设置（订阅与节点隐私已打码）" width="84%" />
</p>

#### 方式三：单账号绑定 Clash Verge 多端口（Windows / macOS）

1. **添加全局扩展脚本**：打开 **Clash Verge**，进入左侧 **「订阅」** 页面，找到 **「全局扩展脚本」**，右键选择 **「编辑文件」**，写入以下脚本：

   <p align="center">
     <img src="docs/screenshots/clash-verge-script.jpg" alt="Clash Verge 全局扩展脚本右键编辑" width="76%" />
   </p>

   ```js
   function main(config) {
     const count = 5;          // 代理数量可自行更改
     const startPort = 17891;  // 起始端口号可自行更改
     const allNames = (config.proxies || []).map(p => p.name);

     const accGroups = [];
     const accListeners = [];
     for (let i = 1; i <= count; i++) {
       const name = `账号${i}出口`;
       accGroups.push({ name, type: "select", proxies: [...allNames] });
       accListeners.push({
         name: `acc${i}`,
         type: "http",
         port: startPort + i - 1,
         listen: "127.0.0.1",
         proxy: name,
       });
     }

     config["proxy-groups"] = [...accGroups, ...(config["proxy-groups"] || [])];
     config.listeners = [...(config.listeners || []), ...accListeners];
     return config;
   }
   ```

2. **为每个出口分组选择节点**：保存并启用脚本后，在 Clash Verge 左侧 **「代理」** 页面会出现 `账号1出口`、`账号2出口` 等策略组，分别为每个分组选择不同的代理节点。

   <p align="center">
     <img src="docs/screenshots/clash-verge-groups.jpg" alt="Clash Verge 为每个账号策略组选择不同节点" width="76%" />
   </p>
3. **在舰队中绑定端口并测试**：打开舰队对应账号的 **「账号设置」**，在 **「独立代理（HTTP / HTTPS / SOCKS5）」** 中填入对应本地代理地址（如 `http://127.0.0.1:17891` ～ `http://127.0.0.1:17895`），点击 **「测速查IP」** 验证出口 IP 即可；也可在下方搭配 **「自定义时区」**。

> **移动端说明**：iOS 与 Android 均已内置原生 **sing-box 引擎**，可直接使用「订阅节点」代理池与单账号 `HTTP / HTTPS / SOCKS5` 独立代理（Android WebView 通过 `ProxyController` 按当前账号切换隔离代理，附件下载同步走账号代理）；若仅使用 Shadowrocket 等单入口系统代理，推荐直接使用舰队内置订阅代理池。

<p align="center">
  <img src="docs/screenshots/proxy-muse1.jpg" alt="Muse1 独立代理配置" width="240" />
  <img src="docs/screenshots/proxy-muse2.jpg" alt="Muse2 独立代理配置" width="240" />
  <img src="docs/screenshots/proxy-muse3.jpg" alt="Muse3 独立代理配置" width="240" />
</p>

### 7. 导入 Cookie 登录（高级，可选）

一般直接在应用内登录即可。个别服务内嵌登录被拦时，可在新增账号的 **「导入 Cookie（可选）」** 粘贴你自己浏览器导出的 Cookie（Netscape `cookies.txt` 或 JSON），应用只导入当前服务允许域名的 Cookie。Cookie 等同登录凭证，只从自己的浏览器导出、不要发给任何人。

### 8. 多端加密同步

1. **同步范围控制**：同步面板顶部可展开 **「选择账号」** 按需勾选同步成员，并可按需勾选 **「同步 / 导出时包含账号代理配置」**（跨设备默认关闭）。
2. **局域网直传扫码（默认）**：
   - 发送端在 **「我的 → 多端加密同步」** 点击 **「开启共享」**，自动过滤 TUN/虚拟网卡并生成二维码（3 分钟或最多 3 次拉取后关闭）。
   - iOS / Android 端在同局域网下点击 **「扫码直接同步」** 即可完成拉取、解密与增量合并。
3. **Cloudflare 加密中转通道（默认关闭，按需开启）**：
   - 跨网络或代理限制局域网直连时，可在发送端勾选启用中转通道（预填的是上游作者的中转地址 `https://sync.ldjx7.qzz.io`，不是本项目服务器；建议自建 `relay-worker/` 后改填自己的地址）。
   - 每次同步本地随机生成一次性 256-bit 密钥做 `AES-256-GCM` 端到端加密，密钥仅含于二维码/同步串 `#` 片段中且绝不上传服务端，3 分钟或拉取上限后自动彻底销毁。
4. **自建实时同步服务 & WebDAV（端到端加密无感同步）**：
   - 切换至 **「云端自动同步」** 标签页选择 **「自建同步服务」**（推荐，支持 WebSocket 毫秒级实时推拉与图片/视频/文件密文传输）或 **「WebDAV」**，输入至少 4 位端到端加密口令即可同步；支持生成 `maam-cloud-cfg://` 配置二维码跨设备一键绑定。
   - 自建部署（零知识，服务端仅存 AES-256-GCM 密文）：
     - **Cloudflare Workers 一键部署**：[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/cyi122/fleet/tree/main/sync-server-cf)（部署后可在控制台环境变量调整 `ALLOW_REGISTER` / `INVITE_CODE` 并绑定自定义域名）。
     - **Docker 一键启动**：镜像 `ghcr.io/ldjx7/diehao-sync-server:latest`，在 [`sync-server/`](sync-server) 目录运行 `docker compose up -d`。
5. **`.maam` 加密备份文件**：
   - 切换至 **「加密备份文件」** 标签页，设置口令即可导出/导入 `.maam` 加密包，落盘按只增不删原则合并，保留接收端已有数据（支持包含代理、代理池与全局笔记本）。

### 9. 外部消息通道与全局笔记本

1. **外部消息通道（桌面端）**：
   - **微信 iLink**：点击 **「+ 添加微信 iLink」**，勾选绑定目标（某个单聊账号或群聊）与回复模式（智能汇总 / 全部成员回复），使用微信扫码完成绑定后即可通过微信直接向舰队发送指令。
   - **QQ 机器人**：点击 **「+ 添加 QQ 机器人」**，填入 QQ 开放平台 `AppID` 与 `AppSecret`（按需勾选沙箱模式）并配置发送者白名单后保存启用。
2. **全局笔记本（左侧栏「笔记本」）**：
   - 支持新建、置顶、标签筛选、Markdown 实时预览与导出 `.md`，聊天中的任意 AI 回复可一键 **「存到笔记本」**，也可从输入框引用笔记发给单聊或写入群聊共享上下文。
   - 默认允许 AI 读取、新建与追加笔记；整篇改写或删除会生成确认卡片，执行后仍可一键 **「撤销」**。

## 界面预览

> 以下为上游版本界面截图，v0.3.0 新界面以实际安装为准。

### Android

<p align="center">
  <img src="docs/screenshots/android-muse-accounts.png" alt="Android Muse 多账号与额度" width="210" />
  <img src="docs/screenshots/android-hark-accounts.png" alt="Android Hark 账号与双上限额度" width="210" />
  <img src="docs/screenshots/android-muse-chat.png" alt="Android 独立会话隔离界面" width="210" />
  <img src="docs/screenshots/android-update-modal.png" alt="Android 应用内检查更新" width="210" />
</p>

---

## 下载与安装

前往 [GitHub Releases](https://github.com/cyi122/fleet/releases) 下载对应平台安装包：

| 平台 | 下载文件 | 架构 / 系统要求 |
| --- | --- | --- |
| macOS | `fleet-macos-universal.dmg` | 可按下方「本地开发」自行构建（macOS 14.0+） |
| Windows | `fleet-windows-x64-setup.exe` | x64（Windows 10 / 11） |
| Android | `fleet-android-universal-release.apk` | 通用 ABI（Android 7.0+） |
| iOS | `fleet-ios-unsigned.ipa` | arm64 未签名安装包（iOS 16.0+，需自签） |
| Chrome 浏览器伴侣扩展 | `fleet-browser-extension.zip` | Chrome / Edge 解压安装（开发者模式） |

> 文件名以 Release 页实际附件为准；某个平台当期没有附件时即为该期未提供，不要去第三方站点下载同名包。

### Android 安装注意事项

1. **允许安装未知来源应用**：首次安装 `.apk` 以及使用应用内更新时，系统会要求授予「允许安装未知来源应用」权限，授权后返回即可调起系统安装器覆盖更新。
2. **WebView 内核要求**：多账号隔离依赖 Android System WebView 的 `MULTI_PROFILE` 能力；如提示不支持，请在应用商店或系统更新中升级 Android System WebView（或 Chrome）。
3. **签名一致说明**：使用同一发布密钥签名的 APK 可直接覆盖升级并保留多账号登录态；覆盖前仍建议先导出加密备份。

### iOS 安装注意事项

1. **自签安装**：`fleet-ios-unsigned.ipa` 为未签名构建，可使用 **Sideloadly / SideStore / AltStore** 搭配个人 Apple ID 自签安装到 iPhone（需 iOS 16.0+）。
2. **首次打开信任证书**：安装后首次打开若提示「未受信任的开发者」，请前往 **「设置 → 通用 → VPN 与设备管理」** 信任对应开发者证书（iOS 16+ 如提示开启开发者模式，前往 **「设置 → 隐私与安全性 → 开发者模式」** 打开并重启即可）。
3. **7 天续签与数据保留**：免费个人 Apple ID 签名有效期为 7 天，到期前使用同一工具和账号原位重签/续期即可保留本地账号与登录态（也可通过 SideStore 无线续签）。
4. **权限说明**：使用扫码直传同步功能时，请按系统弹窗授予「相机」与「本地网络」权限。

#### iOS 签名路线（按你的情况选一条）

舰队 iOS 包是**未签名 IPA**，任何人下载后都要自己签名才能安装，本项目不提供签名服务、不收会员费：

| 路线 | 适合谁 | 有效期与限制 |
| --- | --- | --- |
| 免费 Apple ID（SideStore / AltStore / Sideloadly） | 没有证书的大多数人 | 7 天过期需刷新；最多同时 3 个侧载 App（SideStore 本身占 1 个）；首次安装需电脑 + 数据线 |
| 付费证书 | 已有证书的人 | 约一年有效，不用每周刷新；注意只有单个显式 App ID 的证书只能装一个 App，想同时装舰队和其它侧载 App 需多 App ID / 通配证书 |
| 付费开发者账号 / Xcode | 开发者 | 用自己的证书自签或 Xcode 编译安装，一年有效 |

- **覆盖升级前先导出备份**：在舰队「我 → 多端加密同步 → 加密备份文件」导出备份（口令自己保管），再覆盖安装新版；万一数据没保留，用备份导入恢复。API Key 可能不在备份内，请自己留存。
- **操控手机（可选）**：舰队内「我 → 操控手机」有完整教程。需要另装开源 iCTRL 两个包（iOS 17.4+），签名路线同上表：免费 ID 用 SideStore（3 个名额正好 SideStore + iCTRL + Runner）；付费证书需多 App ID，单 App ID 证书签不了。

> English: The iOS build is an **unsigned IPA** — everyone signs it themselves; this project offers no signing service and has no membership. Free Apple ID (SideStore/AltStore/Sideloadly): 7-day expiry, max 3 sideloaded apps, computer + cable for first install. Paid certificate: ~1 year, no weekly refresh; a single explicit App ID certificate can only hold one app. Paid developer account / Xcode: sign or build it yourself. **Export an encrypted backup in the app before overwrite-upgrading.** The optional phone-control feature needs the open-source iCTRL packages (iOS 17.4+); see the in-app tutorial under Me → Phone Control.

---

## 应用内更新与发版

- **客户端检查更新**：在 **「我的 → 检查更新」** 检查最新版本，可一键下载校验安装（iOS 跳转至发布页下载最新 IPA）；启动后也会静默检查一次并展示红点提醒。
- **维护者发布新版本**：
  1. 同步更新 `package.json`、`package-lock.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 和 `src-tauri/tauri.conf.json` 中的应用版本号。
  2. 提交并推送 `v*` 标签（GitHub Actions 将编译各端安装包并打包浏览器扩展、生成 `latest.json` 并创建 Release；任一端构建失败时发布会被跳过，需修复后重跑）：

     ```bash
     git tag v0.3.2
     git push origin v0.3.2
     ```

---

## 本地开发

环境要求：Node.js 22+、Rust 1.85+；移动端内置 sing-box 编译需 Go 1.25+；Android 构建需配置 Android SDK 与 NDK 26+；iOS 构建需在 macOS 上安装 Xcode。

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

## 安全说明

- **没有自己的服务器**：舰队不设账号系统、不收集遥测。网络请求只去你添加的 API 服务商、网页成员的官方站点、GitHub 发布页（检查更新），以及你自己配置的多端同步（默认关闭）。
- **API Key 只存本地**：成员 Key 与 API 保险箱都保存在本机（明文存储于应用本地数据），不上传。介意的话请给设备设锁屏密码，并定期轮换 Key。
- **网页成员登录态**：Cookie 保存在各账号隔离的 WebView 数据中，只发给对应官方站点。
- **加密备份与同步**：备份文件与多端同步用 AES-256-GCM 加密，口令只在你手里；口令越长越安全，丢了无法找回。导出备份前请确认口令已妥善保管；API Key 可能不在备份内，请另行留存。
- **操控手机（可选）**：默认关闭、仅本机局域网配对、手动触发，成员不会自动操控你的手机。
- 发现安全问题请到 [Issues](https://github.com/cyi122/fleet/issues) 反馈。

## 参考与致谢

- [qybaihe/botark](https://github.com/qybaihe/botark)：参考了其原生协议直连工作台思路，用于完善 Muse（Noise + Protobuf）、Hark 原生会话收发及富媒体协议回传能力。
- [Resinat/Resin](https://github.com/Resinat/Resin)：参考了其代理池网关的粘性路由（Sticky Session）与 `{account}` 会话分流设计，用于构建舰队内置路由器代理池与故障自动转移机制。
- 本项目基于 [Apache-2.0](LICENSE) 协议开源，免费、无会员、无内置额度。
