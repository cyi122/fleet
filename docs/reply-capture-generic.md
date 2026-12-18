# 回复抓取通用化（2026-12-18）

原则：修复彻底解决、不是为了某个特定组员。新成员接入不改抓取代码，
只注册能力 + 写协议/站点适配层。

## 机制

- **能力注册表** `ProviderId::capabilities()`（providers.rs）：transport
  （Protocol(kind)/WebView/External）、history_pullback
  （ProtocolHistory/Listener/Receipt/WebPage/None）、force_protocol、
  no_webview_fallback、native_uploads、summary_sync_to_direct、
  async_dispatch、weak_context。执行层按能力套用，不再写成员名特判；
  未注册成员默认 WebView+WebPage，绝不 else 落到已有协议成员。
  协议分发（群聊/单聊/历史回拉）全部穷尽 match ProtocolKind，
  新增协议成员漏改直接编译报错。
- **通用抓取核** `reply_capture.rs`：纯链接判定、覆盖去重、
  followup 新气泡挑选、尾部纯链接拆分、流式/回拉文本合并、
  空回复判定、同步重试节奏、watcher 节奏。Muse/小豆/群执行层
  旧函数全部转发到这里。
- **多气泡**：尾部纯链接拆分所有成员启用（原仅 Muse）；同步回复
  与 watcher 口径统一（主消息为空第一条填主、其余 reply_to 气泡，
  原同步全部合并被折叠藏住）；Hark 完成时追加未覆盖气泡
  （原只返回最长一条）。
- **历史回拉兜底**：watcher 不只在 Ok 路径启动，空回复/Error
  同样启动，迟到回复填回主消息转 Done；同步回复按统一节奏
  重试 4 次（原单次）。
- **空回复**：协议/网页（桌面+移动）/API/CLI/单聊统一守卫，
  清洗后文本+媒体都空转 Error 可重试/可同步，不许空 Done
  （原仅 Dot 有守卫）。移动网页 transient 状态词不再当最终回复。
- **API**：SSE/JSON content 支持 parts 数组（原只认字符串，
  部分厂商整段丢弃判空）；Groq max_tokens 按 host 精确匹配
  （原 URL 子串）。

## 小豆间歇零回复根因链（代码证据）

1. SSE_REPLY_END 后 drain 静默 1.2s/总 6s 切流；错误帧/读流失败
   原早期返回绕过回拉。→ 现错误不早期返回，统一走回拉；
   空回复回拉上限 8s→20s，之后 watcher 继续兜底。
2. 回拉 recent_conv 全局最近链 limit=30，群气泡被其他会话挤出
   窗口；同步单次拉、qid=None、user_type 严格 ==2、create_time
   缺失记 0，三道门任一关即拉不回。→ limit=100、同步重试、
   角色门只排除 ==1、create_time 缺失但 conversation 明确命中
   时认领；extract 零结果时打门计数日志
   （`[xiaodou] extract_recent_bubbles empty: total/user/conv_miss/
   conv_none/time_miss/empty_text`），同步打
   `[xiaodou] sync pull messages/bubbles/conv/since`。
3. watcher 原只在 Ok 启动，零回复无自动补救。→ Error/空也启动。
点名又通的原因：新消息回到最近窗口顶部 + 流式直达。

## 仍保留的适配层特判（真协议/站点差异，不能再通用）

- 各 protocol_*.rs 内部：帧格式、鉴权/登录、会话 id 语义、
  媒体解析、状态词表（站点变更即失效，关在各自文件内）。
- Cue 角色 uuid/绑定 URL、Dot OAuth/回执、Hark 折叠卡展开
  （触发已改 weak_context 能力）、小豆 section_id 保留。
- site_adapters 选择器与 transientStatusWords（配置层）；
  cleanChrome/busy 词表、完成判定稳定窗常量仍在 JS 层写死，
  adapter 语义字段化（user 选择器/speaker/超时参数）是下一步。
- protocol_client 媒体域名白名单按 provider 写死，新成员需登记。
- 网页成员 done 后无 follow-up watcher（靠同步回复）；
  移动端无 sync_latest。chatgpt.com 命中 dot adapter 的错配
  靠 fresh 入口 + 清 adapter 配置绕行，未根治。

## 新成员接入清单

- 网页站点：custom provider + generic/override adapter 配置，
  零代码；状态文案特殊时补 transientStatusWords。
- API 成员：OpenAI 兼容配置即用，抓取/空守卫/拆分自动套用。
- 原生协议：providers 注册能力 + ProtocolKind 变体 +
  protocol_*.rs 适配层（发送/流式合并用 reply_capture 核）+
  历史回拉分发加 match 臂；watcher/同步/空兜底自动套用。
