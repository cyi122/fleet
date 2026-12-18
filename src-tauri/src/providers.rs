use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderId(String);

impl ProviderId {
  pub fn muse() -> Self {
    Self("muse".to_string())
  }

  pub fn hark() -> Self {
    Self("hark".to_string())
  }

  pub fn cue() -> Self {
    Self("cue".to_string())
  }

  pub fn xiaodou() -> Self {
    Self("xiaodou".to_string())
  }

  pub fn dot() -> Self {
    Self("dot".to_string())
  }

  pub fn api() -> Self {
    Self("api".to_string())
  }

  pub fn cli() -> Self {
    Self("cli".to_string())
  }

  pub fn as_str(&self) -> &str {
    &self.0
  }

  pub fn is_muse(&self) -> bool {
    self.0 == "muse"
  }

  pub fn is_hark(&self) -> bool {
    self.0 == "hark"
  }

  pub fn is_cue(&self) -> bool {
    self.0 == "cue"
  }

  pub fn is_xiaodou(&self) -> bool {
    self.0 == "xiaodou"
  }

  pub fn is_dot(&self) -> bool {
    self.0 == "dot"
  }

  pub fn is_api(&self) -> bool {
    self.0 == "api"
  }

  pub fn is_cli(&self) -> bool {
    self.0 == "cli"
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub fn is_external(&self) -> bool {
    self.is_api() || self.is_cli()
  }

  pub fn is_builtin(&self) -> bool {
    matches!(self.as_str(), "muse" | "hark" | "cue" | "xiaodou" | "dot" | "instinct" | "grok" | "chatgpt" | "claude" | "gemini" | "deepseek" | "kimi" | "qwen" | "codex")
  }

  pub fn is_custom(&self) -> bool {
    self.0.starts_with("custom-") && self.0.len() > "custom-".len()
  }

  /// 成员能力注册表：回复抓取/合并/拆分/历史回拉/同步重试/错误状态
  /// 的通用机制全部按能力标志套用（见 `crate::reply_capture`），
  /// 执行层不许再写 `if is_xxx()` 成员特判。新成员接入 = 在这里
  /// 注册一行能力 + 写自己的协议适配层（帧格式/鉴权/会话 id），
  /// 其余自动生效。未注册的成员默认网页成员能力（WebView 抓取、
  /// 页面同步），不会被误当成某个已有协议成员。
  pub fn capabilities(&self) -> MemberCapabilities {
    match self.as_str() {
      "muse" => MemberCapabilities {
        transport: MemberTransport::Protocol(ProtocolKind::Muse),
        history_pullback: HistoryPullback::ProtocolHistory,
        force_protocol: false,
        no_webview_fallback: true,
        native_uploads: true,
        summary_sync_to_direct: true,
        direct_history_sync: true,
        async_dispatch: false,
        weak_context: false,
      },
      "xiaodou" => MemberCapabilities {
        transport: MemberTransport::Protocol(ProtocolKind::Xiaodou),
        history_pullback: HistoryPullback::ProtocolHistory,
        force_protocol: true,
        no_webview_fallback: true,
        native_uploads: true,
        summary_sync_to_direct: true,
        direct_history_sync: true,
        async_dispatch: false,
        weak_context: false,
      },
      "cue" => MemberCapabilities {
        transport: MemberTransport::Protocol(ProtocolKind::Cue),
        history_pullback: HistoryPullback::Listener,
        force_protocol: true,
        no_webview_fallback: true,
        native_uploads: false,
        summary_sync_to_direct: false,
        direct_history_sync: false,
        async_dispatch: false,
        weak_context: false,
      },
      "dot" => MemberCapabilities {
        transport: MemberTransport::Protocol(ProtocolKind::Dot),
        history_pullback: HistoryPullback::Receipt,
        force_protocol: false,
        no_webview_fallback: true,
        native_uploads: false,
        summary_sync_to_direct: false,
        direct_history_sync: false,
        async_dispatch: true,
        weak_context: false,
      },
      "hark" => MemberCapabilities {
        transport: MemberTransport::Protocol(ProtocolKind::Hark),
        history_pullback: HistoryPullback::None,
        force_protocol: false,
        no_webview_fallback: false,
        native_uploads: true,
        summary_sync_to_direct: false,
        direct_history_sync: false,
        async_dispatch: false,
        weak_context: true,
      },
      "api" | "cli" => MemberCapabilities {
        transport: MemberTransport::External,
        history_pullback: HistoryPullback::None,
        force_protocol: false,
        no_webview_fallback: true,
        native_uploads: true,
        summary_sync_to_direct: false,
        direct_history_sync: false,
        async_dispatch: false,
        weak_context: false,
      },
      // 网页成员（chatgpt/claude/gemini/deepseek/kimi/qwen/grok/
      // codex/instinct/custom-* 及未来新站点）：WebView 抓取 +
      // 页面读回同步，站点差异只进 site_adapters。
      _ => MemberCapabilities {
        transport: MemberTransport::WebView,
        history_pullback: HistoryPullback::WebPage,
        force_protocol: false,
        no_webview_fallback: false,
        native_uploads: false,
        summary_sync_to_direct: false,
        direct_history_sync: false,
        async_dispatch: false,
        weak_context: false,
      },
    }
  }

  pub fn parse(value: &str) -> Option<Self> {
    let clean = value.trim().to_ascii_lowercase();
    let id = Self(clean);
    if id.is_builtin() || id.is_external() {
      Some(id)
    } else if let Some(suffix) = id.as_str().strip_prefix("custom-") {
      if (2..=40).contains(&suffix.len())
        && suffix
          .bytes()
          .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
      {
        Some(id)
      } else {
        None
      }
    } else {
      None
    }
  }
}

/// 原生协议种类。新增协议成员在此加一个变体 + 适配层，
/// 分发处 match 必须穷尽，漏改直接编译报错，不会 else 落到别人头上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolKind {
  Muse,
  Xiaodou,
  Cue,
  Dot,
  Hark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberTransport {
  Protocol(ProtocolKind),
  WebView,
  External,
}

/// 历史回拉兜底方式：决定 follow-up watcher 与「同步回复」走哪条
/// 通用路径。`ProtocolHistory` = 拉群专属会话历史气泡（watcher +
/// 同步重试）；`Listener` = 长驻事件监听补气泡；`Receipt` = 按
/// 提交回执恢复原请求；`WebPage` = 从网页读回最新回复；
/// `None` = 无历史可拉（API/CLI/Hark），靠整轮重试。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryPullback {
  ProtocolHistory,
  Listener,
  Receipt,
  WebPage,
  None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberCapabilities {
  pub transport: MemberTransport,
  pub history_pullback: HistoryPullback,
  /// 协议开关关闭时仍强制协议（无网页隔离形态的成员）。
  pub force_protocol: bool,
  /// 协议失败不回落 WebView（回落会污染单聊记录的成员）。
  pub no_webview_fallback: bool,
  /// 附件真上传；false 时 prompt 里加文字说明代替。
  pub native_uploads: bool,
  /// 指挥官结论摘要同步回单聊记录。
  pub summary_sync_to_direct: bool,
  /// 单聊打开/静默同步时回拉远程单聊历史，补主动推送与官方端
  /// 产生的消息（ProtocolHistory 成员；Cue 走 Listener、Dot 走
  /// Receipt watcher、Hark 无历史接口，均不走此路）。
  pub direct_history_sync: bool,
  /// 异步派单型指挥官（空派单摘要即最终答复）。
  pub async_dispatch: bool,
  /// 上下文弱、prompt 需瘦身适配的成员（原 is_hark bool 语义）。
  pub weak_context: bool,
}

impl MemberCapabilities {
  pub fn is_protocol(&self) -> bool {
    matches!(self.transport, MemberTransport::Protocol(_))
  }
  pub fn protocol_kind(&self) -> Option<ProtocolKind> {
    match self.transport {
      MemberTransport::Protocol(kind) => Some(kind),
      _ => None,
    }
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
  pub id: ProviderId,
  pub name: String,
  pub short_name: String,
  pub enabled: bool,
  pub status_text: String,
  pub entry_url: String,
  pub homepage_url: String,
  pub callback_origins: Vec<String>,
  pub verified_methods: Vec<String>,
  #[serde(default)]
  pub is_custom: bool,
}

#[derive(Debug, Clone)]
pub struct ProviderSpec {
  pub info: ProviderInfo,
  pub allowed_hosts: Vec<String>,
}

impl ProviderSpec {
  pub fn cookie_hosts(&self) -> Vec<String> {
    let mut hosts = self.allowed_hosts.clone();
    if Url::parse(&self.info.entry_url).is_ok_and(|url| url.host_str() == Some("gemini.google.com"))
      && !hosts.iter().any(|host| host == "google.com")
    {
      hosts.push("google.com".to_string());
    }
    hosts
  }
}

fn builtin_web_provider(id: &str, name: &str, entry: &str, allowed_hosts: &[&str]) -> ProviderSpec {
  let entry_url = Url::parse(entry).expect("valid built-in provider entry");
  ProviderSpec {
    info: ProviderInfo {
      id: ProviderId(id.to_string()),
      name: name.to_string(),
      short_name: name.to_string(),
      enabled: true,
      status_text: "网页隔离".to_string(),
      entry_url: entry.to_string(),
      homepage_url: entry.to_string(),
      callback_origins: vec![entry_url.origin().ascii_serialization()],
      verified_methods: vec!["cookie".to_string()],
      is_custom: false,
    },
    allowed_hosts: allowed_hosts.iter().map(ToString::to_string).collect(),
  }
}

pub fn builtin_provider_specs() -> Vec<ProviderSpec> {
  vec![
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::muse(),
        name: "Muse · Meta".to_string(),
        short_name: "Muse".to_string(),
        enabled: true,
        status_text: "已启用".to_string(),
        entry_url: "https://muse.ai/".to_string(),
        homepage_url: "https://muse.ai/".to_string(),
        callback_origins: vec![
          "https://muse.ai".to_string(),
          "https://www.muse.ai".to_string(),
        ],
        verified_methods: vec!["email".to_string(), "phone".to_string()],
        is_custom: false,
      },
      allowed_hosts: vec![
        "muse.ai".to_string(),
        "metaaivm.com".to_string(),
        "meta.com".to_string(),
        "meta.ai".to_string(),
        "metaaiusercontent.com".to_string(),
        "ecto1usercontent.com".to_string(),
        "meta-agents-apps.workers.dev".to_string(),
        "facebook.com".to_string(),
        "fbsbx.com".to_string(),
        "fbcdn.net".to_string(),
        "instagram.com".to_string(),
        "cdninstagram.com".to_string(),
        "fb.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    builtin_web_provider(
      "chatgpt",
      "ChatGPT",
      "https://chatgpt.com/",
      &["chatgpt.com", "openai.com", "auth.openai.com", "accounts.google.com", "appleid.apple.com", "idmsa.apple.com"],
    ),
    builtin_web_provider(
      "claude",
      "Claude",
      "https://claude.ai/",
      &["claude.ai", "anthropic.com", "accounts.google.com", "appleid.apple.com", "idmsa.apple.com"],
    ),
    builtin_web_provider(
      "gemini",
      "Gemini",
      "https://gemini.google.com/",
      &["gemini.google.com", "google.com", "accounts.google.com"],
    ),
    builtin_web_provider(
      "deepseek",
      "DeepSeek",
      "https://chat.deepseek.com/",
      &["deepseek.com", "chat.deepseek.com"],
    ),
    builtin_web_provider(
      "kimi",
      "Kimi",
      "https://kimi.moonshot.cn/",
      &["kimi.moonshot.cn", "moonshot.cn", "kimi.com"],
    ),
    builtin_web_provider(
      "qwen",
      "通义千问",
      "https://www.qianwen.com/",
      &["qianwen.com", "tongyi.aliyun.com", "aliyun.com"],
    ),
    builtin_web_provider(
      "codex",
      "Codex",
      "https://chatgpt.com/codex",
      &["chatgpt.com", "openai.com", "auth.openai.com", "accounts.google.com", "appleid.apple.com", "idmsa.apple.com", "github.com"],
    ),
    builtin_web_provider("instinct", "Instinct", "https://app.instinct.com/", &["instinct.com"]),
    builtin_web_provider(
      "grok",
      "Grok Bot",
      "https://grok.com/",
      &[
        "x.com", "twitter.com", "grok.com", "x.ai", "accounts.x.ai", "cursor.com", "accounts.google.com",
        "appleid.apple.com", "idmsa.apple.com", "github.com",
      ],
    ),
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::hark(),
        name: "Hark".to_string(),
        short_name: "Hark".to_string(),
        enabled: true,
        status_text: "已启用".to_string(),
        entry_url: "https://app.hark.com/".to_string(),
        homepage_url: "https://hark.com/".to_string(),
        callback_origins: vec![
          "https://app.hark.com".to_string(),
          "https://hark.com".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "phone".to_string(),
          "apple".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "app.hark.com".to_string(),
        "hark.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::cue(),
        name: "Cue · Manus".to_string(),
        short_name: "Cue".to_string(),
        enabled: true,
        status_text: "已启用".to_string(),
        entry_url: "https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcuedev".to_string(),
        homepage_url: "https://cue.im/".to_string(),
        callback_origins: vec![
          "https://cue.im".to_string(),
          "https://www.cue.im".to_string(),
          "https://manus.im".to_string(),
          "https://www.manus.im".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "google".to_string(),
          "apple".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "cue.im".to_string(),
        "manus.im".to_string(),
        "api.manus.im".to_string(),
        "manuscdn.com".to_string(),
        "manus.space".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::xiaodou(),
        name: "小豆 · 豆包".to_string(),
        short_name: "小豆".to_string(),
        enabled: true,
        status_text: "已启用".to_string(),
        entry_url: "https://www.doubao.com/".to_string(),
        homepage_url: "https://www.doubao.com/".to_string(),
        callback_origins: vec![
          "https://www.doubao.com".to_string(),
          "https://doubao.com".to_string(),
        ],
        verified_methods: vec![
          "phone".to_string(),
          "douyin".to_string(),
          "cookie".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "doubao.com".to_string(),
        "bytedance.com".to_string(),
        "snssdk.com".to_string(),
        "feishu.cn".to_string(),
        "douyin.com".to_string(),
        "byteimg.com".to_string(),
        "bytednsdoc.com".to_string(),
        "bytegecko.com".to_string(),
        "cmpassport.com".to_string(),
        "zjbyte.com".to_string(),
        "zijieapi.com".to_string(),
        "toutiao.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::dot(),
        name: "ChatGPT · Dot".to_string(),
        short_name: "Dot".to_string(),
        enabled: true,
        status_text: "已启用".to_string(),
        entry_url: "https://chatgpt.com/dots".to_string(),
        homepage_url: "https://chatgpt.com/dots".to_string(),
        callback_origins: vec![
          "https://chatgpt.com".to_string(),
          "https://chat.openai.com".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "google".to_string(),
          "apple".to_string(),
          "cookie".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "chatgpt.com".to_string(),
        "chat.openai.com".to_string(),
        "openai.com".to_string(),
        "auth.openai.com".to_string(),
        "auth0.openai.com".to_string(),
        "codex-cloud-backend.chatgpt.com".to_string(),
        "oaistatic.com".to_string(),
        "oaiusercontent.com".to_string(),
        "cdn.oaistatic.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
  ]
}

static CUSTOM_PROVIDERS_REGISTRY: OnceLock<RwLock<Vec<ProviderSpec>>> = OnceLock::new();

fn custom_registry() -> &'static RwLock<Vec<ProviderSpec>> {
  CUSTOM_PROVIDERS_REGISTRY.get_or_init(|| RwLock::new(Vec::new()))
}

pub fn sync_custom_providers(records: &[crate::storage::CustomProviderRecord]) {
  let specs = records
    .iter()
    .filter_map(|rec| {
      let id = ProviderId::parse(&rec.id).filter(|p| p.is_custom())?;
      let parsed = Url::parse(rec.entry_url.trim()).ok()?;
      if parsed.scheme() != "https" {
        return None;
      }
      let host = parsed.host_str()?.trim().to_ascii_lowercase();
      if host.is_empty() {
        return None;
      }
      let origin = parsed.origin().ascii_serialization();
      let mut allowed = vec![host];
      for extra in &rec.allowed_hosts {
        let clean = extra.trim().trim_start_matches('.').to_ascii_lowercase();
        if !clean.is_empty() && !allowed.contains(&clean) {
          allowed.push(clean);
        }
      }
      if !allowed.iter().any(|h| h == "*") {
        allowed.push("*".to_string());
      }
      let short_name = if rec.short_name.trim().is_empty() {
        rec.name.trim().to_string()
      } else {
        rec.short_name.trim().to_string()
      };
      Some(ProviderSpec {
        info: ProviderInfo {
          id,
          name: rec.name.trim().to_string(),
          short_name,
          enabled: true,
          status_text: "自定义站点".to_string(),
          entry_url: parsed.to_string(),
          homepage_url: origin.clone(),
          callback_origins: vec![origin],
          verified_methods: vec!["email".to_string(), "cookie".to_string()],
          is_custom: true,
        },
        allowed_hosts: allowed,
      })
    })
    .collect::<Vec<_>>();
  if let Ok(mut guard) = custom_registry().write() {
    *guard = specs;
  }
}

pub fn resolve_provider(id: &ProviderId) -> Option<ProviderSpec> {
  if id.is_builtin() {
    return builtin_provider_specs()
      .into_iter()
      .find(|p| &p.info.id == id);
  }
  if id.is_custom() {
    if let Ok(guard) = custom_registry().read() {
      return guard.iter().find(|p| &p.info.id == id).cloned();
    }
  }
  None
}

pub fn all_provider_infos() -> Vec<ProviderInfo> {
  let mut list: Vec<ProviderInfo> = builtin_provider_specs()
    .into_iter()
    .map(|p| p.info)
    .collect();
  if let Ok(guard) = custom_registry().read() {
    list.extend(guard.iter().map(|p| p.info.clone()));
  }
  list
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationDecision {
  AllowBlank,
  AllowHttps,
  ExternalGoogleOAuth,
  Deny,
}

pub fn host_matches(host: &str, domain: &str) -> bool {
  if host.eq_ignore_ascii_case(domain) {
    return true;
  }
  let suffix = format!(".{}", domain.to_ascii_lowercase());
  host.to_ascii_lowercase().ends_with(&suffix)
}

pub(crate) const EMBEDDED_WIDGET_HOSTS: &[&str] = &[
  "challenges.cloudflare.com",
  "turnstile.cloudflare.com",
  "hcaptcha.com",
  "recaptcha.net",
  "recaptcha.google.com",
  "gstatic.com",
  "fbsbx.com",
  "arkoselabs.com",
  "funcaptcha.com",
  "friendlycaptcha.com",
  "geetest.com",
  "captcha-delivery.com",
  "firebaseapp.com",
  "stripe.com",
  "stripecdn.com",
];

fn is_embedded_widget_url(url: &Url, host: &str) -> bool {
  if EMBEDDED_WIDGET_HOSTS.iter().any(|allowed| host_matches(host, allowed)) {
    return true;
  }
  (host.eq_ignore_ascii_case("www.google.com") || host.eq_ignore_ascii_case("google.com"))
    && url.path().starts_with("/recaptcha")
}

pub fn classify_top_level_url(spec: &ProviderSpec, url: &Url, allow_blank: bool) -> NavigationDecision {
  let raw = url.as_str();
  if raw == "about:srcdoc"
    || raw.starts_with("blob:https://")
    || raw.starts_with("blob:null/")
  {
    return NavigationDecision::AllowBlank;
  }
  if allow_blank && raw == "about:blank" {
    return NavigationDecision::AllowBlank;
  }
  if url.scheme() != "https" {
    return NavigationDecision::Deny;
  }
  let Some(host) = url.host_str() else {
    return NavigationDecision::Deny;
  };
  if host_matches(host, "accounts.google.com") {
    return NavigationDecision::ExternalGoogleOAuth;
  }
  if spec
    .allowed_hosts
    .iter()
    .any(|allowed| allowed == "*" || host_matches(host, allowed))
    || is_embedded_widget_url(url, host)
  {
    NavigationDecision::AllowHttps
  } else {
    NavigationDecision::Deny
  }
}

pub fn is_verified_callback_origin(spec: &ProviderSpec, url: &Url) -> bool {
  if url.scheme() != "https" {
    return false;
  }
  let origin = url.origin().ascii_serialization();
  spec
    .info
    .callback_origins
    .iter()
    .any(|allowed| allowed.eq_ignore_ascii_case(&origin))
}

#[cfg(test)]
mod capability_tests {
  use super::*;

  #[test]
  fn capabilities_registry_covers_all_member_kinds() {
    // 原生协议成员：可回拉/监听/回执三类兜底齐全。
    assert_eq!(
      ProviderId::muse().capabilities().history_pullback,
      HistoryPullback::ProtocolHistory
    );
    assert_eq!(
      ProviderId::xiaodou().capabilities().history_pullback,
      HistoryPullback::ProtocolHistory
    );
    assert_eq!(
      ProviderId::cue().capabilities().history_pullback,
      HistoryPullback::Listener
    );
    assert_eq!(
      ProviderId::dot().capabilities().history_pullback,
      HistoryPullback::Receipt
    );
    assert!(ProviderId::dot().capabilities().async_dispatch);
    assert!(ProviderId::hark().capabilities().weak_context);
    // API/CLI：外部传输，无历史回拉。
    assert_eq!(
      ProviderId::api().capabilities().transport,
      MemberTransport::External
    );
    // 网页成员与未来新站点：默认 WebView + 页面同步，
    // 绝不被误当成某个已有协议成员。
    for id in ["chatgpt", "qwen", "claude", "custom-future-ai"] {
      let caps = ProviderId(id.to_string()).capabilities();
      assert_eq!(caps.transport, MemberTransport::WebView, "{id}");
      assert_eq!(caps.history_pullback, HistoryPullback::WebPage, "{id}");
      assert!(!caps.is_protocol(), "{id}");
    }
  }
}
