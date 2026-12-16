# 舰队 (Multi-Agent Account Manager — cyi fork)

> 本仓库是 [@ldjx7](https://github.com/ldjx7) 原项目 [叠号](https://github.com/ldjx7/multi-agent-account-manager) 的二次修改版，遵循 Apache-2.0 协议，保留原作者署名与许可证。感谢原作者开源。
>
> This is a modified fork of the original project by [@ldjx7](https://github.com/ldjx7): [multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager), licensed under Apache-2.0 with original attribution retained.

**舰队**是一个多 AI 成员协作应用：网页登录的 Muse 当指挥官，API 接入的大模型当队员，在一个群里一起干活。

**本应用免费，没有会员、没有内置额度。** API 成员使用你自己的 API Key（BYOK），应用内附免费 API Key 申请指南（Gemini、魔塔、Groq、Cloudflare、OpenRouter、DeepSeek）。

## 功能

- **Muse 网页账号**：独立容器隔离登录，登录一次，单聊和群聊通用，不用重复登录。
- **20+ 主流大模型 API 预置**：Groq、Gemini、魔塔 ModelScope、通义千问、Kimi、GLM、硅基流动、DeepSeek、OpenRouter、Claude（兼容接口）、xAI、Mistral、火山方舟、MiniMax、NVIDIA NIM、Ollama、LM Studio 等，填 Key 后可自动拉取模型列表；也支持任意 OpenAI 兼容接口自定义添加。
- **群聊协作**：两种常用模式——「指挥官派活」（选一个成员当组长，默认 Muse，自动拆任务派给队员并汇总）和「一起回答」（多模型同题回答对比）；评审流、A2A 接力在「更多」里。
- **额度看板**：显示全部已连接模型（网页账号 + API/CLI 成员）的状态与额度。
- **快捷指令模板**：输入 `/` 呼出，内置 8 个（/sum 总结、/tr 翻译、/code 写代码、/polish 润色、/why 讲原理、/compare 对比选型、/check 挑毛病、/plan 拆计划），可新建自己的模板，同名覆盖内置。
- **群聊快速追问**：成员回复后一键填入「继续展开 / 举个例子 / 总结成要点」等追问。
- **字数统计与成员发言次数**：输入框、每条回复、每个成员的发言量一目了然。
- **列表拖动排序**：长按拖动调整会话顺序；群聊选项可收起，输入区更清爽。
- **外部链接跳系统浏览器**，系统弹窗中文显示。
- **加密备份**：导出/导入 `.maam` 加密备份文件（账号、群聊、登录态），覆盖安装或换机前先备份。
- **笔记本**：收藏 AI 回复，引用插入对话。
- **多端**：同一套代码支持 iOS / Android / macOS / Windows（Tauri 2）。

## 桌面端（macOS / Windows）

桌面端与手机端功能一致，三栏布局（平台导航 / 会话列表 / 聊天区），适合长时间指挥多模型干活。构建：`npm ci && npm run tauri build`（需 Rust 工具链）。

## iOS 安装

iOS 未签名 IPA 由 GitHub Actions 的 **Build iOS IPA** 工作流产出（Actions 页手动触发，产物 `ios-unsigned-ipa`），下载后用自己的证书签名安装。最低 iOS 16。

## cyi 修改版主要改动

- 20+ 主流大模型 API 预置，默认模型更新
- 移除原作者赞助、交流群与内置额度/付费入口，纯 BYOK
- 群聊模式简化为「指挥官派活 / 一起回答」，组长可自选
- 应用改名「舰队」，新图标；设置页加 GitHub 项目主页入口
- 移动端体验修复：外链跳 Safari、中文系统弹窗、选项收起、拖动排序不卡、看板显示全部模型、顶部筛选不留死按钮
- 借鉴同类工具：内置快捷模板、快速追问、字数统计、成员发言次数

## English

**Fleet** is a multi-AI collaboration app: a web-logged-in Muse acts as commander, API-connected LLMs act as team members, working together in one group chat. Free, no membership, no built-in quota — API members use your own keys (BYOK), with an in-app guide to free API keys.

Features: isolated Muse web account (log in once for single + group chat); 20+ mainstream LLM API presets (Groq, Gemini, ModelScope, Qwen, Kimi, GLM, SiliconFlow, DeepSeek, OpenRouter, Claude-compatible, xAI, Mistral, Volcengine Ark, MiniMax, NVIDIA NIM, Ollama, LM Studio) plus any OpenAI-compatible endpoint with model auto-fetch; group modes "Commander dispatch" (pick your leader, default Muse) and "Answer together"; quota dashboard for all connected models; slash prompt templates; quick follow-up chips; character counts and per-member speech counts; long-press drag reorder; collapsible group options; external links open in system browser; encrypted `.maam` backup export/import; notebook for saved replies. Built with Tauri 2 for iOS / Android / macOS / Windows. iOS unsigned IPA is produced by the **Build iOS IPA** GitHub Actions workflow; sign it with your own certificate (iOS 16+).

## 许可证

Apache-2.0。基于 [@ldjx7](https://github.com/ldjx7) 的叠号二次开发，保留原作者署名。
