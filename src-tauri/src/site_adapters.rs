use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteAdapterConfig {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub host_patterns: Vec<String>,
  #[serde(default)]
  pub composer_selectors: Vec<String>,
  #[serde(default)]
  pub send_button_selectors: Vec<String>,
  #[serde(default)]
  pub stop_button_selectors: Vec<String>,
  #[serde(default)]
  pub message_list_selectors: Vec<String>,
  #[serde(default)]
  pub assistant_message_selectors: Vec<String>,
  #[serde(default)]
  pub new_chat_selectors: Vec<String>,
  #[serde(default)]
  pub new_chat_url: Option<String>,
  #[serde(default)]
  pub thread_url_patterns: Vec<String>,
  #[serde(default)]
  pub transient_status_words: Vec<String>,
  #[serde(default)]
  pub chat_api_patterns: Vec<String>,
  #[serde(default)]
  pub prefer_enter_submit: bool,
  #[serde(default)]
  pub async_agent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteAdaptersSnapshot {
  pub adapters: Vec<SiteAdapterConfig>,
  pub override_path: String,
  pub has_overrides: bool,
  pub override_json: String,
}

fn svec(items: &[&str]) -> Vec<String> {
  items.iter().map(|s| (*s).to_string()).collect()
}

pub fn builtin_site_adapters() -> Vec<SiteAdapterConfig> {
  vec![
    SiteAdapterConfig {
      id: "muse".to_string(),
      name: "Muse · Meta".to_string(),
      host_patterns: svec(&["muse.ai", "*.muse.ai"]),
      composer_selectors: svec(&[
        "textarea[placeholder*=\"消息\"]",
        "textarea[placeholder*=\"message\" i]",
        "textarea",
      ]),
      send_button_selectors: svec(&[
        "button[aria-label*=\"发送\"]",
        "button[title*=\"发送\"]",
        "button[aria-label*=\"Send\" i]",
        "button[title*=\"Send\" i]",
        "button[type=\"submit\"]",
      ]),
      stop_button_selectors: svec(&[
        "button[aria-label*=\"停止\"]",
        "button[data-testid*=\"stop\" i]",
      ]),
      message_list_selectors: svec(&["[data-testid=\"message-list\"]"]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-testid*=\"assistant\" i]",
      ]),
      new_chat_selectors: Vec::new(),
      new_chat_url: None,
      thread_url_patterns: Vec::new(),
      transient_status_words: svec(&[
        "正在预热",
        "预热中",
        "空闲中",
        "已连接",
        "连接中",
        "正在连接",
        "仍在发送中",
        "发送中",
        "努力工作中",
        "工作中",
        "努力思考中",
        "检索中",
        "正在检索",
        "正在回复",
        "回复中",
        "正在分析",
        "分析中",
        "正在查询",
        "查询中",
        "正在处理",
        "处理中",
        "正在生成",
        "生成中",
        "正在准备",
        "准备中",
        "搜索中",
        "正在搜索",
        "正在搜索网页",
        "正在联网搜索",
        "Researching channels",
        "Researching",
        "Searching",
        "加载中",
        "待命中",
      ]),
      chat_api_patterns: svec(&["/api/", "/events", "/chat", "/view"]),
      prefer_enter_submit: false,
      async_agent: true,
    },
    SiteAdapterConfig {
      id: "hark".to_string(),
      name: "Hark".to_string(),
      host_patterns: svec(&["app.hark.com", "*.hark.com", "hark.com"]),
      composer_selectors: svec(&["textarea[placeholder*=\"消息\"]", "textarea"]),
      send_button_selectors: svec(&["button[type=\"submit\"]", "button[aria-label*=\"发送\"]"]),
      stop_button_selectors: svec(&[
        "button[aria-label*=\"停止\"]",
        "button[data-testid*=\"stop\" i]",
      ]),
      message_list_selectors: svec(&["[data-testid=\"message-list\"]"]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-testid*=\"assistant\" i]",
      ]),
      new_chat_selectors: Vec::new(),
      new_chat_url: None,
      thread_url_patterns: Vec::new(),
      transient_status_words: svec(&[
        "已阅读",
        "给 Hark 发消息",
        "Hark",
        "正在搜索网页",
        "正在搜索",
        "搜索中",
        "正在思考",
        "思考中",
      ]),
      chat_api_patterns: svec(&["/api/messages/send", "/api/messages/", "/api/chat"]),
      prefer_enter_submit: false,
      async_agent: true,
    },
    SiteAdapterConfig {
      id: "cue".to_string(),
      name: "Cue".to_string(),
      host_patterns: svec(&["cue.im", "*.cue.im", "manus.im", "*.manus.im"]),
      composer_selectors: svec(&[
        "textarea",
        "[contenteditable=\"true\"]",
        "[role=\"textbox\"]",
      ]),
      send_button_selectors: svec(&[
        "button[data-testid*=\"send\" i]",
        "button[aria-label*=\"Send\" i]",
        "button[aria-label*=\"发送\"]",
        "button[type=\"submit\"]",
      ]),
      stop_button_selectors: svec(&[
        "button[aria-label*=\"Stop\" i]",
        "button[aria-label*=\"停止\"]",
        "button[data-testid*=\"stop\" i]",
      ]),
      message_list_selectors: svec(&["main", "[role=\"main\"]"]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-testid*=\"assistant\" i]",
      ]),
      new_chat_selectors: Vec::new(),
      new_chat_url: None,
      thread_url_patterns: svec(&["/chat/"]),
      transient_status_words: svec(&[
        "Cue",
        "Manus",
        "Thinking",
        "Working",
        "正在思考",
        "思考中",
      ]),
      chat_api_patterns: svec(&["/agents.v1.AgentsService/", "/session.v1.SessionService/"]),
      prefer_enter_submit: true,
      async_agent: true,
    },
    SiteAdapterConfig {
      id: "dot".to_string(),
      name: "ChatGPT · Dot".to_string(),
      host_patterns: svec(&["chatgpt.com", "*.chatgpt.com"]),
      composer_selectors: svec(&[
        "#prompt-textarea",
        "textarea[data-id]",
        "div[contenteditable=\"true\"][id=\"prompt-textarea\"]",
        "textarea",
      ]),
      send_button_selectors: svec(&[
        "button[data-testid=\"send-button\"]",
        "button[data-testid=\"composer-send-button\"]",
        "button[data-testid*=\"send\" i]",
        "button[aria-label*=\"Send\" i]",
        "button[aria-label*=\"发送\"]",
        "button[type=\"submit\"]",
      ]),
      stop_button_selectors: svec(&[
        "button[data-testid=\"stop-button\"]",
        "button[data-testid*=\"stop\" i]",
        "button[aria-label*=\"Stop\" i]",
        "button[aria-label*=\"停止\"]",
      ]),
      message_list_selectors: svec(&["main", "[role=\"main\"]"]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-testid*=\"conversation-turn\" i]",
      ]),
      new_chat_selectors: svec(&["a[href=\"/dots\"]", "button[aria-label*=\"New\" i]"]),
      new_chat_url: Some("https://chatgpt.com/dots".to_string()),
      thread_url_patterns: svec(&["/dots/", "/c/"]),
      transient_status_words: svec(&["Thinking", "Working", "Searching", "正在思考"]),
      chat_api_patterns: svec(&["/grpc", "/backend-api/", "/api/auth/session"]),
      prefer_enter_submit: true,
      async_agent: true,
    },
    SiteAdapterConfig {
      id: "qwen".to_string(),
      name: "通义千问".to_string(),
      host_patterns: svec(&["qianwen.com", "*.qianwen.com", "tongyi.aliyun.com"]),
      composer_selectors: svec(&[
        "textarea[placeholder*=\"消息\"]",
        "textarea[placeholder*=\"问题\"]",
        "[contenteditable=\"true\"]",
        "[role=\"textbox\"]",
        "textarea",
      ]),
      send_button_selectors: svec(&[
        "button[aria-label*=\"发送\"]",
        "button[aria-label*=\"Send\" i]",
        "button[type=\"submit\"]",
      ]),
      stop_button_selectors: svec(&[
        "button[aria-label*=\"停止\"]",
        "button[aria-label*=\"Stop\" i]",
      ]),
      message_list_selectors: svec(&["main", "[role=\"main\"]"]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-role=\"assistant\"]",
        "[class*=\"markdown\" i]",
        "[class*=\"prose\" i]",
      ]),
      new_chat_selectors: Vec::new(),
      new_chat_url: None,
      thread_url_patterns: svec(&["/chat/", "/c/", "sessionId="]),
      transient_status_words: svec(&[
        "思考中",
        "正在思考",
        "生成中",
        "正在生成",
        "排队中",
        "正在排队",
        "排队等待中",
        "队列中",
        "等待生成",
        "等待回复",
      ]),
      chat_api_patterns: svec(&["/api/", "/chat", "/conversation", "/completion"]),
      prefer_enter_submit: true,
      async_agent: false,
    },
    SiteAdapterConfig {
      id: "generic".to_string(),
      name: "通用适配兜底".to_string(),
      host_patterns: svec(&["*"]),
      composer_selectors: svec(&[
        "textarea",
        "[contenteditable=\"true\"]",
        "[role=\"textbox\"]",
      ]),
      send_button_selectors: svec(&[
        "button[data-testid*=\"send\" i]",
        "button[aria-label*=\"Send\" i]",
        "button[aria-label*=\"发送\"]",
        "button[type=\"submit\"]",
      ]),
      stop_button_selectors: svec(&[
        "button[aria-label*=\"Stop\" i]",
        "button[aria-label*=\"停止\"]",
        "button[data-testid*=\"stop\" i]",
        "[aria-busy=\"true\"]",
      ]),
      message_list_selectors: svec(&[
        "[data-testid=\"message-list\"]",
        "[data-testid*=\"chat-messages\" i]",
        "[data-testid*=\"message-feed\" i]",
      ]),
      assistant_message_selectors: svec(&[
        "[data-message-author-role=\"assistant\"]",
        "[data-role=\"assistant\"]",
        "[data-testid*=\"assistant\" i]",
      ]),
      new_chat_selectors: svec(&[
        "button[aria-label*=\"New chat\" i]",
        "button[aria-label*=\"新对话\"]",
        "button[aria-label*=\"新建\"]",
      ]),
      new_chat_url: None,
      thread_url_patterns: svec(&["/c/", "/chat/", "/app/", "/s/", "cid="]),
      transient_status_words: Vec::new(),
      chat_api_patterns: svec(&[
        "/api/",
        "/chat",
        "/conversation",
        "/completion",
        "/generate",
        "/stream",
      ]),
      prefer_enter_submit: false,
      async_agent: false,
    },
  ]
}

pub fn override_file_path(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join("site_adapters.json")
}

fn parse_overrides_str(raw: &str) -> Result<Vec<SiteAdapterConfig>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Ok(Vec::new());
  }
  let val: Value =
    serde_json::from_str(trimmed).map_err(|e| format!("站点适配 JSON 语法错误: {e}"))?;
  let list_val = if val.is_array() {
    val
  } else if let Some(arr) = val.get("adapters").and_then(|v| v.as_array()) {
    Value::Array(arr.clone())
  } else {
    return Err("站点适配 JSON 必须是数组或包含 adapters 数组的对象".to_string());
  };
  let mut parsed: Vec<SiteAdapterConfig> = serde_json::from_value(list_val)
    .map_err(|e| format!("站点适配字段格式无效: {e}"))?;
  for item in &mut parsed {
    item.id = item.id.trim().to_string();
    item.name = item.name.trim().to_string();
    if item.id.is_empty() || item.name.is_empty() {
      return Err("每个站点适配规则都必须包含非空的 id 和 name".to_string());
    }
    if item.host_patterns.is_empty() {
      return Err(format!("站点规则「{}」至少需要一个 hostPatterns", item.id));
    }
  }
  Ok(parsed)
}

pub fn merge_adapters(overrides: Vec<SiteAdapterConfig>) -> Vec<SiteAdapterConfig> {
  let mut result = builtin_site_adapters();
  for ov in overrides {
    if let Some(pos) = result.iter().position(|b| b.id == ov.id) {
      result[pos] = ov;
    } else if let Some(generic_pos) = result.iter().position(|b| b.id == "generic") {
      result.insert(generic_pos, ov);
    } else {
      result.push(ov);
    }
  }
  result
}

pub fn load_effective_adapters(app_data_dir: &Path) -> Vec<SiteAdapterConfig> {
  let path = override_file_path(app_data_dir);
  let Ok(raw) = fs::read_to_string(path) else {
    return builtin_site_adapters();
  };
  match parse_overrides_str(&raw) {
    Ok(overrides) => merge_adapters(overrides),
    Err(_) => builtin_site_adapters(),
  }
}

fn host_matches_pattern(host: &str, pattern: &str) -> bool {
  let h = host.trim().to_ascii_lowercase();
  let p = pattern.trim().to_ascii_lowercase();
  if p.is_empty() {
    return false;
  }
  if p == "*" {
    return true;
  }
  if let Some(suffix) = p.strip_prefix("*.") {
    return h == suffix || h.ends_with(&format!(".{suffix}"));
  }
  h == p
}

pub fn resolve_adapter_for_host(app_data_dir: &Path, host: &str) -> SiteAdapterConfig {
  let adapters = load_effective_adapters(app_data_dir);
  for adapter in &adapters {
    if adapter.id == "generic" {
      continue;
    }
    if adapter
      .host_patterns
      .iter()
      .any(|pat| host_matches_pattern(host, pat))
    {
      return adapter.clone();
    }
  }
  adapters
    .into_iter()
    .find(|a| a.id == "generic")
    .unwrap_or_else(|| builtin_site_adapters().pop().expect("generic adapter"))
}

pub fn get_adapters_snapshot(app_data_dir: &Path) -> SiteAdaptersSnapshot {
  let path = override_file_path(app_data_dir);
  let override_raw = fs::read_to_string(&path).ok();
  let has_overrides = override_raw.as_ref().is_some_and(|s| !s.trim().is_empty());
  let override_json = override_raw.unwrap_or_default();
  SiteAdaptersSnapshot {
    adapters: load_effective_adapters(app_data_dir),
    override_path: path.to_string_lossy().to_string(),
    has_overrides,
    override_json,
  }
}

pub fn validate_and_save_overrides(
  app_data_dir: &Path,
  raw_json: &str,
) -> Result<SiteAdaptersSnapshot, String> {
  let trimmed = raw_json.trim();
  if trimmed.is_empty() {
    return reset_overrides(app_data_dir);
  }
  let parsed = parse_overrides_str(trimmed)?;
  let path = override_file_path(app_data_dir);
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
  }
  let pretty =
    serde_json::to_vec_pretty(&parsed).map_err(|e| format!("序列化站点规则失败: {e}"))?;
  let tmp_path = path.with_file_name(format!(".site_adapters.tmp.{}", Uuid::new_v4().simple()));
  {
    let mut f = File::create(&tmp_path).map_err(|e| format!("创建临时规则文件失败: {e}"))?;
    f.write_all(&pretty)
      .map_err(|e| format!("写入规则文件失败: {e}"))?;
    f.sync_all()
      .map_err(|e| format!("同步规则文件失败: {e}"))?;
  }
  fs::rename(&tmp_path, &path).map_err(|e| {
    let _ = fs::remove_file(&tmp_path);
    format!("替换 site_adapters.json 失败: {e}")
  })?;
  Ok(get_adapters_snapshot(app_data_dir))
}

pub fn reset_overrides(app_data_dir: &Path) -> Result<SiteAdaptersSnapshot, String> {
  let path = override_file_path(app_data_dir);
  if path.exists() {
    fs::remove_file(&path).map_err(|e| format!("删除自定义站点规则失败: {e}"))?;
  }
  Ok(get_adapters_snapshot(app_data_dir))
}

/// 网页成员排队等待的上限（毫秒）：识别到排队状态后，轮询超时
/// 从常规的几十秒延长到这个上限，超过仍在排队才报人话错误。
/// JS 轮询脚本（webview_scripts）与 Rust 外层轮询圈数须与此同步：
/// 外层总时长必须大于本上限，否则延长等待会被外层先掐断。
pub const QUEUE_WAIT_CAP_MS: u64 = 240_000;

/// 一段短文本是否只是站点的排队/繁忙等待提示（不是回复正文）。
/// 通用语义组合判定，不硬编码某站点的整句文案；正文里讨论
/// 「排队论/如何排队」等话题不算（须带排队进行时/位置/等待语境）。
pub fn is_queue_status_text(text: &str) -> bool {
  let s = text.trim();
  if s.is_empty() || s.chars().count() > 120 || s.lines().count() > 3 {
    return false;
  }
  let lower = s.to_ascii_lowercase();
  let queue_core = [
    "排队中",
    "正在排队",
    "排队等待",
    "排队人数",
    "当前排队",
    "已排队",
    "排队位置",
    "排队序号",
    "需要排队",
    "队列中",
    "前方还有",
    "前面还有",
    "in queue",
    "in the queue",
    "queue position",
    "waiting in line",
    "you are in line",
  ]
  .iter()
  .any(|p| lower.contains(p));
  if queue_core {
    return true;
  }
  // 「排队」单独出现时须带等待语境，避免误伤正文话题。
  if s.contains("排队")
    && ["请", "等待", "稍候", "稍后", "耐心", "前方", "前面", "位", "人"]
      .iter()
      .any(|p| s.contains(p))
  {
    return true;
  }
  let busy = [
    "服务繁忙",
    "系统繁忙",
    "人数较多",
    "访问量较大",
    "请求量较大",
    "high demand",
    "at capacity",
  ]
  .iter()
  .any(|p| lower.contains(p));
  let wait = ["等待", "稍候", "稍后", "耐心", "wait", "please"]
    .iter()
    .any(|p| lower.contains(p));
  if busy && wait {
    return true;
  }
  s.chars().count() <= 60
    && ["等待生成", "等待回复", "等待响应", "waiting for response"]
      .iter()
      .any(|p| lower.contains(p))
}

/// 把排队提示转成给用户看的进度文案，带得上位置数字就带上。
pub fn queue_progress_text(text: &str) -> String {
  let s = text.trim();
  for marker in ["前方还有", "前面还有", "排队位置", "queue position"] {
    if let Some(pos) = s.to_ascii_lowercase().find(marker) {
      let tail = &s[pos + marker.len()..];
      let digits: String = tail
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
      if !digits.is_empty() {
        return format!("排队等待中（前方约 {digits} 位），请稍候…");
      }
    }
  }
  "排队等待中，请稍候…".to_string()
}

fn is_site_warning_segment(segment: &str) -> bool {
  let seg = segment
    .trim()
    .trim_start_matches(['>', ' ', '\t'])
    .trim();
  let char_count = seg.chars().count();
  if !(4..=260).contains(&char_count) {
    return false;
  }
  // 正文形态（标题/列表/代码/表格/提问）不当站点警告剥。
  if seg.starts_with(['#', '-', '*', '`', '|'])
    || seg.ends_with(['?', '？'])
    || seg
      .chars()
      .next()
      .is_some_and(|c| c.is_ascii_digit())
      && seg
        .chars()
        .nth(1)
        .is_some_and(|c| matches!(c, '.' | '、' | ')'))
  {
    return false;
  }
  let lower = seg.to_ascii_lowercase();
  let has = |pats: &[&str]| pats.iter().any(|p| lower.contains(p));

  let topic = has(&[
    "limit",
    "quota",
    "model",
    "upgrade",
    "disclaimer",
    "mistake",
    "slower",
    "capacity",
    "额度",
    "上限",
    "模型",
    "升级",
    "免责",
    "出错",
    "繁忙",
    "临时",
    "暂时",
  ]);
  let labelled = seg.starts_with(['⚠', '❗', '🔔', 'ℹ'])
    || [
      "warning",
      "notice",
      "alert",
      "提示",
      "警告",
      "公告",
      "系统提示",
      "温馨提示",
    ]
    .iter()
    .any(|label| {
      lower.strip_prefix(label).is_some_and(|rest| {
        rest.is_empty()
          || rest.starts_with([':', '：', ' ', '!', '！', '—', '-'])
      })
    });
  if labelled && topic {
    return true;
  }

  // 额度/上限类系统提示：须带站点口吻（已达/剩余/恢复/请/you 等），
  // 正文泛谈额度不剥。
  let quota_topic = has(&[
    "额度",
    "上限",
    "用量",
    "使用次数",
    "quota",
    "usage limit",
    "message limit",
    "rate limit",
    "image limit",
    " limit",
  ]);
  let quota_state = has(&[
    "已达",
    "达到",
    "用完",
    "耗尽",
    "剩余",
    "还剩",
    "恢复",
    "重置",
    "请稍后",
    "稍后再试",
    "reached",
    "exceeded",
    "exhausted",
    "remaining",
    "reset",
    "try again",
  ]);
  let site_voice = has(&["you", "your", "please", "您", "你已", "您的"])
    || seg.contains('已')
    || seg.contains('请');
  if quota_topic && quota_state && site_voice {
    return true;
  }
  if has(&["upgrade to plus", "upgrade to pro"]) && char_count <= 160 {
    return true;
  }

  // 模型切换类头部：切换动词，或「当前使用+临时/额度语境」。
  let model_topic = has(&["模型", "model"]);
  let switch_verb = has(&[
    "已切换",
    "切换至",
    "切换到",
    "自动切换",
    "switched to",
    "switching to",
    "responses will use",
    "will use a different",
  ]);
  let current_use = has(&["当前使用", "正在使用", "now using", "改用"])
    && has(&["暂时", "临时", "temporarily", "额度", "上限", "limit", "本次"]);
  if model_topic && (switch_verb || current_use) {
    return true;
  }

  // 免责声明类头部（与尾部免责剥离同口径：须带模型/AI 主体）。
  let model_subject = has(&[
    "chatgpt",
    "gemini",
    "claude",
    "deepseek",
    "grok",
    "kimi",
    " ai ",
    "this ai",
    "模型",
    "千问",
    "通义",
    "豆包",
  ]) || lower.starts_with("ai ");
  let disclaimer = (model_subject
    && has(&[
      "can make mistakes",
      "may make mistakes",
      "can be inaccurate",
      "may be inaccurate",
      "可能会出错",
      "可能出错",
      "可能会犯错",
      "可能犯错",
      "回答可能不准确",
      "内容可能不准确",
    ]))
    || has(&["请核查重要信息", "请核实重要信息", "check important info"])
    || (has(&["由 ai 生成", "由ai生成", "ai 生成", "ai生成", "人工智能生成"])
      && has(&["仅供参考", "仔细甄别", "请核查", "请核实", "本回答", "本内容"]));
  if disclaimer {
    return true;
  }

  // 繁忙/变慢类头部提示。
  let capacity = has(&[
    "服务繁忙",
    "系统繁忙",
    "访问量较大",
    "请求量较大",
    "high demand",
    "at capacity",
    "responses may be slower",
    "may take longer than usual",
    "回复可能变慢",
    "响应可能较慢",
  ]);
  capacity
    && char_count <= 160
    && has(&["请", "稍", "等待", "耐心", "may", "please", "繁忙", "demand", "capacity"])
}

/// 剥离抓取文本头部的站点警告/提示段（如 ChatGPT 的额度、模型
/// 切换、免责声明头部横幅被抓进回复气泡）。只剥头部、最多三段，
/// 且剥完必须还有正文——整段都是警告时原样保留（那是额度/限流
/// 判定路径要看的原文，不许在这里吞掉）。
fn split_head_segment(s: &str) -> Option<(&str, &str)> {
  // 头段候选：首行；首行过长（横幅与正文粘连）时退到首句。
  if let Some(idx) = s.find('\n') {
    if s[..idx].chars().count() <= 260 {
      return Some((&s[..idx], &s[idx + 1..]));
    }
  }
  let bytes = s.as_bytes();
  for (i, c) in s.char_indices() {
    if i > 0 && s[..i].chars().count() > 260 {
      break;
    }
    let after = i + c.len_utf8();
    let sentence_end = match c {
      '。' | '！' => after < s.len(),
      '.' | '!' => {
        after < s.len()
          && bytes.get(after).is_some_and(|b| *b == b' ')
          && !s[..i].ends_with(|p: char| p.is_ascii_digit())
      }
      _ => false,
    };
    if sentence_end {
      return Some((&s[..after], &s[after..]));
    }
  }
  None
}

/// 警告的续句碎片（如「Please try again later.」）：单独看不构成
/// 警告段，但跟在警告后且后面再无正文时，整段仍是警告原文。
fn is_warning_continuation(segment: &str) -> bool {
  let seg = segment.trim();
  if seg.chars().count() > 80 {
    return false;
  }
  let lower = seg.to_ascii_lowercase();
  [
    "try again",
    "please wait",
    "please try",
    "稍后再试",
    "请稍后",
    "请耐心等待",
    "耐心等待",
    "稍候再试",
  ]
  .iter()
  .any(|p| lower.contains(p))
}

pub fn strip_leading_site_warning(text: &str) -> String {
  let mut s = text.trim();
  let mut stripped_any = false;
  for _ in 0..3 {
    let Some((segment, rest)) = split_head_segment(s) else {
      break;
    };
    let rest = rest.trim_start();
    let strippable = is_site_warning_segment(segment)
      || (stripped_any && is_warning_continuation(segment));
    if rest.is_empty() || !strippable {
      break;
    }
    // 剥完只剩警告/续句碎片 = 整段都是警告，保留原文。
    let rest_is_only_warning = match split_head_segment(rest) {
      Some((head, tail)) => {
        tail.trim().is_empty()
          && (is_site_warning_segment(head) || is_warning_continuation(head))
      }
      None => is_site_warning_segment(rest) || is_warning_continuation(rest),
    };
    if rest_is_only_warning {
      break;
    }
    stripped_any = true;
    s = rest;
  }
  s.trim().to_string()
}

#[cfg(desktop)]
pub const NET_HOOK_INIT_JS: &str = r#"(() => {
  try {
    if (window.__maamNet && window.__maamNet.installed) return;
    const state = {
      installed: true,
      seq: 0,
      entries: [],
      wsLastAt: 0,
      wsText: '',
      wsEvents: [],
      esLastAt: 0,
      esText: ''
    };
    window.__maamNet = state;

    const TELEMETRY_RE = /google-analytics|googletagmanager|\/_mp\/|\/cdn-cgi\/rum|\/otlp\/|\/pixel\/|\/billing\/summary|\/unread-count|\/consent\/status|\/client-ip|\.(?:js|css|png|jpg|jpeg|svg|woff2?|ico)(?:\?|$)/i;
    const UPLOAD_URL_RE = /\/(?:fs\/|upload|files\/|attachments?\/|media\/|presign|blob)/i;
    const isBinaryBody = (body) => {
      if (!body) return false;
      try {
        if (typeof FormData !== 'undefined' && body instanceof FormData) return true;
        if (typeof Blob !== 'undefined' && body instanceof Blob) return true;
        if (body instanceof ArrayBuffer || ArrayBuffer.isView(body)) return true;
        if (typeof ReadableStream !== 'undefined' && body instanceof ReadableStream) return true;
      } catch (_) {}
      return false;
    };
    const isSameOrApiOrigin = (rawUrl) => {
      try {
        const u = new URL(rawUrl, location.origin);
        return u.origin === location.origin || u.hostname === 'api.manus.im';
      } catch (_) {
        return false;
      }
    };
    const pushEntry = (entry) => {
      state.entries.push(entry);
      if (state.entries.length > 40) {
        state.entries.splice(0, state.entries.length - 40);
      }
    };

    const pickTextFromJson = (obj) => {
      if (!obj || typeof obj !== 'object') return '';
      if (Array.isArray(obj.choices) && obj.choices[0]) {
        const c = obj.choices[0];
        if (c.delta && typeof c.delta.content === 'string') return c.delta.content;
        if (c.message && typeof c.message.content === 'string') return c.message.content;
        if (typeof c.text === 'string') return c.text;
      }
      if (obj.delta && typeof obj.delta.text === 'string') return obj.delta.text;
      if (obj.type === 'content_block_delta' && obj.delta && typeof obj.delta.text === 'string') return obj.delta.text;
      if (obj.o === 'append' && typeof obj.v === 'string') return obj.v;
      if (obj.message && obj.message.author && obj.message.author.role === 'assistant' && obj.message.content && Array.isArray(obj.message.content.parts)) {
        const joined = obj.message.content.parts.filter((p) => typeof p === 'string').join('');
        if (joined) return '\x00REPLACE:' + joined;
      }
      if (typeof obj.completion === 'string') return obj.completion;
      if (typeof obj.delta === 'string') return obj.delta;
      if (typeof obj.text === 'string' && !obj.role) return obj.text;
      if (typeof obj.answer === 'string') return obj.answer;
      if (typeof obj.reply === 'string') return obj.reply;
      return '';
    };

    // 快照/累计文本与已累积文本合并：缺首字快照不许覆盖完整
    // 累积，累计文本误入 delta 通道不追加成重复（与 Rust 通用
    // 核 reply_capture 同口径的 JS 版，网页成员共用）。
    const compactText = (t) => String(t || '').replace(/\s+/g, '');
    const headSlice = (text, n) => {
      let seen = 0;
      for (let i = 0; i < text.length; i++) {
        if (!/\s/.test(text[i])) { seen++; if (seen === n) return text.slice(0, i + 1); }
      }
      return text;
    };
    const restoreHeadJs = (complete, missing) => {
      const cc = compactText(complete), cm = compactText(missing);
      if (!cc || !cm || cm.startsWith(cc)) return '';
      for (let h = 1; h <= Math.min(16, cc.length - 1); h++) {
        const core = cc.slice(h);
        let overlap = 0;
        while (overlap < core.length && overlap < cm.length && core[overlap] === cm[overlap]) overlap++;
        if (overlap >= 6 || overlap === core.length || overlap === cm.length) {
          return headSlice(complete, h) + missing;
        }
      }
      return '';
    };
    const mergeSnapshotText = (existing, snapshot) => {
      if (!snapshot) return existing || '';
      if (!existing) return snapshot;
      const ce = compactText(existing), cs = compactText(snapshot);
      if (cs.includes(ce)) return snapshot;
      if (ce.includes(cs)) return existing;
      return restoreHeadJs(existing, snapshot) || restoreHeadJs(snapshot, existing) || snapshot;
    };
    const applyPiece = (current, piece) => {
      if (!piece) return current || '';
      if (piece.startsWith('\x00REPLACE:')) return mergeSnapshotText(current, piece.slice(9));
      const cc = compactText(current), cp = compactText(piece);
      if (cc.length >= 4 && cp.length > cc.length && cp.startsWith(cc)) {
        return mergeSnapshotText(current, piece);
      }
      if (cp.length >= 8 && cc.startsWith(cp)) return current;
      return (current || '') + piece;
    };

    const consumeStream = async (resp, entry) => {
      let reader = null;
      let hitLimit = false;
      try {
        reader = resp.body && resp.body.getReader ? resp.body.getReader() : null;
        if (!reader) {
          entry.done = true;
          return;
        }
        const decoder = new TextDecoder('utf-8', { fatal: false });
        let buf = '';
        let totalBytes = 0;
        let isSseMode = entry.contentType.includes('event-stream');
        while (true) {
          if (totalBytes >= 262144) {
            hitLimit = true;
            break;
          }
          const { done, value } = await reader.read();
          if (done) break;
          if (!value || !value.byteLength) continue;
          totalBytes += value.byteLength;
          entry.updatedAt = Date.now();
          const chunk = decoder.decode(value, { stream: true });
          buf += chunk;
          if (!isSseMode && chunk.includes('data:')) {
            isSseMode = true;
            entry.isStream = true;
          }
          if (isSseMode) {
            const lines = buf.split(/\r?\n/);
            buf = lines.pop() || '';
            for (const rawLine of lines) {
              const line = rawLine.trim();
              if (!line.startsWith('data:')) continue;
              const payload = line.slice(5).trim();
              if (!payload) continue;
              if (payload === '[DONE]') {
                entry.done = true;
                continue;
              }
              try {
                const parsed = JSON.parse(payload);
                const piece = pickTextFromJson(parsed);
                if (piece) entry.text = applyPiece(entry.text, piece);
              } catch (_) {}
            }
          }
        }
        // 最后一行无换行也要解析（尾帧常是最后一片文本），
        // 不只在 entry.text 为空时才处理。
        if (buf.trim()) {
          try {
            let rawBuf = buf.trim();
            if (rawBuf.startsWith('data:')) rawBuf = rawBuf.slice(5).trim();
            if (rawBuf && rawBuf !== '[DONE]') {
              const parsed = JSON.parse(rawBuf);
              const piece = pickTextFromJson(parsed);
              if (piece) entry.text = applyPiece(entry.text, piece);
            }
          } catch (_) {}
        }
        entry.done = true;
        entry.updatedAt = Date.now();
      } catch (_) {
        entry.done = true;
        entry.updatedAt = Date.now();
      } finally {
        if (reader) {
          if (hitLimit) {
            try { await reader.cancel(); } catch (_) {}
          }
          try { reader.releaseLock(); } catch (_) {}
        }
      }
    };

    if (typeof window.fetch === 'function') {
      const origFetch = window.fetch.bind(window);
      window.fetch = function(input, init) {
        let url = '';
        let method = 'GET';
        let skipInspect = false;
        try {
          url = typeof input === 'string' ? input : (input && input.url ? String(input.url) : '');
          method = ((init && init.method) || (input && input.method) || 'GET').toUpperCase();
          skipInspect = !url || TELEMETRY_RE.test(url) || method === 'PUT' || isBinaryBody(init && init.body) || UPLOAD_URL_RE.test(url) || !isSameOrApiOrigin(url);
        } catch (_) {
          skipInspect = true;
        }
        const p = origFetch(input, init);
        try {
          if (skipInspect) return p;
          const startedAt = Date.now();
          const entry = {
            id: ++state.seq,
            url: url.slice(0, 220),
            method,
            startedAt,
            updatedAt: startedAt,
            elapsedMs: 0,
            status: 0,
            contentType: '',
            isStream: false,
            done: false,
            text: '',
            errorSnippet: ''
          };
          pushEntry(entry);
          p.then((resp) => {
            try {
              if (!resp || resp.bodyUsed) { entry.done = true; return; }
              const nowTs = Date.now();
              entry.status = resp.status || 0;
              entry.updatedAt = nowTs;
              entry.elapsedMs = nowTs - startedAt;
              const ct = (resp.headers && resp.headers.get ? (resp.headers.get('content-type') || '') : '').toLowerCase();
              entry.contentType = ct;
              if (entry.status >= 400 && resp.clone) {
                resp.clone().text().then((t) => {
                  entry.errorSnippet = (t || '').replace(/\s+/g, ' ').trim().slice(0, 240);
                  entry.done = true;
                  entry.updatedAt = Date.now();
                }).catch(() => { entry.done = true; });
                return;
              }
              const looksStream = ct.includes('event-stream') || ct.includes('ndjson') || ct.includes('stream');
              const looksChatPost = method === 'POST' && (ct.includes('json') || ct.includes('text') || looksStream);
              if (resp.ok && resp.clone && method === 'POST' && looksStream) {
                entry.isStream = true;
                void consumeStream(resp.clone(), entry);
                return;
              }
              if (resp.ok && resp.clone && method === 'POST' && looksChatPost) {
                const isApiJson = url.includes('/api/') && ct.includes('json');
                resp.clone().text().then((raw) => {
                  try {
                    const sliced = (raw || '').slice(0, 262144).trim();
                    if (sliced) {
                      const d = JSON.parse(sliced);
                      if (d && typeof d === 'object') {
                        const piece = pickTextFromJson(d);
                        if (piece) entry.text = applyPiece(entry.text, piece);
                        if (isApiJson) {
                          const hasErr = Boolean(d.error || d.errors || d.code || d.ok === false || d.authenticated === false);
                          if (hasErr || url.includes('/api/session') || url.includes('/api/auth/')) {
                            entry.errorSnippet = JSON.stringify({
                              keys: Object.keys(d).slice(0, 12),
                              error: d.error,
                              errors: d.errors,
                              code: d.code,
                              message: d.message,
                              status: d.status,
                              vm_resolution_issue: d.vm_resolution_issue,
                              ok: d.ok,
                              authenticated: d.authenticated
                            }).slice(0, 240);
                          }
                        }
                      }
                    }
                  } catch (_) {}
                  entry.done = true;
                  entry.updatedAt = Date.now();
                }).catch(() => { entry.done = true; });
                return;
              }
              if (resp.clone && url.includes('/api/') && ct.includes('json')) {
                resp.clone().json().then((d) => {
                  if (d && typeof d === 'object') {
                    const hasErr = Boolean(d.error || d.errors || d.code || d.ok === false || d.authenticated === false);
                    if (hasErr || url.includes('/api/session') || url.includes('/api/auth/')) {
                      entry.errorSnippet = JSON.stringify({
                        keys: Object.keys(d).slice(0, 12),
                        error: d.error,
                        errors: d.errors,
                        code: d.code,
                        message: d.message,
                        status: d.status,
                        vm_resolution_issue: d.vm_resolution_issue,
                        ok: d.ok,
                        authenticated: d.authenticated
                      }).slice(0, 240);
                    }
                  }
                }).catch(() => {});
              }
              entry.done = true;
            } catch (_) {
              entry.done = true;
            }
          }).catch((err) => {
            const nowTs = Date.now();
            entry.done = true;
            entry.updatedAt = nowTs;
            entry.elapsedMs = nowTs - startedAt;
            entry.errorSnippet = String(err || '').slice(0, 200);
          });
        } catch (_) {}
        return p;
      };
    }

    if (typeof window.EventSource === 'function') {
      const OrigES = window.EventSource;
      window.EventSource = new Proxy(OrigES, {
        construct(target, args, newTarget) {
          const es = Reflect.construct(target, args, newTarget);
          try {
            const u = String(args && args[0] ? args[0] : '');
            if (!TELEMETRY_RE.test(u)) {
              es.addEventListener('message', (ev) => {
                state.esLastAt = Date.now();
                const raw = String(ev && ev.data ? ev.data : '').trim();
                if (!raw || raw === '[DONE]') return;
                try {
                  const parsed = JSON.parse(raw);
                  const piece = pickTextFromJson(parsed);
                  if (piece) state.esText = applyPiece(state.esText, piece);
                } catch (_) {}
              });
            }
          } catch (_) {}
          return es;
        }
      });
    }

    const netHost = (location.hostname || '').toLowerCase();
    const skipWsHook = netHost === 'muse.ai' || netHost.endsWith('.muse.ai');
    if (!skipWsHook && typeof window.WebSocket === 'function') {
      const OrigWS = window.WebSocket;
      window.WebSocket = new Proxy(OrigWS, {
        construct(target, args, newTarget) {
          const ws = Reflect.construct(target, args, newTarget);
          try {
            const u = String(args && args[0] ? args[0] : '');
            if (!TELEMETRY_RE.test(u)) {
              state.wsEvents.push({ t: 'open', u: u.slice(0, 120) });
              if (state.wsEvents.length > 10) state.wsEvents.shift();
              ws.addEventListener('error', () => {
                state.wsEvents.push({ t: 'err', u: u.slice(0, 120) });
                if (state.wsEvents.length > 10) state.wsEvents.shift();
              });
              ws.addEventListener('close', (ev) => {
                state.wsEvents.push({ t: 'close', code: ev && ev.code, reason: ev && ev.reason });
                if (state.wsEvents.length > 10) state.wsEvents.shift();
              });
              ws.addEventListener('message', (ev) => {
                state.wsLastAt = Date.now();
                if (typeof ev.data === 'string' && ev.data.startsWith('{')) {
                  try {
                    const parsed = JSON.parse(ev.data);
                    const piece = pickTextFromJson(parsed);
                    if (piece && piece.length <= 32000) state.wsText = applyPiece(state.wsText, piece);
                  } catch (_) {}
                }
              });
            }
          } catch (_) {}
          return ws;
        }
      });
    }
  } catch (_) {}
})()"#;

#[cfg(test)]
mod tests {
  use super::{
    get_adapters_snapshot, is_queue_status_text, queue_progress_text, reset_overrides,
    resolve_adapter_for_host, strip_leading_site_warning, validate_and_save_overrides,
  };
  use std::fs;
  use uuid::Uuid;

  fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("maam-{tag}-{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&p).expect("create temp dir");
    p
  }

  #[test]
  fn host_matching_resolves_builtin_and_generic_fallback() {
    let dir = temp_dir("adapters-builtin");
    assert_eq!(resolve_adapter_for_host(&dir, "muse.ai").id, "muse");
    assert_eq!(resolve_adapter_for_host(&dir, "sub.muse.ai").id, "muse");
    assert_eq!(resolve_adapter_for_host(&dir, "app.hark.com").id, "hark");
    assert_eq!(resolve_adapter_for_host(&dir, "unknown.example.org").id, "generic");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn overrides_hot_reload_validate_and_reset() {
    let dir = temp_dir("adapters-override");
    let bad = validate_and_save_overrides(&dir, "{ invalid json");
    assert!(bad.is_err());

    let custom_json = r##"
      [
        {
          "id": "custom_web",
          "name": "Custom Web",
          "hostPatterns": ["example.com", "*.example.com"],
          "composerSelectors": ["[contenteditable=\"true\"]"],
          "preferEnterSubmit": true
        },
        {
          "id": "muse",
          "name": "Muse Custom",
          "hostPatterns": ["muse.ai"],
          "composerSelectors": ["#custom-muse-box"],
          "preferEnterSubmit": true
        }
      ]
    "##;

    let snap = validate_and_save_overrides(&dir, custom_json).expect("save valid overrides");
    assert!(snap.has_overrides);
    assert_eq!(resolve_adapter_for_host(&dir, "www.example.com").id, "custom_web");
    let muse = resolve_adapter_for_host(&dir, "muse.ai");
    assert_eq!(muse.name, "Muse Custom");
    assert_eq!(muse.composer_selectors, vec!["#custom-muse-box".to_string()]);
    assert!(muse.prefer_enter_submit);
    assert_eq!(resolve_adapter_for_host(&dir, "other.example.net").id, "generic");

    let reset_snap = reset_overrides(&dir).expect("reset overrides");
    assert!(!reset_snap.has_overrides);
    assert_eq!(resolve_adapter_for_host(&dir, "www.example.com").id, "generic");
    assert_eq!(resolve_adapter_for_host(&dir, "muse.ai").name, "Muse · Meta");
    assert!(!get_adapters_snapshot(&dir).has_overrides);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn strip_leading_warning_quota_model_and_disclaimer_heads() {
    // 额度类头部（英文站点口吻）+ 正文保留。
    assert_eq!(
      strip_leading_site_warning(
        "You've reached your message limit. Responses will use a different model until it resets.\n\n这是正文第一段。\n第二段。"
      ),
      "这是正文第一段。\n第二段。"
    );
    // 模型切换类头部（中文）。
    assert_eq!(
      strip_leading_site_warning("已自动切换至基础模型回答本次对话。\n结论：可以这样做。"),
      "结论：可以这样做。"
    );
    // 免责声明类头部。
    assert_eq!(
      strip_leading_site_warning("ChatGPT can make mistakes. Check important info.\n答案是 42。"),
      "答案是 42。"
    );
    // 带图标标签的头部 + 两段警告连剥。
    assert_eq!(
      strip_leading_site_warning(
        "⚠️ 额度提醒：今日额度剩余不多。\n系统繁忙，回复可能变慢，请耐心等待。\n正文在这里。"
      ),
      "正文在这里。"
    );
    // 横幅与正文同行粘连（无换行）按首句剥。
    assert_eq!(
      strip_leading_site_warning(
        "您的使用额度已达上限，请稍后再试。 不过先说结论：方案可行，细节如下。"
      ),
      "不过先说结论：方案可行，细节如下。"
    );
  }

  #[test]
  fn strip_leading_warning_keeps_body_and_whole_warning() {
    // 正文首句泛谈额度/模型，不是站点警告，不剥。
    let body = "额度管理是订阅产品常见的设计，模型切换也会影响成本。\n下面展开讲。";
    assert_eq!(strip_leading_site_warning(body), body);
    // 正文以提问/标题/列表开头不剥。
    let q = "你问的额度上限是多少？\n答案在下面。";
    assert_eq!(strip_leading_site_warning(q), q);
    let list = "- 额度已达上限时怎么办\n- 模型切换的时机";
    assert_eq!(strip_leading_site_warning(list), list);
    // 整段都是警告（无正文）原样保留，交给额度判定路径。
    let only = "You've reached your usage limit. Please try again later.";
    assert_eq!(strip_leading_site_warning(only), only);
    // 警告+续句+正文：两段都剥，只剩正文。
    assert_eq!(
      strip_leading_site_warning(
        "You've reached your usage limit.\nPlease try again later.\n但先说结论：可行。"
      ),
      "但先说结论：可行。"
    );
    // 警告出现在正文中段不剥（只剥头部）。
    let mid = "先说结论。\n已自动切换至基础模型回答本次对话。\n继续说明。";
    assert_eq!(strip_leading_site_warning(mid), mid);
    // 普通正文原样。
    assert_eq!(strip_leading_site_warning("你好，这是回复。"), "你好，这是回复。");
  }

  #[test]
  fn queue_status_text_recognizes_qwen_style_waits() {
    for s in [
      "排队中",
      "正在排队，请耐心等待…",
      "当前排队人数较多，请耐心等待",
      "前方还有 12 位，请稍候",
      "服务繁忙，请稍后再试",
      "等待生成…",
      "You are in queue, position 3",
    ] {
      assert!(is_queue_status_text(s), "should be queue: {s}");
    }
    for s in [
      "排队论是运筹学的一个分支，研究随机服务系统。",
      "如何排队买票最快？先说结论。",
      "这是正常回复正文，内容很长。".repeat(10).as_str(),
      "",
      "思考中",
    ] {
      assert!(!is_queue_status_text(s), "should not be queue: {s}");
    }
    assert_eq!(
      queue_progress_text("前方还有 12 位，请稍候"),
      "排队等待中（前方约 12 位），请稍候…"
    );
    assert_eq!(queue_progress_text("排队中"), "排队等待中，请稍候…");
  }
}
