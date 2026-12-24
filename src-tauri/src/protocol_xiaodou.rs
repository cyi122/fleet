use crate::platform::{new_reqwest_client_builder, ImportedCookieSpec};
use crate::protocol_client::{
  build_protocol_http_client, build_protocol_stream_http_client, classify_media_kind,
  extract_markdown_media, DirectUploadAttachment, ProtocolOutcome, ProtocolReply, CHROME_UA,
};
use base64::Engine as _;
use crate::storage::{GroupMediaAttachment, QuotaDetail};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, SET_COOKIE, USER_AGENT};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const XIAODOU_AID: &str = "1068172";
const XIAODOU_VERSION_CODE: &str = "16000040";
const XIAODOU_DEFAULT_BOT_ID: &str = "7234781073513644036";
const XIAODOU_LOCAL_CONV_ID: &str = "gateway_source_conversation:xiaodou_chat";
const XIAODOU_UA: &str = "com.larus.doubaom/16000040 (Linux; U; Android 14; zh_CN)";
const XIAODOU_API_ORIGIN: &str = "https://api-normal.doubao.com";
const XIAODOU_WEB_ORIGIN: &str = "https://www.doubao.com";
const XIAODOU_ACCOUNTS_ORIGIN: &str = "https://accounts.doubao.com";
const XIAODOU_PASSPORT_APP_KEY: &str = "2094abfcccefaeaffd24c622475fba10";


/// 群绑定 URL：conversation_id 在 path，section_id 存 query，
/// 这样绑定一条 URL 就带齐续聊所需的两个 id（旧绑定无 query 也兼容）。
pub fn parse_xiaodou_thread_url(thread_url: &str) -> Option<(String, Option<String>)> {
  let parsed = url::Url::parse(thread_url.trim()).ok()?;
  let segs: Vec<&str> = parsed.path_segments()?.filter(|p| !p.is_empty()).collect();
  let conv = segs.last().map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "chat")?;
  let section = parsed.query_pairs()
    .find(|(k, v)| (k == "section_id" || k == "last_section_id") && !v.trim().is_empty() && v.trim() != "0")
    .map(|(_, v)| v.trim().to_string());
  Some((conv, section))
}

pub fn format_xiaodou_thread_url(conversation_id: &str, section_id: Option<&str>) -> String {
  let conv = conversation_id.trim();
  match section_id.map(str::trim).filter(|v| !v.is_empty() && *v != "0") {
    Some(sec) => {
      let q: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("section_id", sec).finish();
      format!("{XIAODOU_WEB_ORIGIN}/chat/{conv}?{q}")
    }
    None => format!("{XIAODOU_WEB_ORIGIN}/chat/{conv}"),
  }
}

/// 携带回复文本的字段名：同一条消息的多种表示靠它们收集候选。
const XIAODOU_TEXT_KEYS: &[&str] = &[
  "content",
  "content_v2",
  "content_block",
  "text",
  "text_block",
  "brief",
  "tts_content",
];

fn value_is_empty_repr(v: &Value) -> bool {
  v.is_null()
    || v.as_str().is_some_and(|t| t.trim().is_empty())
    || v.as_array().is_some_and(|a| a.is_empty())
}

/// 回拉消息双解析：条目可能是对象、JSON 字符串，或字段嵌在 message 里。
/// 文本字段内外两份都保留（内层存 `{key}__inner`，提取时同进
/// 候选池合并选完整者）：旧逻辑内层直接覆盖外层，content_block
/// 数组/对象形态下外层完整版在候选池形成前就被销毁，首字陪葬；
/// 同字段双字符串合并原始 JSON 串也会拼出解析不了的垃圾。
/// 非文本字段（id/user_type/时间等）仍以内层为准补齐/覆盖。
fn normalize_recent_message(msg: &Value) -> Value {
  let base = match msg {
    Value::String(t) => serde_json::from_str::<Value>(t.trim()).unwrap_or(Value::Null),
    other => other.clone(),
  };
  if let Some(inner) = base.get("message").filter(|m| m.is_object()) {
    let mut merged = match &base { Value::Object(m) => m.clone(), _ => Default::default() };
    if let Value::Object(inner_map) = inner {
      for (k, v) in inner_map {
        if value_is_empty_repr(v) { continue; }
        if XIAODOU_TEXT_KEYS.contains(&k.as_str()) {
          match merged.get(k) {
            Some(outer) if !value_is_empty_repr(outer) && outer != v => {
              merged
                .entry(format!("{k}__inner"))
                .or_insert_with(|| v.clone());
            }
            Some(outer) if !value_is_empty_repr(outer) => {}
            _ => {
              merged.insert(k.clone(), v.clone());
            }
          }
          continue;
        }
        merged.insert(k.clone(), v.clone());
      }
    }
    return Value::Object(merged);
  }
  base
}

fn msg_str_field(msg: &Value, keys: &[&str]) -> Option<String> {
  keys.iter().find_map(|k| {
    msg.get(k).and_then(|v| v.as_str().map(ToString::to_string)
      .or_else(|| v.as_i64().map(|n| n.to_string())))
      .map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "0")
  })
}

fn section_id_for_conversation(messages: &[Value], conversation_id: &str) -> Option<String> {
  if conversation_id.trim().is_empty() { return None; }
  messages.iter().map(normalize_recent_message)
    .find(|m| msg_str_field(m, &["conversation_id"]).as_deref() == Some(conversation_id.trim()))
    .and_then(|m| msg_str_field(&m, &["section_id", "last_section_id"]))
}

#[derive(Debug, Clone)]
pub struct XiaodouAccountStatus {
  #[allow(dead_code)]
  pub user_id: String,
  pub name: Option<String>,
  pub mobile: Option<String>,
  pub avatar_url: Option<String>,
  #[allow(dead_code)]
  pub bot_id: String,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
}

pub fn extract_xiaodou_session(cookie_header: &str) -> Option<String> {
  for key in ["sessionid", "sid_tt", "sessionid_ss"] {
    for part in cookie_header.split(';') {
      let trimmed = part.trim();
      if let Some((k, v)) = trimmed.split_once('=') {
        if k.trim().eq_ignore_ascii_case(key) {
          let val = v.trim().trim_matches('"').trim();
          if !val.is_empty() {
            return Some(val.to_string());
          }
        }
      }
    }
  }
  None
}

fn common_headers(cookie_header: &str, content_type: &str, accept: &str, ua: &str) -> HeaderMap {
  let mut h = HeaderMap::new();
  if let Ok(v) = HeaderValue::from_str(cookie_header) {
    h.insert(COOKIE, v);
  }
  if let Ok(v) = HeaderValue::from_str(content_type) {
    h.insert(CONTENT_TYPE, v);
  }
  if let Ok(v) = HeaderValue::from_str(accept) {
    h.insert(ACCEPT, v);
  }
  if let Ok(v) = HeaderValue::from_str(ua) {
    h.insert(USER_AGENT, v);
  }
  h.insert(
    HeaderName::from_static("agw-js-conv"),
    HeaderValue::from_static("str"),
  );
  h
}

fn im_headers(cookie_header: &str) -> HeaderMap {
  common_headers(
    cookie_header,
    "application/json; encoding=utf-8",
    "application/json",
    XIAODOU_UA,
  )
}

fn json_headers(cookie_header: &str, accept: &str) -> HeaderMap {
  common_headers(cookie_header, "application/json", accept, XIAODOU_UA)
}

fn web_headers(cookie_header: &str) -> HeaderMap {
  common_headers(cookie_header, "application/json", "application/json", CHROME_UA)
}

fn parse_comma_int(raw: Option<&Value>) -> Option<u64> {
  let v = raw?;
  if let Some(n) = v.as_u64() {
    return Some(n);
  }
  let s = v.as_str()?.trim().replace(',', "");
  if s.is_empty() {
    return None;
  }
  s.parse::<u64>().ok()
}

fn format_unix_ms_date(ms: i64) -> Option<String> {
  if ms <= 0 {
    return None;
  }
  let secs = (ms / 1000) + 8 * 3600;
  let days = secs.div_euclid(86_400);
  let z = days + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = z - era * 146_097;
  let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
  let y = yoe + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = doy - (153 * mp + 2) / 5 + 1;
  let m = mp + if mp < 10 { 3 } else { -9 };
  let year = y + if m <= 2 { 1 } else { 0 };
  Some(format!("{year:04}-{m:02}-{d:02}"))
}

fn first_window_end_ms(section: Option<&Value>) -> Option<i64> {
  let groups = section?.get("window_limit_groups")?.as_array()?;
  for g in groups {
    if let Some(limits) = g.get("window_limits").and_then(|v| v.as_array()) {
      for lim in limits {
        if let Some(ts) = lim.get("end_time").and_then(|v| v.as_i64()) {
          if ts > 0 {
            return Some(ts);
          }
        }
      }
    }
  }
  None
}

pub fn parse_quota_summary(
  val: &Value,
) -> (Option<String>, Option<u8>, Option<QuotaDetail>) {
  let Some(data) = val.get("data").filter(|v| v.is_object()) else {
    return (None, None, None);
  };

  let plan_name = data
    .get("current_subscription")
    .and_then(|s| s.get("display"))
    .and_then(|d| d.get("short_name").or_else(|| d.get("name")))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("小豆额度")
    .to_string();

  let remaining_raw = data
    .get("quota_remaining_amount")
    .and_then(|v| {
      v.as_str()
        .map(|s| s.trim().to_string())
        .or_else(|| v.as_u64().map(|n| n.to_string()))
    })
    .filter(|s| !s.is_empty());
  let remaining_num = parse_comma_int(data.get("quota_remaining_amount"));

  let usage_arr = data
    .get("quota_blance_usage")
    .or_else(|| data.get("quota_balance_usage"))
    .and_then(|v| v.as_array());

  let mut primary_item: Option<&Value> = None;
  let mut extra_item: Option<&Value> = None;
  if let Some(arr) = usage_arr {
    for item in arr {
      let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
      let cat = item.get("category").and_then(|v| v.as_i64()).unwrap_or(0);
      if primary_item.is_none() && (title == "套餐" || cat == 1) {
        primary_item = Some(item);
      } else if extra_item.is_none() && (title == "赠送" || (cat != 1 && !title.is_empty())) {
        extra_item = Some(item);
      }
    }
    if primary_item.is_none() {
      primary_item = arr.first();
    }
    if extra_item.is_none() && arr.len() > 1 {
      extra_item = arr.iter().find(|it| !std::ptr::eq(*it, primary_item.unwrap()));
    }
  }

  let primary_total_str = primary_item
    .and_then(|i| i.get("total_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let primary_used_str = primary_item
    .and_then(|i| i.get("used_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let primary_pct = primary_item
    .and_then(|i| i.get("used_percent"))
    .and_then(|v| v.as_u64())
    .map(|n| n.min(100) as u8);

  let extra_title = extra_item
    .and_then(|i| i.get("title"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| format!("{s}额度"));
  let extra_total_str = extra_item
    .and_then(|i| i.get("total_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let extra_used_str = extra_item
    .and_then(|i| i.get("used_amount"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let extra_pct = extra_item
    .and_then(|i| i.get("used_percent"))
    .and_then(|v| v.as_u64())
    .map(|n| n.min(100) as u8);

  let window_exhausted = data
    .get("window_limit_section")
    .and_then(|s| s.get("usage_exhausted"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let incentive_exhausted = data
    .get("incentive_quota_section")
    .and_then(|s| s.get("usage_exhausted"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let exhausted = remaining_num == Some(0) && (window_exhausted || incentive_exhausted);

  let end_date = first_window_end_ms(data.get("window_limit_section"))
    .or_else(|| first_window_end_ms(data.get("incentive_quota_section")))
    .and_then(format_unix_ms_date)
    .map(|d| format!("有效期至 {d}"));

  let total_sum: u64 = usage_arr
    .map(|arr| {
      arr
        .iter()
        .filter_map(|i| parse_comma_int(i.get("total_amount")))
        .sum()
    })
    .unwrap_or(0);
  let used_sum: u64 = usage_arr
    .map(|arr| {
      arr
        .iter()
        .filter_map(|i| parse_comma_int(i.get("used_amount")))
        .sum()
    })
    .unwrap_or(0);

  let computed_pct = if exhausted {
    Some(100)
  } else if total_sum > 0 {
    Some(((used_sum.saturating_mul(100)) / total_sum).min(100) as u8)
  } else {
    primary_pct
  };

  let quota_text = if exhausted {
    Some("已限额".to_string())
  } else if let Some(ref rem) = remaining_raw {
    Some(format!("剩余 {rem}"))
  } else {
    computed_pct.map(|p| format!("已用 {p}%"))
  };

  let plan_value = match (primary_used_str, primary_total_str) {
    (Some(u), Some(t)) => format!("已用 {u} / {t}"),
    _ => remaining_raw
      .as_ref()
      .map(|r| format!("剩余 {r}"))
      .unwrap_or_else(|| "正常".to_string()),
  };

  let extra_value = match (extra_used_str, extra_total_str) {
    (Some(u), Some(t)) => Some(format!("已用 {u} / {t}")),
    _ => None,
  };

  let detail = Some(QuotaDetail {
    plan_label: plan_name,
    plan_value,
    plan_subtext: end_date,
    plan_used_percent: primary_pct.or(computed_pct),
    extra_label: if extra_value.is_some() { extra_title } else { None },
    extra_value,
    extra_subtext: None,
    extra_used_percent: extra_pct,
  });

  (quota_text, computed_pct, detail)
}

async fn fetch_launch_bot_id(client: &reqwest::Client, cookie_header: &str) -> String {
  let url = format!("{XIAODOU_API_ORIGIN}/alice/user/launch/core?aid={XIAODOU_AID}");
  let Ok(resp) = client
    .post(url)
    .headers(json_headers(cookie_header, "application/json"))
    .json(&json!({}))
    .send()
    .await
  else {
    return XIAODOU_DEFAULT_BOT_ID.to_string();
  };
  let Ok(val) = resp.json::<Value>().await else {
    return XIAODOU_DEFAULT_BOT_ID.to_string();
  };
  val
    .get("data")
    .and_then(|d| d.get("assistant_bot_id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(XIAODOU_DEFAULT_BOT_ID)
    .to_string()
}

pub async fn fetch_account_status(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<XiaodouAccountStatus> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth("缺少小豆（豆包）登录 Cookie".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 15) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let info_url = format!("{XIAODOU_WEB_ORIGIN}/passport/account/info/v2/?aid={XIAODOU_AID}");
  let resp = match client
    .get(info_url)
    .headers(web_headers(cookie_header))
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("小豆身份校验请求失败: {e}")),
  };
  let status = resp.status().as_u16();
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 (HTTP {status})"));
  }
  let info_val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("解析小豆账户信息失败: {e}")),
  };

  let msg = info_val
    .get("message")
    .and_then(|v| v.as_str())
    .unwrap_or("");
  let data = info_val.get("data").unwrap_or(&Value::Null);
  let user_id = data
    .get("user_id_str")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("")
    .to_string();
  if !msg.eq_ignore_ascii_case("success") || user_id.is_empty() {
    return ProtocolOutcome::NeedsAuth("小豆登录态已失效，请重新登录或导入 Cookie".to_string());
  }

  let name = data
    .get("screen_name")
    .or_else(|| data.get("name"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let mobile = data
    .get("mobile")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  let avatar_url = data
    .get("avatar_url")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
    .map(ToString::to_string);

  let quota_url =
    format!("{XIAODOU_API_ORIGIN}/alice/commerce/sale/subscription/quota/summary/?aid={XIAODOU_AID}");
  let (bot_res, quota_res) = tokio::join!(
    fetch_launch_bot_id(&client, cookie_header),
    client
      .post(quota_url)
      .headers(json_headers(cookie_header, "application/json"))
      .json(&json!({}))
      .send()
  );

  let mut quota_text = None;
  let mut quota_percent = None;
  let mut quota_detail = None;
  if let Ok(q_resp) = quota_res {
    if q_resp.status().is_success() {
      if let Ok(q_val) = q_resp.json::<Value>().await {
        let code = q_val.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        if code == 710012001 {
          return ProtocolOutcome::NeedsAuth("小豆会话已失效 (710012001)".to_string());
        }
        if code == 0 {
          let (qt, qp, qd) = parse_quota_summary(&q_val);
          quota_text = qt;
          quota_percent = qp;
          quota_detail = qd;
        }
      }
    }
  }

  ProtocolOutcome::Ok(XiaodouAccountStatus {
    user_id,
    name,
    mobile,
    avatar_url,
    bot_id: bot_res,
    quota_text,
    quota_percent,
    quota_detail,
  })
}

#[derive(Debug, Clone)]
struct RecentConvSnapshot {
  conversation_id: String,
  section_id: String,
  bot_id: String,
  messages: Vec<Value>,
}

async fn pull_recent_conv(
  client: &reqwest::Client,
  cookie_header: &str,
  limit: usize,
) -> ProtocolOutcome<RecentConvSnapshot> {
  let url = format!(
    "{XIAODOU_API_ORIGIN}/im/chain/recent_conv?aid={XIAODOU_AID}&device_platform=android&version_code={XIAODOU_VERSION_CODE}"
  );
  let body = json!({
    "cmd": 3200,
    "sequence_id": Uuid::new_v4().to_string(),
    "version": "1",
    "channel": 1,
    "uplink_body": {
      "pull_recent_conv_chain_uplink_body": {
        "limit": limit
      }
    }
  });
  let resp = match client
    .post(url)
    .headers(im_headers(cookie_header))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("拉取小豆会话失败: {e}")),
  };
  let status = resp.status().as_u16();
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth(format!("小豆会话已失效 (HTTP {status})"));
  }
  let val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("解析小豆会话响应失败: {e}")),
  };

  let status_code = val
    .get("status_code")
    .or_else(|| val.get("code"))
    .and_then(|v| v.as_i64())
    .unwrap_or(0);
  if status_code == 710012001 || status_code == 710012002 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 ({status_code})"));
  }
  if status_code != 0 {
    let msg = val
      .get("status_message")
      .or_else(|| val.get("message"))
      .and_then(|v| v.as_str())
      .unwrap_or("拉取会话失败");
    return ProtocolOutcome::FallbackWebView(format!("小豆会话接口异常 ({status_code}): {msg}"));
  }

  let messages = val
    .get("downlink_body")
    .and_then(|d| d.get("pull_recent_conv_chain_downlink_body"))
    .and_then(|b| b.get("messages"))
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();

  let mut conv_id = String::new();
  let mut section_id = String::new();
  let mut bot_id = String::new();

  for msg in &messages {
    if conv_id.is_empty() {
      if let Some(c) = msg
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        conv_id = c.to_string();
      }
    }
    if section_id.is_empty() {
      if let Some(s) = msg
        .get("section_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        section_id = s.to_string();
      }
    }
    if bot_id.is_empty() && msg.get("user_type").and_then(|v| v.as_i64()) == Some(2) {
      if let Some(b) = msg
        .get("sender_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
      {
        bot_id = b.to_string();
      }
    }
  }

  if bot_id.is_empty() {
    bot_id = fetch_launch_bot_id(client, cookie_header).await;
  }

  ProtocolOutcome::Ok(RecentConvSnapshot {
    conversation_id: conv_id,
    section_id,
    bot_id,
    messages,
  })
}

fn push_text_candidate(candidates: &mut Vec<String>, txt: Option<String>) {
  if let Some(txt) = txt.filter(|t| !t.trim().is_empty()) {
    candidates.push(txt);
  }
}

fn merge_text_candidates(candidates: &[String]) -> Option<String> {
  if candidates.is_empty() {
    return None;
  }
  let refs: Vec<&str> = candidates.iter().map(|c| c.as_str()).collect();
  let merged = crate::reply_capture::merge_complete_reply(&refs);
  (!merged.trim().is_empty()).then_some(merged)
}

/// content_block 字段值（数组 / JSON 字符串数组 / 单个 block 对象）
/// 的文本。
fn extract_text_from_content_block_value(v: &Value) -> Option<String> {
  if let Some(blocks) = v.as_array() {
    let txt = extract_text_from_blocks(blocks);
    return (!txt.trim().is_empty()).then_some(txt);
  }
  if let Some(s) = v.as_str() {
    if let Ok(parsed) = serde_json::from_str::<Value>(s.trim()) {
      return extract_text_from_content_block_value(&parsed);
    }
    return None;
  }
  if v.is_object() {
    let txt = extract_text_from_blocks(std::slice::from_ref(v));
    return (!txt.trim().is_empty()).then_some(txt);
  }
  None
}

fn extract_text_from_block_content(content: &Value) -> Option<String> {
  // content 可能是对象 {text_block/code_block/text/content…}、
  // JSON 字符串（{"text":…} / {"text_block":{…}} / {"code":…}）、
  // 纯文本，或 content_block 数组形态。同一对象里的多种表示
  // 全部收集合并选完整者：旧逻辑 text 先到先得、同对象
  // code_block 被整段丢弃、content_v2 只在 block 层认，
  // 首字/代码块都可能只在没被读的那种表示里。
  let mut candidates: Vec<String> = Vec::new();
  if let Some(blocks) = content.as_array() {
    push_text_candidate(
      &mut candidates,
      Some(extract_text_from_blocks(blocks)),
    );
    return merge_text_candidates(&candidates);
  }
  if let Some(s) = content.as_str() {
    let trimmed = s.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
      if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
        if let Some(code) = inner
          .get("code")
          .and_then(|v| v.as_str())
          .filter(|c| !c.is_empty())
        {
          let lang = inner
            .get("language")
            .and_then(|v| v.as_str())
            .unwrap_or("");
          push_text_candidate(
            &mut candidates,
            Some(format!("\n```{lang}\n{code}\n```\n")),
          );
        }
        push_text_candidate(
          &mut candidates,
          extract_text_from_block_content(&inner),
        );
        return merge_text_candidates(&candidates);
      }
    }
    if !s.is_empty() {
      return Some(s.to_string());
    }
    return None;
  }
  if content.is_object() {
    if let Some(code) = content
      .get("code")
      .and_then(|v| v.as_str())
      .filter(|c| !c.is_empty())
    {
      let lang = content
        .get("language")
        .and_then(|v| v.as_str())
        .unwrap_or("");
      push_text_candidate(
        &mut candidates,
        Some(format!("\n```{lang}\n{code}\n```\n")),
      );
    }
    if let Some(tb) = content.get("text_block") {
      push_text_candidate(&mut candidates, extract_text_from_block_content(tb));
    }
    if let Some(t) = content.get("text") {
      push_text_candidate(&mut candidates, extract_text_from_block_content(t));
    }
    if let Some(code) = content
      .get("code_block")
      .and_then(|c| c.get("code"))
      .and_then(|v| v.as_str())
      .filter(|c| !c.is_empty())
    {
      let lang = content
        .get("code_block")
        .and_then(|c| c.get("language"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
      push_text_candidate(
        &mut candidates,
        Some(format!("\n```{lang}\n{code}\n```\n")),
      );
    }
    for key in ["content", "content_v2"] {
      if let Some(v) = content.get(key) {
        push_text_candidate(&mut candidates, extract_text_from_block_content(v));
      }
    }
    if let Some(v) = content.get("content_block") {
      push_text_candidate(
        &mut candidates,
        extract_text_from_content_block_value(v),
      );
    }
  }
  merge_text_candidates(&candidates)
}

fn extract_text_from_blocks(blocks: &[Value]) -> String {
  let mut parts = Vec::new();
  for b in blocks {
    let btype = b.get("block_type").and_then(|v| v.as_i64()).unwrap_or(0);
    // content 与 content_v2（JSON 字符串或对象）都认：首字/首段可能
    // 只在其中一种形态里，只读 content 会把那一段整段丢掉。
    // block 层 text/text_block 同样是表示之一（旧逻辑只在
    // content 全空且 block_type==10000 时兜底，content 缺首字
    // 时完整版 text 永远读不到）；附件类 block 的 text 可能是
    // 文件名，只认文本类/未知类型。
    let mut cands: Vec<String> = Vec::new();
    for key in ["content", "content_v2"] {
      if let Some(v) = b.get(key) {
        push_text_candidate(&mut cands, extract_text_from_block_content(v));
      }
    }
    if btype == 10000 || btype == 0 {
      for key in ["text_block", "text"] {
        if let Some(v) = b.get(key) {
          push_text_candidate(&mut cands, extract_text_from_block_content(v));
        }
      }
    }
    if let Some(v) = b.get("content_block") {
      push_text_candidate(&mut cands, extract_text_from_content_block_value(v));
    }
    if let Some(txt) = merge_text_candidates(&cands) {
      parts.push(txt);
    }
  }
  parts.concat()
}

/// 从一个消息对象收集全部文本表示候选（含 normalize 保留的
/// `{key}__inner` 内层表示）合并选完整者。content_v2 在消息层
/// 此前不认，首字只在 content_v2 里时整段丢失。
fn extract_text_candidates_from_obj(msg: &Value) -> Vec<String> {
  let mut candidates: Vec<String> = Vec::new();
  for key in [
    "content_block",
    "content_block__inner",
    "content",
    "content__inner",
    "content_v2",
    "content_v2__inner",
    "text_block",
    "text_block__inner",
    "text",
    "text__inner",
  ] {
    let Some(v) = msg.get(key) else { continue };
    if key.starts_with("content_block") {
      push_text_candidate(&mut candidates, extract_text_from_content_block_value(v));
    } else {
      push_text_candidate(&mut candidates, extract_text_from_block_content(v));
    }
  }
  candidates
}

fn extract_text_from_message_obj(msg: &Value) -> String {
  // 双解析：content_block 数组 / JSON 字符串、content JSON 字符串 / 纯文本、
  // 以及字段嵌在 message 里的形态都认。同一条消息的多种表示
  // 逐一收集合并：真机出现过 content_block 版少首字
  // （「的，我截取…」）而 content 版完整（「好的，我截取…」），
  // 先到先得/按长度选边都会把首字丢掉；归一化对齐合并
  // （reply_capture 通用核）补回首字且保留代码块。
  let normalized;
  let msg = if msg.get("message").is_some_and(|m| m.is_object())
    || msg.as_str().is_some_and(|t| t.trim().starts_with('{'))
  {
    normalized = normalize_recent_message(msg);
    &normalized
  } else { msg };
  let candidates = extract_text_candidates_from_obj(msg);
  if candidates.is_empty() {
    // brief/tts_content 是摘要形态，只作最后兜底。
    for key in ["brief", "brief__inner", "tts_content", "tts_content__inner"] {
      if let Some(t) = msg.get(key).and_then(|v| v.as_str()).filter(|t| !t.trim().is_empty()) {
        return t.to_string();
      }
    }
    return String::new();
  }
  merge_text_candidates(&candidates).unwrap_or_default()
}

/// 帧顶层（message 之外）的文本表示。`allow_bare` 为假时只认
/// 结构化表示（content_block/content_v2/text_block），不认裸
/// text/content——状态帧的裸 text 多半是状态文案，不是回复；
/// 流式/ACK/FULL 等已知携带回复的帧才放行裸表示。
fn extract_root_text(val: &Value, allow_bare: bool) -> String {
  let mut candidates: Vec<String> = Vec::new();
  if let Some(v) = val.get("content_block") {
    push_text_candidate(&mut candidates, extract_text_from_content_block_value(v));
  }
  for key in ["content_v2", "text_block"] {
    if let Some(v) = val.get(key) {
      push_text_candidate(&mut candidates, extract_text_from_block_content(v));
    }
  }
  if allow_bare {
    for key in ["content", "text"] {
      if let Some(v) = val.get(key) {
        push_text_candidate(&mut candidates, extract_text_from_block_content(v));
      }
    }
  }
  merge_text_candidates(&candidates).unwrap_or_default()
}

#[derive(Debug, Default, Clone)]
struct XiaodouAccBlock {
  is_code: bool,
  language: String,
  content: String,
  /// 所属气泡代次：气泡边界后同 block_id 复用时靠它隔离与分段。
  generation: u32,
}

/// user_type 可能是数字也可能是数字字符串，两种都认。
fn msg_user_type(msg: &Value) -> Option<i64> {
  msg.get("user_type").and_then(|v| {
    v.as_i64()
      .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
  })
}

fn push_unique_xiaodou_media(
  out: &mut Vec<GroupMediaAttachment>,
  url: &str,
  kind: &str,
  mime_type: Option<String>,
  name: Option<String>,
) {
  let clean_url = url.trim();
  let low = clean_url.to_ascii_lowercase();
  let safe_data = low.starts_with("data:image/")
    || low.starts_with("data:video/")
    || low.starts_with("data:audio/")
    || low.starts_with("data:application/pdf");
  if !(low.starts_with("https://") || low.starts_with("http://") || safe_data) {
    return;
  }
  if let Some(existing) = out.iter_mut().find(|m| m.url == clean_url) {
    if existing.name.is_none() && name.is_some() {
      existing.name = name;
    }
    if existing.mime_type.is_none() && mime_type.is_some() {
      existing.mime_type = mime_type;
    }
    if existing.kind == "file" && kind != "file" {
      existing.kind = kind.to_string();
    }
    return;
  }
  if out.len() >= 16 {
    return;
  }
  out.push(GroupMediaAttachment {
    kind: kind.to_string(),
    url: clean_url.to_string(),
    mime_type,
    name,
    local_path: None,
    text_preview: None,
    size_bytes: None,
    sync_blob_sha256: None,
  });
}

fn first_nonempty_str<'a>(map: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
  for k in keys {
    if let Some(s) = map.get(*k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
      return Some(s);
    }
  }
  None
}

/// 小豆视频 URL 常以 base64（标准/urlsafe、有无 padding）
/// 编码下发（main_play_url 等）；解出 http(s) URL 才认，
/// 解不出/不是 URL 一律 None，不误认普通字符串。
fn decode_possible_base64_http_url(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  let low = trimmed.to_ascii_lowercase();
  if low.starts_with("https://") || low.starts_with("http://") || low.starts_with("data:") {
    return Some(trimmed.to_string());
  }
  if trimmed.len() < 12
    || !trimmed
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'='))
  {
    return None;
  }
  let normalized = trimmed.replace('-', "+").replace('_', "/");
  let pad = (4 - (normalized.len() % 4)) % 4;
  let padded = format!("{normalized}{}", "=".repeat(pad));
  let bytes = base64::engine::general_purpose::STANDARD
    .decode(padded.as_bytes())
    .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed.as_bytes()))
    .ok()?;
  let decoded = String::from_utf8(bytes).ok()?;
  let dec_trimmed = decoded.trim();
  let dec_low = dec_trimmed.to_ascii_lowercase();
  if (dec_low.starts_with("https://") || dec_low.starts_with("http://"))
    && !dec_trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
  {
    Some(dec_trimmed.to_string())
  } else {
    None
  }
}

/// 从媒体子容器（play_addr / video_ori_raw / image_ori_raw
/// 等）取首个可用 URL：字符串本身、数组首个可用项、对象
/// 的 main_url/url/... 或 url_list 首个可用项，均过
/// base64 解码。只取首个，避免同一媒体多变体重复入列。
fn first_url_from_container(val: &Value) -> Option<String> {
  match val {
    Value::String(s) => decode_possible_base64_http_url(s),
    Value::Array(arr) => arr.iter().find_map(first_url_from_container),
    Value::Object(obj) => {
      for k in [
        "main_url",
        "url",
        "origin_url",
        "raw_url",
        "play_url",
        "video_url",
        "backup_url",
        "backup_url_1",
      ] {
        if let Some(u) = obj
          .get(k)
          .and_then(|v| v.as_str())
          .and_then(decode_possible_base64_http_url)
        {
          return Some(u);
        }
      }
      if let Some(list) = obj.get("url_list").and_then(|v| v.as_array()) {
        for item in list {
          if let Some(u) = item.as_str().and_then(decode_possible_base64_http_url) {
            return Some(u);
          }
        }
      }
      None
    }
    _ => None,
  }
}

pub(crate) fn collect_xiaodou_media_from_value(
  val: &Value,
  out: &mut Vec<GroupMediaAttachment>,
  depth: u8,
) {
  if depth > 24 || out.len() >= 16 {
    return;
  }
  match val {
    Value::String(s) => {
      let t = s.trim();
      if (t.starts_with('{') || t.starts_with('[')) && t.len() <= 500_000 {
        if let Ok(parsed) = serde_json::from_str::<Value>(t) {
          collect_xiaodou_media_from_value(&parsed, out, depth + 1);
        }
      }
    }
    Value::Array(arr) => {
      for item in arr {
        collect_xiaodou_media_from_value(item, out, depth + 1);
      }
    }
    Value::Object(map) => {
      let label = first_nonempty_str(map, &["file_name", "filename", "title", "name"])
        .map(ToString::to_string);
      let mime = first_nonempty_str(map, &["mime_type", "mimeType", "content_type"])
        .map(ToString::to_string);

      // 视频：同容器只取首个成功 URL（适配上游：main/backup
      // 等多变体不重复入列）。优先级：主直达键 > 子容器
      // （play_addr 等原片）> backup 直达键（兜底变体）。
      let mut picked_video = false;
      for vkey in [
        "main_url",
        "video_url",
        "play_url",
        "main_play_url",
        "mp4_url",
        "hls_url",
      ] {
        if let Some(u) = map
          .get(vkey)
          .and_then(|v| v.as_str())
          .and_then(decode_possible_base64_http_url)
        {
          push_unique_xiaodou_media(out, &u, "video", mime.clone(), label.clone());
          picked_video = true;
          break;
        }
      }
      if !picked_video {
        for subkey in [
          "video_ori_raw",
          "video_ori",
          "video_raw",
          "play_info",
          "play_addr",
          "play_addr_h264",
          "play_addr_bytevc1",
          "download_addr",
          "video_preview",
        ] {
          if let Some(u) = map.get(subkey).and_then(first_url_from_container) {
            push_unique_xiaodou_media(out, &u, "video", mime.clone(), label.clone());
            picked_video = true;
            break;
          }
        }
      }

      if !picked_video {
        for vkey in ["backup_url", "backup_url_1", "backup_play_url"] {
          if let Some(u) = map
            .get(vkey)
            .and_then(|v| v.as_str())
            .and_then(decode_possible_base64_http_url)
          {
            push_unique_xiaodou_media(out, &u, "video", mime.clone(), label.clone());
            picked_video = true;
            break;
          }
        }
      }

      // 图片：原图键优先（首个成功即停），其次子容器
      // （image_ori_raw 等用容器取 URL，含 url_list/base64）。
      let mut picked_image = false;
      for ikey in [
        "origin_image_url",
        "origin_url",
        "ori_url",
        "raw_url",
        "image_url",
        "large_url",
        "display_url",
      ] {
        if let Some(u) = map
          .get(ikey)
          .and_then(|v| v.as_str())
          .and_then(decode_possible_base64_http_url)
        {
          push_unique_xiaodou_media(out, &u, "image", mime.clone(), label.clone());
          picked_image = true;
          break;
        }
      }
      if !picked_image {
        for subkey in ["image_ori_raw", "image_ori", "image_raw", "image_preview"] {
          if let Some(u) = map.get(subkey).and_then(first_url_from_container) {
            push_unique_xiaodou_media(out, &u, "image", mime.clone(), label.clone());
            picked_image = true;
            break;
          }
        }
      }

      // Generic file / document URLs
      for fkey in ["download_url", "file_url"] {
        if let Some(u) = map.get(fkey).and_then(|v| v.as_str()) {
          let kind = classify_media_kind(u, mime.as_deref(), label.as_deref());
          push_unique_xiaodou_media(out, u, kind, mime.clone(), label.clone());
        }
      }

      // 通用 url 回退：url 或 url_list 首项；忽略头像/图标/
      // 网页引用（无文件元数据且判不出 kind 的不收）。
      let fallback_url = map
        .get("url")
        .and_then(|v| v.as_str())
        .or_else(|| {
          map
            .get("url_list")
            .and_then(|v| v.as_array())
            .and_then(|a| a.iter().find_map(|x| x.as_str()))
        })
        .and_then(decode_possible_base64_http_url);
      if let Some(u) = fallback_url {
        let lower_u = u.trim().to_ascii_lowercase();
        let explicit_file_name = first_nonempty_str(map, &["file_name", "filename"]);
        let has_file_meta = explicit_file_name.is_some()
          || mime.is_some()
          || map.contains_key("file_size")
          || map.contains_key("size");
        let kind = classify_media_kind(&u, mime.as_deref(), label.as_deref());
        // 已取到具体媒体时通用 url 多半是封面/变体，不再入列。
        if !picked_video
          && !(picked_image && kind == "image")
          && (has_file_meta || kind != "file")
          && !lower_u.contains("avatar")
          && !lower_u.contains("headimg")
          && !lower_u.contains("/icon")
        {
          push_unique_xiaodou_media(out, &u, kind, mime.clone(), label.clone());
        }
      }

      for (k, v) in map {
        let kl = k.to_ascii_lowercase();
        if kl.contains("avatar")
          || kl.contains("icon")
          || kl.contains("logo")
          || (picked_image
            && matches!(
              kl.as_str(),
              "image_preview" | "image_thumb" | "thumb_url" | "preview_url"
            ))
          // 已拿到视频：封面/预览帧不再入列，视频子容器也不
          // 再递归挖 backup 等变体（同容器首个 URL 已取）。
          || (picked_video
            && matches!(
              kl.as_str(),
              "video_preview"
                | "cover"
                | "poster"
                | "first_frame"
                | "video_ori_raw"
                | "video_ori"
                | "video_raw"
                | "play_info"
                | "play_addr"
                | "play_addr_h264"
                | "play_addr_bytevc1"
                | "download_addr"
            ))
          // 已拿到图片：图片子容器不再递归挖其他变体。
          || (picked_image
            && matches!(
              kl.as_str(),
              "image_ori_raw" | "image_ori" | "image_raw" | "image_preview"
            ))
        {
          continue;
        }
        collect_xiaodou_media_from_value(v, out, depth + 1);
      }
    }
    _ => {}
  }
}

/// 创作占位探测（上游 v0.9.13）：生图/生视频先下发占位
/// block（block_type 2010/2014/2074/2075/2080 或
/// creation_block/gen_video 等键），媒体 URL 随后才到。
/// 返回 (是否媒体创作, 是否视频创作)。只沿结构化子键
/// 下探，不扫任意字符串，避免正文提到键名误报。
fn detect_xiaodou_media_creation_hint(val: &Value, depth: u8) -> (bool, bool) {
  detect_xiaodou_media_creation_hint_inner(val, depth, false)
}

fn detect_xiaodou_media_creation_hint_inner(
  val: &Value,
  depth: u8,
  skip_message: bool,
) -> (bool, bool) {
  if depth > 8 {
    return (false, false);
  }
  match val {
    Value::String(s) => {
      let t = s.trim();
      if (t.starts_with('{') || t.starts_with('[')) && t.len() <= 200_000 {
        if let Ok(parsed) = serde_json::from_str::<Value>(t) {
          return detect_xiaodou_media_creation_hint_inner(&parsed, depth + 1, skip_message);
        }
      }
      (false, false)
    }
    Value::Array(arr) => {
      let mut any_m = false;
      let mut any_v = false;
      for item in arr {
        let (m, v) = detect_xiaodou_media_creation_hint_inner(item, depth + 1, skip_message);
        any_m |= m;
        any_v |= v;
        if any_v {
          break;
        }
      }
      (any_m, any_v)
    }
    Value::Object(map) => {
      let mut any_m = false;
      let mut any_v = false;
      if let Some(bt) = map.get("block_type").and_then(|v| v.as_i64()) {
        if matches!(bt, 2010 | 2014 | 2074 | 2075 | 2080) {
          any_m = true;
          if matches!(bt, 2075 | 2080) {
            any_v = true;
          }
        }
      }
      for key in [
        "creation_block",
        "image_block",
        "video_block",
        "creations",
        "image_ori",
        "image_ori_raw",
        "video_ori",
        "play_info",
        "video_info",
        "video_model",
        "gen_image",
        "gen_video",
      ] {
        if map.contains_key(key) {
          any_m = true;
          if matches!(
            key,
            "video_block" | "video_ori" | "play_info" | "video_info" | "video_model" | "gen_video"
          ) {
            any_v = true;
          }
        }
      }
      for key in ["patch_op", "patch_value", "message", "content_block", "content"] {
        if skip_message && key == "message" {
          continue;
        }
        if let Some(child) = map.get(key) {
          let (m, v) = detect_xiaodou_media_creation_hint_inner(child, depth + 1, skip_message);
          any_m |= m;
          any_v |= v;
        }
      }
      (any_m, any_v)
    }
    _ => (false, false),
  }
}

#[derive(Debug, Default)]
pub struct XiaodouSseAccumulator {
  pub question_id: Option<String>,
  pub conversation_id: Option<String>,
  pub section_id: Option<String>,
  block_order: Vec<String>,
  blocks: HashMap<String, XiaodouAccBlock>,
  /// FULL_MSG_NOTIFY 完整气泡：(message_id, 文本)。不同 id 是不同气泡，
  /// 不能用 contains 互吞；无 id 时才走前缀快照启发式。
  full_texts: Vec<(Option<String>, String)>,
  /// 当前气泡代次。FULL/REPLY_END 后置 pending_seal，下一块文本若不是
  /// 上一气泡的累计快照延续，就换代隔离（block_id 复用不串气泡）。
  generation: u32,
  pending_seal: bool,
  current_message_id: Option<String>,
  pub media: Vec<GroupMediaAttachment>,
  /// 流中见过助手侧媒体创作占位（生图/生视频）：媒体未到
  /// 时回拉要等创作完成，不能停在文本稳定。
  pub saw_media_creation: bool,
  pub saw_video_creation: bool,
  pub finished: bool,
  pub error_code: Option<i64>,
  pub error_msg: Option<String>,
}

impl XiaodouSseAccumulator {
  pub fn new() -> Self {
    Self::default()
  }

  /// 帧携带的 message_id 变化 = 新气泡：立即换代，后续同 block_id
  /// 的文本进新代次，不与上一气泡粘连/互覆。
  fn note_message_id(&mut self, id: Option<String>) {
    let Some(id) = id.filter(|v| !v.trim().is_empty()) else {
      return;
    };
    if let Some(cur) = &self.current_message_id {
      if cur != &id {
        self.generation = self.generation.saturating_add(1);
        self.pending_seal = false;
      }
    }
    self.current_message_id = Some(id);
  }

  /// 解析 block 在当前代次下的存储 key。pending_seal（刚过 FULL/
  /// REPLY_END 气泡边界）时：新文本若是同 block 已有内容的累计快照
  /// 延续（以已有内容为前缀），视为同一气泡的重复快照不换代；
  /// 否则换代隔离——第二气泡复用 block_id 时 delta 不粘第一条、
  /// cumulative 快照不当 delta 追加成垃圾。
  fn block_key(&mut self, block_id: &str, incoming: &str) -> String {
    let bid = if block_id.trim().is_empty() {
      "__default__"
    } else {
      block_id.trim()
    };
    if self.pending_seal {
      self.pending_seal = false;
      let cur_key = format!("g{}:{}", self.generation, bid);
      let is_snapshot_continuation = self
        .blocks
        .get(&cur_key)
        .is_some_and(|b| !b.content.is_empty() && incoming.starts_with(b.content.as_str()));
      if !is_snapshot_continuation {
        self.generation = self.generation.saturating_add(1);
      }
    }
    format!("g{}:{}", self.generation, bid)
  }

  fn upsert_block_text(&mut self, block_id: &str, text: &str, overwrite: bool) {
    if text.is_empty() {
      return;
    }
    let key = self.block_key(block_id, text);
    if !self.block_order.contains(&key) {
      self.block_order.push(key.clone());
    }
    let generation = self.generation;
    let entry = self.blocks.entry(key).or_insert_with(|| XiaodouAccBlock {
      generation,
      ..Default::default()
    });
    if overwrite {
      entry.content =
        crate::reply_capture::apply_snapshot(&entry.content, text);
    } else {
      // delta/累计快照/缺首字快照不分型：通用核统一处理，
      // 缺首字快照不再被当 delta 追加或覆盖掉首字。
      entry.content =
        crate::reply_capture::apply_ambiguous_chunk(&entry.content, text);
    }
  }

  fn upsert_code_block(&mut self, block_id: &str, lang: &str, code: &str, overwrite: bool) {
    if code.is_empty() && lang.trim().is_empty() {
      return;
    }
    let key = self.block_key(block_id, code);
    if !self.block_order.contains(&key) {
      self.block_order.push(key.clone());
    }
    let generation = self.generation;
    let entry = self.blocks.entry(key).or_insert_with(|| XiaodouAccBlock {
      generation,
      ..Default::default()
    });
    entry.is_code = true;
    if !lang.trim().is_empty() {
      entry.language = lang.trim().to_string();
    }
    if code.is_empty() {
      return;
    }
    if overwrite {
      entry.content =
        crate::reply_capture::apply_snapshot(&entry.content, code);
    } else {
      entry.content =
        crate::reply_capture::apply_ambiguous_chunk(&entry.content, code);
    }
  }

  pub fn combined_text(&self) -> String {
    // 同一气泡的多种表示（patch blocks / message / root）可能
    // 同时进累积器：同代次、内容互含或差首字的 block 是同一
    // 表示的重复，合并成一份而不是拼接重复。顺序分片（互不
    // 包含）照常拼接；代码 block 不参与去重（分片续写）。
    struct KeptBlock {
      generation: u32,
      source: &'static str,
      is_code: bool,
      language: String,
      content: String,
      compact: String,
    }
    let mut kept: Vec<KeptBlock> = Vec::new();
    for id in &self.block_order {
      let Some(block) = self.blocks.get(id) else {
        continue;
      };
      if block.content.is_empty() {
        continue;
      }
      let bid = id.split_once(':').map(|(_, b)| b).unwrap_or(id.as_str());
      let source: &'static str = if bid == "message" || bid.starts_with("message:") {
        "message"
      } else if bid == "root_blocks" || bid.starts_with("root_blocks:") {
        "root"
      } else {
        "patch"
      };
      let compact = if block.is_code {
        String::new()
      } else {
        crate::reply_capture::compact_reply_text(&block.content)
      };
      if !block.is_code {
        let dup_pos = kept.iter().position(|k| {
          k.generation == block.generation
            && !k.is_code
            && blocks_are_same_repr(
              k.source,
              &k.content,
              &k.compact,
              source,
              &block.content,
              &compact,
            )
        });
        if let Some(pos) = dup_pos {
          let merged =
            crate::reply_capture::merge_reply_texts(&kept[pos].content, &block.content);
          kept[pos].compact = crate::reply_capture::compact_reply_text(&merged);
          kept[pos].content = merged;
          continue;
        }
      }
      kept.push(KeptBlock {
        generation: block.generation,
        source,
        is_code: block.is_code,
        language: block.language.clone(),
        content: block.content.clone(),
        compact,
      });
    }
    let mut joined = String::new();
    let mut prev_generation: Option<u32> = None;
    for block in &kept {
      // 代次变化 = 新气泡：分段，不与上一气泡粘连成一段。
      if prev_generation.is_some_and(|g| g != block.generation)
        && !joined.is_empty()
        && !joined.ends_with("\n\n")
      {
        joined.push_str("\n\n");
      }
      prev_generation = Some(block.generation);
      if block.is_code {
        joined.push_str(&format!("\n```{}\n{}\n```\n", block.language, block.content));
      } else {
        joined.push_str(&block.content);
      }
    }
    let full: Vec<String> = self.full_texts.iter().map(|(_, t)| t.clone()).collect();
    merge_full_and_block_texts(&full, joined.trim())
  }

  /// 统一帧门控：任何事件名/角色标记的帧，只要携带助手文本
  /// 表示（patch / message / root 任一），文本就进累积器，
  /// 不整帧丢弃。旧门控三处整帧丢弃让首字陪葬：ACK 只认
  /// patch_op、用户回声只认 patch_op、FULL 只读内层 message
  /// 且同帧 patch 不处理。角色判定按表示各自的 user_type：
  /// message 是用户回声只拦 message 表示，root/patch 照常收；
  /// 与回声文本相同的另一侧表示是用户文本镜像，拦下防串话。
  /// 每帧打一行日志（只记长度/首字/门控结论，不记全文/凭证）。
  pub fn push_event(&mut self, event_name: &str, raw_data: &str) -> bool {
    let trimmed_ev = event_name.trim();
    if trimmed_ev == "SSE_REPLY_END" {
      // 终帧可能捎带最后一片文本：先按普通帧处理再收尾，
      // 旧逻辑整帧丢弃，捎带的首/尾字无从救援。
      let data = raw_data.trim().trim_start_matches('\u{feff}');
      let changed = if data.is_empty() || data == "{}" {
        log_xiaodou_frame(trimmed_ev, "reply-end-empty", "", "", "", "", "");
        false
      } else {
        self.push_event("STREAM_MSG_NOTIFY", data)
      };
      self.finished = true;
      // 气泡边界：后续帧（第二气泡）换代隔离，不复用上一气泡的 block。
      self.pending_seal = true;
      self.current_message_id = None;
      return changed;
    }

    let trimmed_data = raw_data.trim().trim_start_matches('\u{feff}');
    if trimmed_data.is_empty() {
      log_xiaodou_frame(trimmed_ev, "empty-data", "", "", "", "", "");
      return false;
    }
    let Ok(val) = serde_json::from_str::<Value>(trimmed_data) else {
      let is_error = trimmed_ev == "STREAM_ERROR" || trimmed_ev == "gateway-error";
      if is_error {
        self.error_msg = Some(trimmed_data.to_string());
        self.finished = true;
      }
      log_xiaodou_frame(
        trimmed_ev,
        if is_error { "error-text" } else { "parse-fail" },
        "",
        "",
        "",
        "",
        "",
      );
      return false;
    };

    let before = self.combined_text();
    let is_status = matches!(
      trimmed_ev,
      "SSE_HEARTBEAT" | "SSE_LOADING_STATE" | "STREAM_TIMEOUT_CONTROL"
    );
    let is_ack = trimmed_ev == "SSE_ACK";
    let is_error = trimmed_ev == "STREAM_ERROR" || trimmed_ev == "gateway-error";
    let is_full = trimmed_ev == "FULL_MSG_NOTIFY";
    // 裸 text/content 表示只在已知携带回复的帧放行；状态/未知
    // 帧的裸 text 多半是状态文案，结构化表示才算回复分片。
    let allow_bare = matches!(
      trimmed_ev,
      "STREAM_MSG_NOTIFY" | "STREAM_CHUNK" | "CHUNK_DELTA" | "FULL_MSG_NOTIFY"
        | "SSE_ACK" | ""
    );

    if is_ack {
      if let Some(qid) = val
        .get("query_list")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|q| q.get("question_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        self.question_id = Some(qid.to_string());
      }
      if let Some(sec) = val.get("ack_client_meta")
        .and_then(|m| m.get("section_id").or_else(|| m.get("last_section_id")))
        .or_else(|| val.get("section_id"))
        .and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty() && *v != "0")
      {
        self.section_id = Some(sec.to_string());
      }
      if let Some(cid) = val
        .get("ack_client_meta")
        .and_then(|m| m.get("conversation_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        self.conversation_id = Some(cid.to_string());
      }
    }

    // 三种文本表示先全部提取，再按各自角色门控，不先整帧判死。
    let message_obj = val.get("message").filter(|m| m.is_object());
    let message_user_type = message_obj.and_then(msg_user_type);
    let root_user_type = msg_user_type(&val);
    let message_text_all = message_obj
      .map(extract_text_from_message_obj)
      .unwrap_or_default();
    let root_text_all = extract_root_text(&val, allow_bare);
    let patch_chunks = collect_patch_chunks(&val);
    let patch_text: String = patch_chunks.iter().map(|c| c.text.as_str()).collect();

    let message_echo = message_user_type == Some(1);
    let root_echo = root_user_type == Some(1);
    // 错误帧的 message 表示是错误文案不是回复，只救援 patch/root。
    let mut message_text = if message_echo || is_error {
      String::new()
    } else {
      message_text_all.clone()
    };
    let mut root_text = if root_echo {
      String::new()
    } else {
      root_text_all.clone()
    };
    // 一侧是用户回声、另一侧文本与回声相同：用户文本镜像，拦下；
    // 不同才是捎带的助手分片，放行（首字救援的关键区别）。
    let root_mirror = message_echo
      && !root_text.trim().is_empty()
      && root_text.trim() == message_text_all.trim();
    if root_mirror {
      root_text.clear();
    }
    let message_mirror = root_echo
      && !message_text.trim().is_empty()
      && message_text.trim() == root_text_all.trim();
    if message_mirror {
      message_text.clear();
    }
    // ACK 捎带的用户提问镜像同样拦下，助手首片与提问不同照常收。
    if is_ack {
      if let Some(prompt) = ack_query_prompt(&val) {
        if message_text.trim() == prompt.trim() {
          message_text.clear();
        }
        if root_text.trim() == prompt.trim() {
          root_text.clear();
        }
      }
    }

    // 媒体也是载荷：纯媒体 FULL/流式帧（生图等）文本为空，
    // 旧通用路径照常收媒体，统一门控不许把它们判 no-payload
    // 整帧丢弃。媒体只收助手侧表示，回声/镜像附件不串入。
    let mut media_candidates: Vec<GroupMediaAttachment> = Vec::new();
    if !message_echo && !root_echo && !message_mirror && !root_mirror {
      collect_xiaodou_media_from_value(&val, &mut media_candidates, 0);
    } else {
      if let Some(patch) = val.get("patch_op") {
        collect_xiaodou_media_from_value(patch, &mut media_candidates, 0);
      }
      if !root_echo && !root_mirror {
        for key in ["content_block", "content", "content_v2"] {
          if let Some(v) = val.get(key) {
            collect_xiaodou_media_from_value(v, &mut media_candidates, 0);
          }
        }
      }
      if !message_echo && !message_mirror {
        if let Some(m) = message_obj {
          collect_xiaodou_media_from_value(m, &mut media_candidates, 0);
        }
      }
    }
    // 创作占位探测必须在 no-payload 门之前：占位帧常无文本
    // 无媒体，整帧判 no-payload 返回前先把「正在生图/生视频」
    // 记下，回拉阶段才知道要等媒体。只认助手侧表示：用户
    // 上传图的回声/镜像不置位（与上面媒体收集同一套门控）；
    // 错误帧不置位（已失败，不必等创作）。
    if !is_error {
      let (hint_media, hint_video) = if !message_echo && !root_echo && !message_mirror && !root_mirror {
        detect_xiaodou_media_creation_hint(&val, 0)
      } else {
        let mut hm = false;
        let mut hv = false;
        if let Some(patch) = val.get("patch_op") {
          let (m, v) = detect_xiaodou_media_creation_hint(patch, 0);
          hm |= m;
          hv |= v;
        }
        if !root_echo && !root_mirror {
          // 根表示是助手侧：扫根对象但跳过内层 message
          // （它可能是用户回声/镜像）。
          let (m, v) = detect_xiaodou_media_creation_hint_inner(&val, 0, true);
          hm |= m;
          hv |= v;
        }
        if !message_echo && !message_mirror {
          if let Some(m_obj) = message_obj {
            let (m, v) = detect_xiaodou_media_creation_hint(m_obj, 0);
            hm |= m;
            hv |= v;
          }
        }
        (hm, hv)
      };
      self.saw_media_creation |= hint_media;
      self.saw_video_creation |= hint_video;
    }
    let has_payload = !patch_chunks.is_empty()
      || !message_text.trim().is_empty()
      || !root_text.trim().is_empty()
      || !media_candidates.is_empty();
    if is_error {
      self.error_code = val
        .get("error_code")
        .or_else(|| val.get("code"))
        .and_then(|v| v.as_i64());
      let msg = val
        .get("error_msg")
        .or_else(|| val.get("message"))
        .or_else(|| val.get("error_message"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("小豆流式回复失败")
        .to_string();
      self.error_msg = Some(msg);
      self.finished = true;
      if !has_payload {
        log_xiaodou_frame(
          trimmed_ev,
          "error",
          &patch_text,
          &message_text_all,
          &root_text_all,
          &before,
          &before,
        );
        return false;
      }
    } else if !has_payload {
      let gate = if is_status {
        "pure-status"
      } else if is_ack {
        "ack-no-payload"
      } else if message_echo || root_echo {
        "user-echo"
      } else {
        "no-payload"
      };
      log_xiaodou_frame(
        trimmed_ev,
        gate,
        &patch_text,
        &message_text_all,
        &root_text_all,
        &before,
        &before,
      );
      return false;
    }
    let gate = if is_error {
      "error-rescued"
    } else if is_ack {
      "ack-rescued"
    } else if is_status {
      "status-rescued"
    } else if message_echo || root_echo {
      "echo-rescued"
    } else if is_full {
      "full"
    } else {
      "stream"
    };

    // 气泡身份只认助手侧 id：回声 id 变化不许把助手气泡换代切碎。
    let frame_mid = (if message_echo {
      None
    } else {
      message_obj.and_then(|m| msg_str_field(m, &["message_id", "msg_id"]))
    })
    .or_else(|| {
      if root_echo {
        None
      } else {
        msg_str_field(&val, &["message_id", "msg_id"])
      }
    });
    self.note_message_id(frame_mid.clone());

    for item in media_candidates {
      if !self.media.iter().any(|m| m.url == item.url) {
        self.media.push(item);
      }
    }

    // patch 分片先进 blocks（FULL 同帧 patch 是同一气泡分片，
    // 先入块再封 FULL，combined 合并去重；旧逻辑 FULL 直接
    // return，同帧 patch 整片陪葬）。
    for chunk in &patch_chunks {
      if chunk.is_code {
        self.upsert_code_block(&chunk.block_id, &chunk.language, &chunk.text, false);
      } else {
        self.upsert_block_text(&chunk.block_id, &chunk.text, false);
      }
    }

    if is_full {
      if self.section_id.is_none() {
        self.section_id = message_obj
          .and_then(|m| msg_str_field(m, &["section_id", "last_section_id"]))
          .or_else(|| msg_str_field(&val, &["section_id", "last_section_id"]));
      }
      if self.conversation_id.is_none() {
        self.conversation_id = message_obj
          .and_then(|m| msg_str_field(m, &["conversation_id"]))
          .or_else(|| msg_str_field(&val, &["conversation_id"]));
      }
      // FULL 文本 = message 表示 + root 表示合并选完整者：
      // 旧逻辑只读内层 message，外层完整版（首字在外层）陪葬。
      let mut cands: Vec<String> = Vec::new();
      push_text_candidate(&mut cands, Some(message_text.clone()));
      push_text_candidate(&mut cands, Some(root_text.clone()));
      if cands.is_empty() {
        for key in ["brief", "tts_content"] {
          if let Some(t) = val
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|t| !t.trim().is_empty())
          {
            cands.push(t.to_string());
            break;
          }
        }
      }
      if let Some(txt) = merge_text_candidates(&cands) {
        let txt = txt.trim().to_string();
        if let Some(pos) = frame_mid.as_ref().and_then(|id| {
          self
            .full_texts
            .iter()
            .position(|(existing, _)| existing.as_deref() == Some(id.as_str()))
        }) {
          // 同一气泡的重复/累计 FULL：合并选完整者，不按长度
          // 替换——缺首字但多了代码块的版本更长，替换会丢首字。
          let existing = self.full_texts[pos].1.clone();
          self.full_texts[pos].1 =
            crate::reply_capture::apply_snapshot(&existing, &txt);
        } else if frame_mid.is_some() {
          // 不同 message_id 是不同气泡：哪怕文本互含也逐条保留，
          // 不许 contains 去重把第一条替换/吞掉。
          self.full_texts.push((frame_mid.clone(), txt));
        } else if self
          .full_texts
          .iter()
          .any(|(_, t)| t == &txt || t.starts_with(txt.as_str()))
        {
          // 无 id 且已被已有完整气泡覆盖（重复/残影）：跳过。
        } else if let Some(pos) = self
          .full_texts
          .iter()
          .position(|(_, t)| txt.starts_with(t.as_str()))
        {
          // 无 id 的累计快照（以已有文本为前缀）：替换为更完整版本。
          self.full_texts[pos].1 = txt;
        } else {
          self.full_texts.push((None, txt));
        }
        // 完整气泡已确认：后续流式帧属于下一气泡，换代隔离。
        self.pending_seal = true;
        self.current_message_id = None;
      }
      let after = self.combined_text();
      log_xiaodou_frame(
        trimmed_ev,
        gate,
        &patch_text,
        &message_text_all,
        &root_text_all,
        &before,
        &after,
      );
      return after != before;
    }

    // message/root 表示与本帧 patch 是同一分片的重复表示时
    // 不重复入块；是累计超集时照常入块，combined 跨表示
    // 合并补齐（首字在任一表示里都不丢）。
    // STREAM_MSG_NOTIFY message 表示是 delta 分片（h / ttps…）：
    // 按 delta 追加，cumulative 快照由 upsert 启发式整段合并。
    let mut frame_text = patch_text.clone();
    if !message_text.trim().is_empty() && !repr_covered_by(&frame_text, &message_text) {
      let key = match &frame_mid {
        Some(id) => format!("message:{id}"),
        None => "message".to_string(),
      };
      self.upsert_block_text(&key, &message_text, false);
      frame_text.push_str(&message_text);
    }
    if !root_text.trim().is_empty() && !repr_covered_by(&frame_text, &root_text) {
      let key = match &frame_mid {
        Some(id) => format!("root_blocks:{id}"),
        None => "root_blocks".to_string(),
      };
      self.upsert_block_text(&key, &root_text, false);
    }

    let after = self.combined_text();
    log_xiaodou_frame(
      trimmed_ev,
      gate,
      &patch_text,
      &message_text_all,
      &root_text_all,
      &before,
      &after,
    );
    after != before
  }
}

/// 两个同代次 block 是否同一文本的重复表示（互含/差首字）。
/// 跨来源（patch/message/root）短文本也认；同为 patch 的顺序
/// 分片只认较长互含或差首字，避免「好」+「好」分片被吞。
fn blocks_are_same_repr(
  a_source: &str,
  a_text: &str,
  a_compact: &str,
  b_source: &str,
  b_text: &str,
  b_compact: &str,
) -> bool {
  if a_compact.is_empty() || b_compact.is_empty() {
    return false;
  }
  let a_len = a_compact.chars().count();
  let b_len = b_compact.chars().count();
  let min_len = a_len.min(b_len);
  if a_compact == b_compact {
    return a_source != b_source || min_len >= 4;
  }
  if min_len >= 4 {
    let (short, long) = if a_len <= b_len {
      (a_compact, b_compact)
    } else {
      (b_compact, a_compact)
    };
    if long.contains(short) {
      return true;
    }
  }
  a_len.abs_diff(b_len) <= 140
    && (crate::reply_capture::restore_head_prefix(a_text, b_text).is_some()
      || crate::reply_capture::restore_head_prefix(b_text, a_text).is_some())
}

/// `needle` 表示是否已被本帧已收文本覆盖（重复表示不重复入块）。
fn repr_covered_by(haystack: &str, needle: &str) -> bool {
  if haystack.trim().is_empty() || needle.trim().is_empty() {
    return false;
  }
  if crate::reply_capture::text_covered_by(&[haystack.to_string()], needle) {
    return true;
  }
  let hay = crate::reply_capture::compact_reply_text(haystack);
  let needle_compact = crate::reply_capture::compact_reply_text(needle);
  !needle_compact.is_empty() && hay.contains(&needle_compact)
}

/// ACK 帧 query_list 里捎带的用户提问文本（镜像拦截用）。
fn ack_query_prompt(val: &Value) -> Option<String> {
  let q = val.get("query_list")?.as_array()?.first()?;
  for key in ["content", "text", "query", "prompt"] {
    if let Some(v) = q.get(key) {
      if let Some(t) = extract_text_from_block_content(v) {
        if !t.trim().is_empty() {
          return Some(t);
        }
      }
    }
  }
  None
}

/// 帧级日志：只记事件名、门控结论、各表示长度/首字与合并
/// 前后长度/首字，永不记全文或凭证。真机复现首字丢失时
/// 靠这一行定案是哪一帧、哪种表示没进来。
fn log_xiaodou_frame(
  event_name: &str,
  gate: &str,
  patch_text: &str,
  message_text: &str,
  root_text: &str,
  before: &str,
  after: &str,
) {
  let ev: String = event_name
    .chars()
    .take(48)
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
        c
      } else {
        '?'
      }
    })
    .collect();
  let fmt = |t: &str| {
    let (n, first) = crate::reply_capture::text_len_first_char(t);
    format!(
      "{n}/{}",
      first.map(|c| c.to_string()).unwrap_or_else(|| "-".to_string())
    )
  };
  let (before_len, _) = crate::reply_capture::text_len_first_char(before);
  let (after_len, after_first) = crate::reply_capture::text_len_first_char(after);
  eprintln!(
    "[xiaodou] frame ev={ev} gate={gate} patch={} message={} root={} combined={before_len}->{after_len} first={}",
    fmt(patch_text),
    fmt(message_text),
    fmt(root_text),
    after_first
      .map(|c| c.to_string())
      .unwrap_or_else(|| "-".to_string())
  );
}

struct PatchChunk {
  block_id: String,
  text: String,
  is_code: bool,
  language: String,
}

/// 从一个值里认代码块（code_block 对象 / {"code":…} 对象或
/// JSON 字符串），返回 (language, code)。
fn code_block_parts(v: &Value) -> Option<(String, String)> {
  if let Some(cb) = v.get("code_block") {
    if let Some(code) = cb.get("code").and_then(|c| c.as_str()) {
      let lang = cb
        .get("language")
        .and_then(|l| l.as_str())
        .unwrap_or("")
        .to_string();
      return Some((lang, code.to_string()));
    }
  }
  if let Some(s) = v.as_str() {
    if let Ok(inner) = serde_json::from_str::<Value>(s.trim()) {
      return code_block_parts(&inner);
    }
    return None;
  }
  if let Some(code) = v.get("code").and_then(|c| c.as_str()) {
    let lang = v
      .get("language")
      .and_then(|l| l.as_str())
      .unwrap_or("")
      .to_string();
    return Some((lang, code.to_string()));
  }
  None
}

fn collect_block_chunks(blocks: &[Value], chunks: &mut Vec<PatchChunk>) {
  for (idx, b) in blocks.iter().enumerate() {
    let bid = b
      .get("block_id")
      .and_then(|v| v.as_str())
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
      .unwrap_or_else(|| format!("block_{idx}"));
    // 代码块可能在 content / content_v2 / block 本体任一处，
    // 旧逻辑只看 content.code_block，content_v2 里的代码
    // 分片被当普通文本围栏追加、续写拼垃圾。
    let code = [b.get("content"), b.get("content_v2"), Some(b)]
      .into_iter()
      .flatten()
      .find_map(code_block_parts);
    let txt = extract_text_from_blocks(std::slice::from_ref(b));
    match code {
      Some((language, code_text)) => {
        // 同 block 还带代码之外的正文时用合并文本（正文+围栏），
        // 只推代码 chunk 会把正文丢掉；纯代码分片走代码通道续写。
        let txt_compact = crate::reply_capture::compact_reply_text(&txt);
        let code_compact = crate::reply_capture::compact_reply_text(&code_text);
        if txt_compact.chars().count() > code_compact.chars().count() + language.chars().count() + 4
        {
          chunks.push(PatchChunk {
            block_id: bid,
            text: txt,
            is_code: false,
            language: String::new(),
          });
        } else {
          chunks.push(PatchChunk {
            block_id: bid,
            text: code_text,
            is_code: true,
            language,
          });
        }
      }
      None => {
        if !txt.is_empty() {
          chunks.push(PatchChunk {
            block_id: bid,
            text: txt,
            is_code: false,
            language: String::new(),
          });
        }
      }
    }
  }
}

/// 收集 patch_op 全部文本分片：patch_op 数组/单对象、
/// patch_value 对象/字符串、content_block 数组/JSON 字符串、
/// patch 层 text_block/code_block/content/content_v2/text/message
/// 表示都认。patch 层表示与 content_block 是同一分片的重复
/// 表示时只收一份，累计超集照常收（combined 合并）。
fn collect_patch_chunks(val: &Value) -> Vec<PatchChunk> {
  let mut chunks: Vec<PatchChunk> = Vec::new();
  let patches: Vec<&Value> = match val.get("patch_op") {
    Some(Value::Array(a)) => a.iter().collect(),
    Some(obj @ Value::Object(_)) => vec![obj],
    _ => return chunks,
  };
  for p in patches {
    let pv = p.get("patch_value").unwrap_or(p);
    let top_block_id = p
      .get("patch_object")
      .and_then(|v| v.as_str())
      .filter(|s| !s.is_empty())
      .or_else(|| p.get("block_id").and_then(|v| v.as_str()))
      .unwrap_or("")
      .to_string();
    let patch_start = chunks.len();
    if let Some(s) = pv.as_str() {
      if let Some(txt) = extract_text_from_block_content(&Value::String(s.to_string())) {
        if !txt.is_empty() {
          chunks.push(PatchChunk {
            block_id: top_block_id.clone(),
            text: txt,
            is_code: false,
            language: String::new(),
          });
        }
      }
      continue;
    }
    if let Some(cb) = pv.get("content_block") {
      match cb {
        Value::Array(blocks) => collect_block_chunks(blocks, &mut chunks),
        Value::String(s) => {
          if let Ok(Value::Array(blocks)) = serde_json::from_str::<Value>(s.trim()) {
            collect_block_chunks(&blocks, &mut chunks);
          }
        }
        Value::Object(_) => collect_block_chunks(std::slice::from_ref(cb), &mut chunks),
        _ => {}
      }
    }
    // patch 层重复表示：已被 content_block 分片覆盖的不重复收。
    let mut reps: Vec<PatchChunk> = Vec::new();
    if let Some(v) = pv.get("text_block") {
      if let Some(txt) = extract_text_from_block_content(v) {
        reps.push(PatchChunk {
          block_id: top_block_id.clone(),
          text: txt,
          is_code: false,
          language: String::new(),
        });
      }
    }
    if let Some(cb) = pv.get("code_block") {
      if let Some((language, code)) = code_block_parts(cb) {
        reps.push(PatchChunk {
          block_id: top_block_id.clone(),
          text: code,
          is_code: true,
          language,
        });
      }
    }
    for key in ["content", "content_v2", "text"] {
      if let Some(v) = pv.get(key) {
        if let Some((language, code)) = code_block_parts(v) {
          reps.push(PatchChunk {
            block_id: top_block_id.clone(),
            text: code,
            is_code: true,
            language,
          });
        } else if let Some(txt) = extract_text_from_block_content(v) {
          reps.push(PatchChunk {
            block_id: top_block_id.clone(),
            text: txt,
            is_code: false,
            language: String::new(),
          });
        }
      }
    }
    if let Some(m) = pv.get("message").filter(|m| m.is_object()) {
      if msg_user_type(m) != Some(1) {
        let txt = extract_text_from_message_obj(m);
        if !txt.trim().is_empty() {
          reps.push(PatchChunk {
            block_id: top_block_id.clone(),
            text: txt,
            is_code: false,
            language: String::new(),
          });
        }
      }
    }
    for rep in reps {
      let joined: String = chunks[patch_start..]
        .iter()
        .map(|c| {
          if c.is_code {
            format!("\n```{}\n{}\n```\n", c.language, c.text)
          } else {
            c.text.clone()
          }
        })
        .collect();
      if !rep.text.is_empty() && !repr_covered_by(&joined, &rep.text) {
        chunks.push(rep);
      }
    }
  }
  chunks
}

fn xiaodou_is_pure_link(text: &str) -> bool {
  crate::reply_capture::is_pure_link(text)
}

fn xiaodou_text_covered_by(haystack: &str, needle: &str) -> bool {
  crate::reply_capture::text_covered_by(&[haystack.to_string()], needle)
}

/// FULL_MSG_NOTIFY 的完整气泡与 patch blocks 流式文本合并去重。
/// 旧逻辑 full_texts 非空就忽略 blocks，第二气泡只走 blocks 时会被丢掉。
fn merge_full_and_block_texts(full_texts: &[String], blocks_text: &str) -> String {
  let parts: Vec<&str> = full_texts
    .iter()
    .map(|t| t.trim())
    .filter(|t| !t.is_empty())
    .collect();
  let blocks = blocks_text.trim();
  if parts.is_empty() {
    return blocks.to_string();
  }
  if blocks.is_empty() {
    return parts.join("\n\n");
  }
  // FULL 版少首字、blocks 版完整时（「的，我截取…」vs「好的，我截取…」）：
  // blocks 以一小段前缀 + 全部 FULL 气泡（仅差空白）构成，把前缀
  // 补回第一气泡，不许缺字版覆盖完整版、也不重复整段。
  // 通用对齐补首字：blocks 版完整、FULL 版缺首字时补回，
  // 容忍分段（首字独立成段）/围栏/多气泡差异——旧条件要求
  // compact 完全相等，带代码块或第二气泡时必然失效。
  if let Some(restored) =
    crate::reply_capture::restore_head_prefix(blocks, &parts.join("\n\n"))
  {
    // blocks 还带 FULL 没有的内容（代码块等）时用 blocks 本身，
    // 补首字版会把代码块丢掉、工具块就执行不了。
    let blocks_compact = crate::reply_capture::compact_reply_text(blocks);
    let restored_compact = crate::reply_capture::compact_reply_text(&restored);
    if blocks_compact.chars().count() > restored_compact.chars().count()
      && parts.iter().all(|part| xiaodou_text_covered_by(blocks, part)
        || crate::reply_capture::restore_head_prefix(blocks, part).is_some())
    {
      return blocks.to_string();
    }
    return restored;
  }
  // 反方向：FULL 版完整、blocks 版缺首字（带代码块等）时
  // 同样补头合并，旧逻辑只有 blocks->FULL 一个方向。
  if crate::reply_capture::restore_head_prefix(&parts.join("\n\n"), blocks).is_some() {
    return crate::reply_capture::merge_reply_texts(blocks, &parts.join("\n\n"));
  }
  if let Some(pos) = blocks.find(parts[0]) {
    if pos > 0 {
      let head = &blocks[..pos];
      let compact = |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
      if compact(&blocks[pos..]) == compact(&parts.join("\n\n")) {
        return format!("{}{}", head.trim(), parts.join("\n\n"));
      }
    }
  }
  // blocks 是累计文本时先剥掉已确认气泡的前缀，剩余即新气泡内容。
  // 反复尝试所有气泡（不要求与 blocks 顺序一致）：任一气泡是当前
  // 前缀就剥掉再继续，避免首个不匹配就 break 留下整段重复。
  let mut rest = blocks;
  loop {
    let trimmed_rest = rest.trim_start_matches(['\n', ' ', '\t']);
    match parts.iter().find_map(|part| trimmed_rest.strip_prefix(part)) {
      Some(stripped) => rest = stripped,
      None => {
        rest = trimmed_rest;
        break;
      }
    }
  }
  let rest = rest.trim();
  let mut out = parts.join("\n\n");
  if rest.is_empty() || xiaodou_text_covered_by(&out, rest) {
    return out;
  }
  for para in rest.split("\n\n") {
    let para = para.trim();
    if !para.is_empty() && !xiaodou_text_covered_by(&out, para) {
      out.push_str("\n\n");
      out.push_str(para);
    }
  }
  out
}

/// 回拉气泡列表：按 conversation 过滤（防群/单聊串话）、时间窗/qid 双认、
/// id+文本去重（纯链接第二气泡不被第一条提到链接吞掉）。
fn extract_recent_bubbles(
  messages: &[Value],
  question_id: Option<&str>,
  started_sec: i64,
  conversation_id: Option<&str>,
) -> Vec<(Option<String>, String)> {
  extract_recent_bubbles_timed(messages, question_id, started_sec, conversation_id)
    .into_iter()
    .map(|(id, t, _)| (id, t))
    .collect()
}

/// 同上，带气泡时间戳（毫秒）：单聊同步靠它判主动推送是否新于本地。
fn extract_recent_bubbles_timed(
  messages: &[Value],
  question_id: Option<&str>,
  started_sec: i64,
  conversation_id: Option<&str>,
) -> Vec<(Option<String>, String, u64)> {
  let target_conv = conversation_id.map(str::trim).filter(|v| !v.is_empty());
  let mut found: Vec<(i64, usize, Option<String>, String)> = Vec::new();
  // 定位门计数：零回复复现时靠这行日志区分是哪道门关的。
  let (mut n_user, mut n_conv_miss, mut n_conv_none, mut n_time_miss, mut n_empty_text) =
    (0usize, 0usize, 0usize, 0usize, 0usize);
  for (idx, raw_msg) in messages.iter().enumerate() {
    let msg = normalize_recent_message(raw_msg);
    // 角色门与流式口径统一：只排除明确的用户消息（user_type==1）；
    // 历史条目 user_type 缺失/其他值时靠 conversation/qid 锚认领，
    // 不再严格 ==2 一刀切（同步 qid=None 时曾因此必空）。
    if msg_user_type(&msg) == Some(1) {
      n_user += 1;
      continue;
    }
    let reply_id = msg_str_field(&msg, &["reply_id"]).unwrap_or_default();
    let create_time = msg.get("create_time").and_then(|v| v.as_i64())
      .or_else(|| msg.get("create_time_ms").and_then(|v| v.as_i64()).map(|ms| ms / 1000))
      .unwrap_or(0);
    let matches_qid = question_id.is_some_and(|q| !q.is_empty() && reply_id == q);
    let mut conv_explicit_match = false;
    if let Some(target) = target_conv {
      match msg_str_field(&msg, &["conversation_id"]) {
        Some(cid) if cid != target => {
          n_conv_miss += 1;
          continue;
        }
        Some(_) => conv_explicit_match = true,
        None if !matches_qid => {
          n_conv_none += 1;
          continue;
        }
        None => {}
      }
    }
    // 时间门：create_time 缺失记 0 时，若 conversation 明确命中，
    // 不因字段缺失整条丢弃（同步路径无 qid 豁免，曾必空）。
    let matches_time = create_time >= started_sec.saturating_sub(2)
      || (create_time == 0 && conv_explicit_match);
    if !matches_qid && !matches_time {
      n_time_miss += 1;
      continue;
    }
    let txt = extract_text_from_message_obj(&msg).trim().to_string();
    if txt.is_empty() {
      n_empty_text += 1;
      continue;
    }
    let bubble_id = msg_str_field(&msg, &["message_id", "msg_id", "id"])
      .or_else(|| (!reply_id.is_empty()).then(|| format!("{reply_id}@{create_time}")));
    if bubble_id.is_some() {
      // 有 id 就按 id 认气泡：同 id 是同一条的重复/累计版本，更新之；
      // 不同 id 是不同气泡，哪怕文本相同/互含/纯链接都逐条保留，
      // 不许 contains 去重吞掉第一条。
      if let Some(slot) = found.iter_mut().find(|(_, _, id, _)| id == &bubble_id) {
        // 同 id 合并选完整者/补首字，不按长度替换（同 FULL）。
        slot.3 = crate::reply_capture::apply_snapshot(&slot.3.clone(), &txt);
        continue;
      }
      found.push((create_time, idx, bubble_id, txt));
      continue;
    }
    // 无 id 才走文本启发式：已被覆盖跳过，累计快照（前缀）替换。
    if found
      .iter()
      .any(|(_, _, _, t)| t.split("\n\n").any(|para| para.trim() == txt))
    {
      continue;
    }
    if !xiaodou_is_pure_link(&txt)
      && found.iter().any(|(_, _, _, t)| t.starts_with(txt.as_str()))
    {
      continue;
    }
    if let Some(slot) = found.iter_mut().find(|(_, _, _, t)| {
      !xiaodou_is_pure_link(t) && txt.len() > t.len() && txt.starts_with(t.as_str())
    }) {
      slot.3 = txt;
      continue;
    }
    found.push((create_time, idx, bubble_id, txt));
  }
  if found.is_empty() && !messages.is_empty() {
    eprintln!(
      "[xiaodou] extract_recent_bubbles empty: total={} user={} conv_miss={} conv_none={} time_miss={} empty_text={} since={}",
      messages.len(),
      n_user,
      n_conv_miss,
      n_conv_none,
      n_time_miss,
      n_empty_text,
      started_sec
    );
  }
  found.sort_by_key(|(t, idx, _, _)| (*t, *idx));
  found
    .into_iter()
    .map(|(sec, _, id, t)| (id, t, if sec > 0 { (sec as u64) * 1000 } else { 0 }))
    .collect()
}

fn find_assistant_replies_in_recent(
  messages: &[Value],
  question_id: Option<&str>,
  started_sec: i64,
  conversation_id: Option<&str>,
) -> Option<(String, Vec<GroupMediaAttachment>)> {
  let bubbles = extract_recent_bubbles(messages, question_id, started_sec, conversation_id);
  let mut media: Vec<GroupMediaAttachment> = Vec::new();
  let target_conv = conversation_id.map(str::trim).filter(|v| !v.is_empty());
  for raw_msg in messages {
    let msg = normalize_recent_message(raw_msg);
    if msg_user_type(&msg) != Some(2) {
      continue;
    }
    // 媒体与文本气泡同一套定位门（qid/时间窗/会话）：旧逻辑
    // 只看 user_type+会话，上一轮的旧图会串进本轮回复。
    let reply_id = msg_str_field(&msg, &["reply_id"]).unwrap_or_default();
    let create_time = msg
      .get("create_time")
      .and_then(|v| v.as_i64())
      .or_else(|| msg.get("create_time_ms").and_then(|v| v.as_i64()).map(|ms| ms / 1000))
      .unwrap_or(0);
    let matches_qid = question_id.is_some_and(|q| !q.is_empty() && reply_id == q);
    let mut conv_explicit_match = false;
    if let Some(target) = target_conv {
      match msg_str_field(&msg, &["conversation_id"]) {
        Some(cid) if cid != target => continue,
        Some(_) => conv_explicit_match = true,
        None if !matches_qid => continue,
        None => {}
      }
    }
    let matches_time = create_time >= started_sec.saturating_sub(2)
      || (create_time == 0 && conv_explicit_match);
    if !matches_qid && !matches_time {
      continue;
    }
    let mut msg_media = Vec::new();
    collect_xiaodou_media_from_value(&msg, &mut msg_media, 0);
    // markdown 媒体一并合并到回拉路径（纯媒体气泡文本为空
    // 进不了 bubbles，markdown 图只在这里能捞回）。
    let txt = extract_text_from_message_obj(&msg);
    for item in extract_markdown_media(&txt) {
      if !msg_media.iter().any(|m| m.url == item.url) {
        msg_media.push(item);
      }
    }
    for item in msg_media {
      if !media.iter().any(|m| m.url == item.url) {
        media.push(item);
      }
    }
  }
  if bubbles.is_empty() && media.is_empty() {
    return None;
  }
  let joined = bubbles
    .into_iter()
    .map(|(_, t)| t)
    .collect::<Vec<_>>()
    .join("\n\n");
  Some((joined, media))
}

/// 把回拉到的完整文本与流式已抓文本合并（通用核，见 reply_capture）。
fn merge_reply_texts(streamed: &str, pulled: &str) -> String {
  crate::reply_capture::merge_reply_texts(streamed, pulled)
}

fn cookie_value(cookie_header: &str, key: &str) -> Option<String> {
  for part in cookie_header.split(';') {
    if let Some((k, v)) = part.trim().split_once('=') {
      if k.trim().eq_ignore_ascii_case(key) && !v.trim().is_empty() {
        return Some(v.trim().trim_matches('"').to_string());
      }
    }
  }
  None
}

struct UploadedXiaodouImage { uri: String, cdn_url: String, name: String, format: String }

async fn upload_xiaodou_image(
  client: &reqwest::Client,
  cookie_header: &str,
  att: &DirectUploadAttachment,
) -> Result<UploadedXiaodouImage, String> {
  let bytes = if !att.data_base64.trim().is_empty() {
    base64::engine::general_purpose::STANDARD
      .decode(att.data_base64.trim())
      .map_err(|e| format!("附件 {} 数据损坏: {e}", att.name))?
  } else if let Some(path) = att.local_path.as_deref().filter(|p| !p.trim().is_empty()) {
    std::fs::read(path).map_err(|e| format!("读取附件 {} 失败: {e}", att.name))?
  } else {
    return Err(format!("附件 {} 没有可上传的数据", att.name));
  };
  let format = att.name.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
  let format = if format == "jpg" { "jpeg".to_string() } else { format };
  let boundary = format!("----fleet{}", Uuid::new_v4().simple());
  let mut body: Vec<u8> = Vec::new();
  body.extend_from_slice(format!(
    "--{boundary}\r\nContent-Disposition: form-data; name=\"data\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
    att.name.replace('"', "_"),
    if att.mime_type.trim().is_empty() { "image/png" } else { att.mime_type.trim() }
  ).as_bytes());
  body.extend_from_slice(&bytes);
  body.extend_from_slice(format!(
    "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_type\"\r\n\r\n{format}\r\n--{boundary}--\r\n"
  ).as_bytes());
  let csrf = cookie_value(cookie_header, "passport_csrf_token")
    .or_else(|| cookie_value(cookie_header, "passport_csrf_token_default"))
    .unwrap_or_default();
  let mut headers = HeaderMap::new();
  if let Ok(v) = HeaderValue::from_str(cookie_header) { headers.insert(COOKIE, v); }
  headers.insert(USER_AGENT, HeaderValue::from_static(CHROME_UA));
  headers.insert(HeaderName::from_static("origin"), HeaderValue::from_static(XIAODOU_WEB_ORIGIN));
  headers.insert(HeaderName::from_static("referer"), HeaderValue::from_static("https://www.doubao.com/chat"));
  if let Ok(v) = HeaderValue::from_str(&csrf) {
    headers.insert(HeaderName::from_static("x-tt-passport-csrf-token"), v);
  }
  if let Ok(v) = HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}")) {
    headers.insert(CONTENT_TYPE, v);
  }
  let aid = "582478";
  let upload_url = format!(
    "{XIAODOU_WEB_ORIGIN}/samantha/pages/upload_image?aid={aid}&real_aid={aid}&device_platform=web&language=zh&region=CN&sys_region=CN&pkg_type=release_version&version_code=20800&samantha_web=1&use-olympus-account=1&web_tab_id={}",
    Uuid::new_v4()
  );
  let resp = client.post(&upload_url).headers(headers).body(body).send().await
    .map_err(|e| format!("上传图片到小豆失败: {e}"))?;
  let status = resp.status().as_u16();
  let text = resp.text().await.unwrap_or_default();
  let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
  if status >= 400 || v.get("code").and_then(|c| c.as_i64()) != Some(0) {
    return Err(format!("上传图片到小豆失败 (HTTP {status}): {}", text.chars().take(180).collect::<String>()));
  }
  let uri_short = v.pointer("/data/uri").and_then(|x| x.as_str()).unwrap_or("").to_string();
  if uri_short.is_empty() {
    return Err("小豆图片上传未返回 uri".to_string());
  }
  // get_file_url 换取完整 uri + CDN
  let file_url = format!(
    "{XIAODOU_WEB_ORIGIN}/alice/message/get_file_url?aid={aid}&real_aid={aid}&device_platform=web&language=zh&region=CN&sys_region=CN&pkg_type=release_version&version_code=20800&samantha_web=1&use-olympus-account=1&web_tab_id={}",
    Uuid::new_v4()
  );
  let resp = client.post(&file_url)
    .headers(web_headers(cookie_header))
    .json(&json!({"uris":[uri_short],"type":"image","format":format,"expire_second":3600}))
    .send().await
    .map_err(|e| format!("获取小豆图片地址失败: {e}"))?;
  let text = resp.text().await.unwrap_or_default();
  let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
  let info = v.pointer("/data/file_urls/0").cloned().unwrap_or(Value::Null);
  let uri = info.get("uri").and_then(|x| x.as_str()).unwrap_or("").to_string();
  let cdn_url = info.get("main_url").and_then(|x| x.as_str()).unwrap_or("").to_string();
  if uri.is_empty() {
    return Err(format!("小豆图片地址获取失败: {}", text.chars().take(180).collect::<String>()));
  }
  Ok(UploadedXiaodouImage { uri, cdn_url, name: att.name.clone(), format })
}

pub async fn send_and_stream_reply(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  prompt: &str,
  attachments: &[DirectUploadAttachment],
  clear_context: bool,
  // None = direct chat (recent conversation); Some(None) = group chat
  // without a bound thread yet (create a dedicated conversation, never
  // reuse the direct-chat one); Some(Some(url)) = group bound thread.
  dedicated_thread: Option<Option<&str>>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  checkpoint: Option<crate::protocol_client::SubmissionCheckpoint<'_, bool>>,
) -> ProtocolOutcome<ProtocolReply> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth("缺少小豆（豆包）登录 Cookie".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 120) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let conv = match pull_recent_conv(&client, cookie_header, 30).await {
    ProtocolOutcome::Ok(c) => c,
    ProtocolOutcome::NeedsAuth(msg) => return ProtocolOutcome::NeedsAuth(msg),
    ProtocolOutcome::FallbackWebView(err) => return ProtocolOutcome::FallbackWebView(err),
    ProtocolOutcome::NeedsApproval { .. } => {
      return ProtocolOutcome::FallbackWebView("意外的审批状态".to_string());
    }
  };

  let now_ms = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as i64)
    .unwrap_or(0);
  let started_sec = now_ms / 1000;
  let local_msg_id = Uuid::new_v4().to_string().to_uppercase();
  let block_id = Uuid::new_v4().to_string();

  // Group isolation: resolve the conversation to write into.
  let (target_conv_id, target_section_id) = match dedicated_thread {
    None => (conv.conversation_id.clone(), conv.section_id.clone()),
    Some(Some(url)) => match parse_xiaodou_thread_url(url) {
      Some((cid, section)) => {
        // 旧绑定没存 section_id 时，从最近会话里按 conversation 反查补上。
        let section = section
          .or_else(|| section_id_for_conversation(&conv.messages, &cid))
          .unwrap_or_default();
        (cid, section)
      }
      None => (String::new(), String::new()),
    },
    Some(None) => (String::new(), String::new()),
  };
  let mut client_meta = serde_json::Map::new();
  client_meta.insert(
    "local_conversation_id".to_string(),
    json!(XIAODOU_LOCAL_CONV_ID),
  );
  client_meta.insert("bot_id".to_string(), json!(conv.bot_id));
  if !target_conv_id.is_empty() {
    client_meta.insert("conversation_id".to_string(), json!(target_conv_id));
  }
  if !target_section_id.is_empty() {
    client_meta.insert("last_section_id".to_string(), json!(target_section_id));
    client_meta.insert("section_id".to_string(), json!(target_section_id));
  }

  let mut content_blocks: Vec<Value> = Vec::new();
  for att in attachments {
    if !att.mime_type.to_ascii_lowercase().starts_with("image/") {
      return ProtocolOutcome::FallbackWebView(format!(
        "小豆协议暂不支持发送非图片附件「{}」，请移除后重试或改发图片",
        att.name
      ));
    }
    match upload_xiaodou_image(&client, cookie_header, att).await {
      Ok(img) => content_blocks.push(json!({
        "block_type": 10052,
        "content": {
          "attachment_block": { "attachments": [{
            "type": 1,
            "identifier": Uuid::new_v4().to_string(),
            "image": {
              "name": img.name,
              "uri": img.uri,
              "image_ori": { "url": img.cdn_url, "width": 64, "height": 64, "format": img.format, "url_formats": {} }
            },
            "parse_state": 0,
            "review_state": 0
          }]},
          "pc_event_block": ""
        },
        "block_id": Uuid::new_v4().to_string(),
        "parent_id": "",
        "meta_info": [],
        "append_fields": [],
        "is_finish": true,
        "patch_type": 2
      })),
      Err(e) => return ProtocolOutcome::FallbackWebView(e),
    }
  }
  content_blocks.push(json!({
    "block_type": 10000,
    "content": { "text_block": { "text": prompt } },
    "block_id": block_id,
    "parent_id": "",
    "meta_info": [],
    "append_fields": []
  }));
  let body = json!({
    "client_meta": Value::Object(client_meta),
    "messages": [{
      "local_message_id": local_msg_id,
      "content_block": content_blocks,
      "message_status": 0
    }],
    "option": {
      "send_message_scene": "keyboard",
      "create_time_ms": now_ms,
      "is_audio": false,
      "answer_with_suggest": false,
      "agent_mode": 1,
      "tts_switch": false,
      "need_deep_think": 0,
      "click_clear_context": clear_context,
      "from_suggest": false,
      "is_regen": false,
      "is_replace": false,
      "disable_sse_cache": false,
      "resend_for_regen": false,
      "scene_type": 0,
      "unique_key": local_msg_id,
      "need_create_conversation": target_conv_id.is_empty(),
      "conversation_init_option": {}
    },
    "ext": {
      "client_report_scene": "gui"
    }
  });

  let chat_url = format!(
    "{XIAODOU_API_ORIGIN}/chat/completion?aid={XIAODOU_AID}&device_platform=android&version_code={XIAODOU_VERSION_CODE}"
  );
  if let Some(checkpoint) = checkpoint {
    if let Err(error) = checkpoint(true).await {
      return ProtocolOutcome::FallbackWebView(error);
    }
  }
  // 流式专用客户端（读闲置超时 180s、无总超时）：共用 client 的
  // 120s 是含响应体的总超时，长回复生成超 120s 尾部被硬切断。
  let stream_client = match build_protocol_stream_http_client(proxy_url, 180) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let mut resp = match stream_client
    .post(chat_url)
    .headers(json_headers(cookie_header, "text/event-stream"))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("发送小豆消息失败: {e}")),
  };

  let status = resp.status().as_u16();
  if matches!(status, 400 | 401 | 403 | 404 | 422 | 429) {
    if let Some(checkpoint) = checkpoint {
      if let Err(error) = checkpoint(false).await {
        return ProtocolOutcome::FallbackWebView(error);
      }
    }
  }
  if status == 401 || status == 403 {
    return ProtocolOutcome::NeedsAuth(format!("小豆登录已过期 (HTTP {status})"));
  }
  if status >= 400 {
    let err_body = resp.text().await.unwrap_or_default();
    if err_body.contains("710012001") {
      return ProtocolOutcome::NeedsAuth("小豆登录态已失效 (710012001)".to_string());
    }
    return ProtocolOutcome::FallbackWebView(format!(
      "小豆对话请求异常 (HTTP {status}): {}",
      err_body.chars().take(180).collect::<String>()
    ));
  }

  let mut acc = XiaodouSseAccumulator::new();
  let mut line_buf = Vec::<u8>::new();
  let mut cur_event = String::new();
  let mut cur_data_lines = Vec::<String>::new();

  let flush_frame = |ev: &mut String,
                     data_lines: &mut Vec<String>,
                     acc: &mut XiaodouSseAccumulator,
                     tx: &Option<tokio::sync::mpsc::UnboundedSender<String>>| {
    if data_lines.is_empty() && ev.is_empty() {
      return;
    }
    let data = data_lines.join("\n");
    let changed = acc.push_event(ev, &data);
    if changed {
      if let Some(sender) = tx {
        let cur = acc.combined_text();
        if !cur.is_empty() {
          let _ = sender.send(cur);
        }
      }
    }
    ev.clear();
    data_lines.clear();
  };

  // SSE_REPLY_END 只结束第一条气泡，第二条的帧可能随后才到：finished 后
  // 不立即断流，带超时继续 drain（静默 1.2s 或总计 6s 上限），
  // 后续帧照常进 accumulator。错误结束则立即停。
  let mut finished_at: Option<Instant> = None;
  let mut last_growth_at: Option<Instant> = None;
  let mut last_growth_sig: (usize, usize) = (0, 0);
  // 流是否干净结束（收到终帧/正常 EOF）：异常断流时回复可能
  // 还在生成，回拉确认要更耐心，见下方 pullback 节奏。
  let mut stream_clean_finish = false;
  let mut line_overflow = false;
  loop {
    let chunk_res = if let Some(fin) = finished_at {
      let silence_deadline =
        last_growth_at.unwrap_or(fin) + Duration::from_millis(1200);
      let total_deadline = fin + Duration::from_secs(6);
      let wait = silence_deadline
        .min(total_deadline)
        .saturating_duration_since(Instant::now());
      if wait.is_zero() {
        break;
      }
      match tokio::time::timeout(wait, resp.chunk()).await {
        Ok(r) => r,
        Err(_) => break,
      }
    } else {
      resp.chunk().await
    };
    match chunk_res {
      Ok(Some(bytes)) => {
        // 按行切片拼接（不逐字节）：累计快照帧随长回复变大，
        // 逐字节循环 + 每 chunk 全文 combined 是长消息卡顿源。
        let mut rest: &[u8] = &bytes;
        loop {
          match rest.iter().position(|&b| b == b'\n') {
            Some(nl) => {
              if !line_overflow {
                line_buf.extend_from_slice(&rest[..nl]);
              }
              rest = &rest[nl + 1..];
              if line_buf.last() == Some(&b'\r') {
                line_buf.pop();
              }
              let line = String::from_utf8_lossy(&line_buf).to_string();
              line_buf.clear();
              line_overflow = false;
              // 首行 BOM / 行首空格不许让第一帧（常是首字 delta）
              // 因 strip_prefix 失败整帧丢失。
              let line = line.trim_start_matches('\u{feff}').trim_start_matches(' ');
              if line.is_empty() {
                flush_frame(&mut cur_event, &mut cur_data_lines, &mut acc, &progress_tx);
              } else if let Some(rest) = line.strip_prefix("event:") {
                cur_event = rest.trim().to_string();
              } else if let Some(rest) = line.strip_prefix("data:") {
                cur_data_lines.push(rest.trim_start().to_string());
              }
              if rest.is_empty() {
                break;
              }
            }
            None => {
              // 单行上限 64MiB（累计快照整段 JSON 随回复增长，
              // 旧 4MiB 上限到顶直接 clear 缓冲，行尾残片被当
              // 新行解析、整帧丢失）：超限后整行丢弃到换行止，
              // 不污染后续帧。
              if line_buf.len() + rest.len() <= 64 * 1024 * 1024 {
                if !line_overflow {
                  line_buf.extend_from_slice(rest);
                }
              } else {
                line_overflow = true;
                line_buf.clear();
              }
              break;
            }
          }
        }
        let sig = (acc.combined_text().len(), acc.media.len());
        if sig != last_growth_sig {
          last_growth_sig = sig;
          if finished_at.is_some() {
            last_growth_at = Some(Instant::now());
          }
        }
        if acc.finished && finished_at.is_none() {
          if acc.error_msg.is_some() {
            break;
          }
          finished_at = Some(Instant::now());
          last_growth_at = finished_at;
        }
      }
      Ok(None) => {
        stream_clean_finish = acc.error_msg.is_none();
        break;
      }
      Err(e) => {
        // 读流失败不早期返回：历史里可能已有回复，继续走回拉兜底。
        eprintln!("[xiaodou] stream read error (fallthrough to pullback): {e}");
        break;
      }
    }
  }
  if acc.finished && acc.error_msg.is_none() {
    stream_clean_finish = true;
  }
  if !line_buf.is_empty() {
    let line = String::from_utf8_lossy(&line_buf).to_string();
    let line = line.trim_start_matches('\u{feff}').trim_start_matches(' ');
    if let Some(rest) = line.strip_prefix("data:") {
      cur_data_lines.push(rest.trim_start().to_string());
    }
  }
  flush_frame(&mut cur_event, &mut cur_data_lines, &mut acc, &progress_tx);

  if let Some(code) = acc.error_code {
    if code == 710012001 || code == 710012002 {
      return ProtocolOutcome::NeedsAuth(format!("小豆登录态已失效 ({code})"));
    }
  }
  // 错误帧且流式为空也不早期返回：站点偶发 gateway-error 时历史里
  // 可能已有回复，先回拉，回拉也空才报这个错误。
  let stream_error = acc.error_msg.clone().filter(|_| acc.combined_text().is_empty());
  if let Some(ref err_msg) = stream_error {
    eprintln!("[xiaodou] stream error (fallthrough to pullback): {err_msg}");
  }

  let mut final_text = acc.combined_text();
  let mut collected_media = acc.media;
  let mut pulled_section_id: Option<String> = None;
  // 流结束后无条件回拉最近会话补齐多气泡：不看 prompt/回复关键词猜
  // 有没有第二条。连续两轮回拉无增长、且至少等够约 2.5s 才停；
  // 有增长就重置稳定计数继续确认；总上限 12s（空回复 20s 后走 watcher 兜底）。
  {
    // 媒体创作等待（上游 v0.9.13 适配）：流中见过创作占位
    // 或短文本提示正在生成、但媒体还没到时，回拉不能停在
    // 文本稳定——图片等约 24s、视频约 60s，媒体到即停。
    // 视频判定只认探测位，不靠正文出现「视频」二字（讨论
    // 视频的普通回复不该被拖等 60s）。
    let text_hints_media = collected_media.is_empty()
      && final_text.chars().count() <= 160
      && (final_text.contains("正在生成")
        || final_text.contains("绘制中")
        || final_text.contains("生成中"));
    let needs_media_poll = collected_media.is_empty()
      && stream_error.is_none()
      && (acc.saw_media_creation || text_hints_media);
    let media_wait_cap = if acc.saw_video_creation {
      Duration::from_secs(60)
    } else {
      Duration::from_secs(24)
    };
    let pull_started = Instant::now();
    let mut stable_rounds: u32 = 0;
    loop {
      let mut grew = false;
      match pull_recent_conv(&client, cookie_header, 100).await {
        ProtocolOutcome::Ok(snap) => {
          let pull_conv = acc.conversation_id.as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(target_conv_id.as_str());
          if pulled_section_id.is_none() && !pull_conv.is_empty() {
            pulled_section_id = section_id_for_conversation(&snap.messages, pull_conv);
          }
          if let Some((found_txt, found_media)) = find_assistant_replies_in_recent(
            &snap.messages,
            acc.question_id.as_deref(),
            started_sec,
            (!pull_conv.is_empty()).then_some(pull_conv),
          ) {
            let merged = merge_reply_texts(&final_text, &found_txt);
            grew = merged != final_text;
            if grew {
              final_text = merged;
              if let Some(sender) = &progress_tx {
                let _ = sender.send(final_text.clone());
              }
            }
            for item in found_media {
              if !collected_media.iter().any(|m| m.url == item.url) {
                collected_media.push(item);
                grew = true;
              }
            }
          }
        }
        ProtocolOutcome::NeedsAuth(_) => break,
        _ => {}
      }
      if needs_media_poll && !collected_media.is_empty() {
        break;
      }
      if grew {
        stable_rounds = 0;
      } else {
        stable_rounds = stable_rounds.saturating_add(1);
      }
      let elapsed = pull_started.elapsed();
      // 异常断流（没收到终帧）时回复可能还在生成：回拉到的
      // 只是生成中途的截断版，两轮稳定就定稿会把尾部丢掉，
      // 故确认窗口拉长；干净结束保持原节奏不拖慢。
      let base_cap = if final_text.is_empty() {
        Duration::from_secs(20)
      } else if stream_clean_finish {
        Duration::from_secs(12)
      } else {
        Duration::from_secs(45)
      };
      let cap = if needs_media_poll && collected_media.is_empty() {
        base_cap.max(media_wait_cap)
      } else {
        base_cap
      };
      if elapsed >= cap {
        break;
      }
      let (need_stable, need_elapsed) = if stream_clean_finish {
        (2, Duration::from_millis(2500))
      } else {
        (4, Duration::from_secs(10))
      };
      if stable_rounds >= need_stable
        && elapsed >= need_elapsed
        && !final_text.is_empty()
        && !(needs_media_poll && collected_media.is_empty())
      {
        break;
      }
      tokio::time::sleep(Duration::from_millis(900)).await;
    }
    eprintln!(
      "[xiaodou] pullback stable_rounds={} elapsed_ms={} text_len={} media={}",
      stable_rounds,
      pull_started.elapsed().as_millis(),
      final_text.len(),
      collected_media.len()
    );
  }

  for item in extract_markdown_media(&final_text) {
    if !collected_media.iter().any(|m| m.url == item.url) {
      collected_media.push(item);
    }
  }

  if final_text.is_empty() && collected_media.is_empty() {
    if let Some(err_msg) = stream_error {
      return ProtocolOutcome::FallbackWebView(format!(
        "{err_msg}。点「同步回复」可不重发直接拉取原对话。"
      ));
    }
    return ProtocolOutcome::FallbackWebView(
      "小豆这轮没有返回可显示的回复（可能还在生成，或被站点拦截）。点「同步回复」可不重发直接拉取原对话；点「前往查看」可到群聊专属对话确认。".to_string(),
    );
  }

  let final_conv_id = acc
    .conversation_id
    .filter(|s| !s.is_empty())
    .unwrap_or(target_conv_id);
  let final_section_id = acc.section_id.clone()
    .or(pulled_section_id)
    .or_else(|| (!target_section_id.is_empty()).then(|| target_section_id.clone()));
  let thread_url = if final_conv_id.is_empty() {
    None
  } else {
    Some(format_xiaodou_thread_url(&final_conv_id, final_section_id.as_deref()))
  };

  ProtocolOutcome::Ok(ProtocolReply {
    text: final_text,
    media: collected_media,
    thread_url,
  })
}


/// 群聊 follow-up / 同步回拉：limit=100、按绑定 conversation 过滤，
/// 返回 started_sec 之后的全部助手气泡。不发送、不触发远程回复。
pub async fn fetch_group_history_bubbles(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  bound_thread_url: Option<&str>,
  started_sec: i64,
) -> ProtocolOutcome<Vec<(Option<String>, String)>> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth("缺少小豆（豆包）登录 Cookie".to_string());
  }
  let Some((conv_id, _section)) = bound_thread_url.and_then(parse_xiaodou_thread_url) else {
    return ProtocolOutcome::FallbackWebView(
      "尚未绑定小豆群聊专属对话，无法同步；请先在群里发一条消息建立绑定".to_string(),
    );
  };
  let client = match build_protocol_http_client(proxy_url, 30) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  // limit=100：recent_conv 是全局最近链，30 条很容易被其他会话
  // （单聊/豆包 App 活动）挤掉群气泡，同步就拉不回。
  match pull_recent_conv(&client, cookie_header, 100).await {
    ProtocolOutcome::Ok(snap) => {
      let bubbles = extract_recent_bubbles(&snap.messages, None, started_sec, Some(&conv_id));
      eprintln!(
        "[xiaodou] sync pull messages={} bubbles={} conv={} since={}",
        snap.messages.len(),
        bubbles.len(),
        conv_id,
        started_sec
      );
      ProtocolOutcome::Ok(bubbles)
    }
    other => match other {
      ProtocolOutcome::NeedsAuth(m) => ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => ProtocolOutcome::FallbackWebView(m),
      _ => ProtocolOutcome::FallbackWebView("同步小豆群聊历史失败，请稍后点「同步回复」重试".to_string()),
    },
  }
}


/// 单聊历史回拉：主动推送/豆包官方端产生的回复落在最近会话链里，
/// 本地单聊记录没有。拉最近 100 条，排除群聊专属 conversation
/// （防群消息串进单聊），其余 assistant 气泡按时间窗返回，
/// 去重/判新由通用核 `reply_capture::direct_sync_plan` 做。
pub async fn fetch_direct_history_bubbles(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  exclude_conversation_ids: &[String],
  since_sec: i64,
) -> ProtocolOutcome<Vec<(Option<String>, String, u64)>> {
  if extract_xiaodou_session(cookie_header).is_none() {
    return ProtocolOutcome::NeedsAuth("缺少小豆（豆包）登录 Cookie".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 30) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  match pull_recent_conv(&client, cookie_header, 100).await {
    ProtocolOutcome::Ok(snap) => {
      let kept: Vec<Value> = snap
        .messages
        .into_iter()
        .filter(|raw| {
          let msg = normalize_recent_message(raw);
          match msg_str_field(&msg, &["conversation_id"]) {
            Some(cid) => !exclude_conversation_ids.iter().any(|x| x == &cid),
            None => true,
          }
        })
        .collect();
      let bubbles = extract_recent_bubbles_timed(&kept, None, since_sec, None);
      eprintln!(
        "[xiaodou] direct sync pull kept={} bubbles={} since={}",
        kept.len(),
        bubbles.len(),
        since_sec
      );
      ProtocolOutcome::Ok(bubbles)
    }
    ProtocolOutcome::NeedsAuth(m) => ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => ProtocolOutcome::FallbackWebView(m),
    _ => ProtocolOutcome::FallbackWebView("同步小豆单聊历史失败".to_string()),
  }
}

#[derive(Debug, Clone)]
pub struct XiaodouQrSession {
  pub token: String,
  pub qr_data_url: String,
  pub expire_time: i64,
}

#[derive(Debug, Clone)]
pub enum XiaodouQrPollOutcome {
  New,
  Scanned,
  Confirmed { cookies: Vec<ImportedCookieSpec> },
  Expired,
  Refused,
  Error(String),
}

fn normalize_qr_data_url(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.starts_with("data:image/") {
    trimmed.to_string()
  } else {
    format!("data:image/png;base64,{trimmed}")
  }
}

fn build_qr_http_client(proxy_url: Option<&url::Url>) -> Result<reqwest::Client, String> {
  let mut builder = new_reqwest_client_builder()
    .connect_timeout(Duration::from_secs(10))
    .timeout(Duration::from_secs(15))
    .redirect(reqwest::redirect::Policy::none());
  if let Some(upstream) = proxy_url {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream)?;
    let proxy = reqwest::Proxy::all(effective.as_str())
      .map_err(|e| format!("构造扫码代理失败: {e}"))?;
    builder = builder.proxy(proxy);
  }
  builder
    .build()
    .map_err(|e| format!("初始化扫码客户端失败: {e}"))
}

fn is_allowed_passport_host(host: &str) -> bool {
  let h = host.to_ascii_lowercase();
  h == "doubao.com"
    || h.ends_with(".doubao.com")
    || h == "bytedance.com"
    || h.ends_with(".bytedance.com")
    || h == "snssdk.com"
    || h.ends_with(".snssdk.com")
}

pub fn parse_set_cookie_header(raw: &str, default_domain: &str) -> Option<ImportedCookieSpec> {
  let mut parts = raw.split(';');
  let first = parts.next()?.trim();
  let (name_raw, val_raw) = first.split_once('=')?;
  let name = name_raw.trim().to_string();
  let value = val_raw.trim().to_string();
  if name.is_empty() {
    return None;
  }

  let mut domain = default_domain.trim().to_ascii_lowercase();
  let mut path = "/".to_string();
  let mut secure = false;
  let mut http_only = false;
  let mut same_site = None;
  let mut max_age_secs = None;
  let mut deleted = false;

  for attr in parts {
    let a = attr.trim();
    if a.is_empty() {
      continue;
    }
    if let Some((k, v)) = a.split_once('=') {
      let key = k.trim().to_ascii_lowercase();
      let val = v.trim();
      match key.as_str() {
        "domain" => {
          let clean = val.trim_start_matches('.').to_ascii_lowercase();
          if !clean.is_empty() {
            domain = if val.starts_with('.') {
              format!(".{clean}")
            } else {
              clean
            };
          }
        }
        "path" => {
          if !val.is_empty() {
            path = val.to_string();
          }
        }
        "max-age" => {
          if let Ok(n) = val.parse::<i64>() {
            if n <= 0 {
              deleted = true;
            } else {
              max_age_secs = Some(n);
            }
          }
        }
        "samesite" => {
          let low = val.to_ascii_lowercase();
          same_site = match low.as_str() {
            "lax" => Some("lax".to_string()),
            "strict" => Some("strict".to_string()),
            "none" => Some("none".to_string()),
            _ => None,
          };
        }
        _ => {}
      }
    } else {
      match a.to_ascii_lowercase().as_str() {
        "secure" => secure = true,
        "httponly" => http_only = true,
        _ => {}
      }
    }
  }

  let bare_domain = domain.trim_start_matches('.');
  if deleted || (value.is_empty() && max_age_secs.is_none()) || !is_allowed_passport_host(bare_domain) {
    return None;
  }

  Some(ImportedCookieSpec {
    name,
    value,
    domain,
    path,
    secure,
    http_only,
    same_site,
    max_age_secs,
  })
}

fn collect_set_cookies(headers: &HeaderMap, default_host: &str, out: &mut BTreeMap<(String, String), ImportedCookieSpec>) {
  for val in headers.get_all(SET_COOKIE) {
    if let Ok(raw) = val.to_str() {
      if let Some(spec) = parse_set_cookie_header(raw, default_host) {
        let key = (spec.name.clone(), spec.domain.clone());
        out.insert(key, spec);
      }
    }
  }
}

// Adapted from upstream ldjx7 v0.9.0 (e57c2b0): login cookies often land on
// subdomains (api-normal/accounts.doubao.com) only, so the www.doubao.com
// web session and protocol reads miss them. Mirror missing names to the
// root domain without overwriting an existing root cookie.
pub fn collect_missing_xiaodou_root_cookies(cookies: &[ImportedCookieSpec]) -> Vec<ImportedCookieSpec> {
  use std::collections::HashSet;

  let mut existing_root_names: HashSet<String> = HashSet::new();
  for c in cookies {
    let name = c.name.trim();
    if name.is_empty() {
      continue;
    }
    let dom = c.domain.trim().to_ascii_lowercase();
    if dom == ".doubao.com" || dom == "doubao.com" || dom == "www.doubao.com" {
      existing_root_names.insert(name.to_ascii_lowercase());
    }
  }

  let mut added_names: HashSet<String> = HashSet::new();
  let mut out: Vec<ImportedCookieSpec> = Vec::new();
  for c in cookies {
    let name = c.name.trim();
    if name.is_empty() || c.value.is_empty() {
      continue;
    }
    let bare = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
    if bare != "doubao.com" && !bare.ends_with(".doubao.com") {
      continue;
    }
    let key = name.to_ascii_lowercase();
    if existing_root_names.contains(&key) || !added_names.insert(key) {
      continue;
    }
    let mut cloned = c.clone();
    cloned.domain = ".doubao.com".to_string();
    cloned.path = "/".to_string();
    out.push(cloned);
  }
  out
}

pub fn normalize_xiaodou_web_cookies(mut cookies: Vec<ImportedCookieSpec>) -> Vec<ImportedCookieSpec> {
  let extra = collect_missing_xiaodou_root_cookies(&cookies);
  cookies.extend(extra);
  cookies
}

fn cookie_map_to_header(map: &BTreeMap<(String, String), ImportedCookieSpec>) -> String {
  let mut by_name = BTreeMap::<String, String>::new();
  for spec in map.values() {
    by_name.insert(spec.name.clone(), spec.value.clone());
  }
  by_name
    .into_iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("; ")
}

fn map_qr_status(status_val: &Value) -> &'static str {
  if let Some(s) = status_val.as_str() {
    match s.trim().to_ascii_lowercase().as_str() {
      "new" | "1" => "new",
      "scanned" | "2" => "scanned",
      "confirmed" | "3" => "confirmed",
      "refused" | "cancel" | "4" => "refused",
      "expired" | "5" => "expired",
      _ => "unknown",
    }
  } else if let Some(n) = status_val.as_i64() {
    match n {
      1 => "new",
      2 => "scanned",
      3 => "confirmed",
      4 => "refused",
      5 => "expired",
      _ => "unknown",
    }
  } else {
    "unknown"
  }
}

pub async fn create_qr_login(proxy_url: Option<&url::Url>) -> Result<XiaodouQrSession, String> {
  let client = build_qr_http_client(proxy_url)?;
  let endpoints = [
    (
      format!("{XIAODOU_API_ORIGIN}/passport/mobile/get_qrcode/?aid={XIAODOU_AID}&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com"),
      XIAODOU_UA,
    ),
    (
      format!("{XIAODOU_WEB_ORIGIN}/passport/web/get_qrcode/?aid=497858&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com&account_sdk_source=web"),
      CHROME_UA,
    ),
  ];

  let mut last_err = String::new();
  for (url, ua) in endpoints {
    let resp = match client
      .get(&url)
      .header(USER_AGENT, ua)
      .header(ACCEPT, "application/json")
      .header("Referer", "https://www.doubao.com/")
      .send()
      .await
    {
      Ok(r) => r,
      Err(e) => {
        last_err = format!("请求小豆二维码失败: {e}");
        continue;
      }
    };
    let Ok(val) = resp.json::<Value>().await else {
      last_err = "解析小豆二维码响应失败".to_string();
      continue;
    };
    let data = val.get("data").unwrap_or(&Value::Null);
    let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
    let token = data
      .get("token")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .unwrap_or("")
      .to_string();
    let qrcode = data
      .get("qrcode")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .unwrap_or("");
    let expire_time = data.get("expire_time").and_then(|v| v.as_i64()).unwrap_or(0);
    if err_code == 0 && !token.is_empty() && !qrcode.is_empty() {
      return Ok(XiaodouQrSession {
        token,
        qr_data_url: normalize_qr_data_url(qrcode),
        expire_time,
      });
    }
    let desc = data
      .get("description")
      .and_then(|v| v.as_str())
      .unwrap_or("获取二维码失败");
    last_err = format!("{desc} ({err_code})");
  }
  Err(if last_err.is_empty() {
    "获取小豆登录二维码失败".to_string()
  } else {
    last_err
  })
}

async fn follow_passport_redirects(
  client: &reqwest::Client,
  initial_url: Option<&str>,
  cookie_map: &mut BTreeMap<(String, String), ImportedCookieSpec>,
) {
  let mut next_url_opt = initial_url
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string);
  for _ in 0..6 {
    let Some(ref raw_next) = next_url_opt else {
      break;
    };
    let Ok(parsed_next) = url::Url::parse(raw_next) else {
      break;
    };
    if parsed_next.scheme() != "https" {
      break;
    }
    let host = parsed_next.host_str().unwrap_or("");
    if !is_allowed_passport_host(host) {
      break;
    }
    let cookie_hdr = cookie_map_to_header(cookie_map);
    let mut req = client
      .get(parsed_next.clone())
      .header(USER_AGENT, CHROME_UA)
      .header("Referer", "https://www.doubao.com/");
    if !cookie_hdr.is_empty() {
      req = req.header(COOKIE, cookie_hdr);
    }
    let Ok(hop_resp) = req.send().await else {
      break;
    };
    collect_set_cookies(hop_resp.headers(), host, cookie_map);
    if hop_resp.status().is_redirection() {
      next_url_opt = hop_resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|loc| parsed_next.join(loc).ok())
        .map(|u| u.to_string());
    } else {
      break;
    }
  }
}

pub async fn poll_qr_login(proxy_url: Option<&url::Url>, token: &str) -> XiaodouQrPollOutcome {
  let clean_tok = token.trim();
  if clean_tok.is_empty() {
    return XiaodouQrPollOutcome::Expired;
  }
  let client = match build_qr_http_client(proxy_url) {
    Ok(c) => c,
    Err(e) => return XiaodouQrPollOutcome::Error(e),
  };

  let encoded_tok: String = url::form_urlencoded::byte_serialize(clean_tok.as_bytes()).collect();
  let check_url = format!(
    "{XIAODOU_WEB_ORIGIN}/passport/web/check_qrconnect/?aid=497858&token={encoded_tok}&service=https%3A%2F%2Fwww.doubao.com&next=https%3A%2F%2Fwww.doubao.com&account_sdk_source=web"
  );
  let resp = match client
    .get(&check_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json")
    .header("Referer", "https://www.doubao.com/")
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => return XiaodouQrPollOutcome::Error(format!("轮询扫码状态失败: {e}")),
  };

  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let val: Value = match resp.json().await {
    Ok(v) => v,
    Err(e) => return XiaodouQrPollOutcome::Error(format!("解析扫码状态失败: {e}")),
  };
  let data = val.get("data").unwrap_or(&Value::Null);
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0);
  if err_code != 0 {
    let desc = data
      .get("description")
      .and_then(|v| v.as_str())
      .unwrap_or("扫码验证失败");
    return XiaodouQrPollOutcome::Error(format!("{desc} ({err_code})"));
  }

  let status = map_qr_status(data.get("status").unwrap_or(&Value::Null));
  match status {
    "new" => XiaodouQrPollOutcome::New,
    "scanned" => XiaodouQrPollOutcome::Scanned,
    "expired" => XiaodouQrPollOutcome::Expired,
    "refused" => XiaodouQrPollOutcome::Refused,
    "confirmed" => {
      let redir = data.get("redirect_url").and_then(|v| v.as_str());
      follow_passport_redirects(&client, redir, &mut cookie_map).await;
      let cookies = normalize_xiaodou_web_cookies(cookie_map.into_values().collect());
      XiaodouQrPollOutcome::Confirmed { cookies }
    }
    _ => XiaodouQrPollOutcome::New,
  }
}

#[derive(Debug, Clone)]
pub struct XiaodouSmsSendResult {
  pub retry_after_secs: u64,
  pub session_cookies: Vec<ImportedCookieSpec>,
}

#[derive(Debug, Clone)]
pub struct XiaodouSmsLoginResult {
  pub cookies: Vec<ImportedCookieSpec>,
}

pub fn xor_mix_encode(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len() * 2);
  for &b in raw.as_bytes() {
    out.push_str(&format!("{:02x}", b ^ 0x05));
  }
  out
}

fn base_passport_web_query() -> BTreeMap<&'static str, String> {
  BTreeMap::from([
    ("account_app_language", "zh-CN".to_string()),
    ("account_sdk_source", "web".to_string()),
    ("aid", "497858".to_string()),
    ("is_from_ttaccountsdk", "1".to_string()),
    ("language", "zh".to_string()),
    ("passport_jssdk_type", "lite".to_string()),
    ("passport_jssdk_version", "5.1.4".to_string()),
  ])
}

fn compute_passport_sign_qs(
  query_params: &BTreeMap<&str, String>,
  body_params: &BTreeMap<&str, String>,
) -> (String, String) {
  let q_keys: Vec<&str> = query_params.keys().copied().take(10).collect();
  let n = q_keys
    .iter()
    .filter_map(|k| query_params.get(k).map(|v| format!("{k}={v}")))
    .collect::<Vec<_>>()
    .join("&");
  let o = body_params
    .iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("&");
  let raw = format!("{n}&{o}&app_key={XIAODOU_PASSPORT_APP_KEY}");
  let digest = Sha256::digest(raw.as_bytes());
  let mut sign = String::with_capacity(64);
  for byte in digest {
    sign.push_str(&format!("{byte:02x}"));
  }
  let qs = xor_mix_encode(&q_keys.join(","));
  (sign, qs)
}

fn encode_form_map(params: &BTreeMap<&str, String>) -> String {
  let mut ser = url::form_urlencoded::Serializer::new(String::new());
  for (k, v) in params {
    ser.append_pair(k, v);
  }
  ser.finish()
}

fn extract_passport_csrf_token(
  cookie_map: &BTreeMap<(String, String), ImportedCookieSpec>,
) -> Option<String> {
  for key_name in ["passport_csrf_token", "passport_csrf_token_default"] {
    if let Some(val) = cookie_map
      .values()
      .find(|c| c.name.eq_ignore_ascii_case(key_name) && !c.value.trim().is_empty())
      .map(|c| c.value.trim().to_string())
    {
      return Some(val);
    }
  }
  None
}

async fn bootstrap_passport_csrf(
  client: &reqwest::Client,
  cookie_map: &mut BTreeMap<(String, String), ImportedCookieSpec>,
) -> Option<String> {
  if let Some(tok) = extract_passport_csrf_token(cookie_map) {
    return Some(tok);
  }
  let csrf_url =
    format!("{XIAODOU_ACCOUNTS_ORIGIN}/passport/safe/csrf_token/?aid=497858&account_sdk_source=web");
  if let Ok(resp) = client
    .get(&csrf_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"))
    .send()
    .await
  {
    collect_set_cookies(resp.headers(), ".doubao.com", cookie_map);
    if let Ok(val) = resp.json::<Value>().await {
      if let Some(tok) = val
        .get("data")
        .and_then(|d| d.get("passport_csrf_token"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        return Some(tok.to_string());
      }
    }
  }
  if let Some(tok) = extract_passport_csrf_token(cookie_map) {
    return Some(tok);
  }
  let bootstrap_url =
    format!("{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/get_qrcode/?aid=497858&account_sdk_source=web");
  if let Ok(resp) = client
    .get(&bootstrap_url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"))
    .send()
    .await
  {
    collect_set_cookies(resp.headers(), ".doubao.com", cookie_map);
  }
  extract_passport_csrf_token(cookie_map)
}

pub fn normalize_sms_mobile(raw: &str) -> Result<String, String> {
  let cleaned: String = raw
    .trim()
    .chars()
    .filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '\t'))
    .collect();
  if let Some(rest) = cleaned.strip_prefix('+') {
    if !(6..=18).contains(&rest.len()) || !rest.bytes().all(|b| b.is_ascii_digit()) {
      return Err("请输入有效的手机号（11 位大陆手机号或带 +区号）".to_string());
    }
    if let Some(cn) = rest.strip_prefix("86") {
      if cn.len() == 11 {
        return Ok(format!("+86 {cn}"));
      }
    }
    return Ok(format!("+{rest}"));
  }
  if cleaned.len() == 11 && cleaned.starts_with('1') && cleaned.bytes().all(|b| b.is_ascii_digit()) {
    return Ok(format!("+86 {cleaned}"));
  }
  Err("请输入有效的手机号（11 位大陆手机号或带 +区号）".to_string())
}

fn format_passport_sms_error(data: &Value, raw_text: &str, fallback: &str) -> String {
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
  let captcha = data
    .get("captcha")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("");
  if matches!(err_code, 1104 | 1105 | 1402 | 4037 | 4038)
    || !captcha.is_empty()
    || raw_text.contains("verify_decision")
  {
    return "触发了豆包安全校验（风控/图形滑块验证），请切换到「扫码登录」或「Cookie 导入」完成登录"
      .to_string();
  }
  if err_code == 2156 {
    return "豆包短信登录触发零信任安全环境校验 (2156)，请使用「手机号 + 验证码登录」官方安全窗口完成登录"
      .to_string();
  }
  if err_code == 2191 {
    return "当前账号需通过「扫码登录」完成安全验证，请切换到扫码或 Cookie 导入".to_string();
  }
  if err_code == 1454 {
    return "该手机号关联了多个豆包/子账号，暂不支持直接短信选号，请使用「扫码登录」或「Cookie 导入」"
      .to_string();
  }
  let desc = data
    .get("description")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(fallback);
  if err_code >= 0 {
    format!("{desc} ({err_code})")
  } else {
    desc.to_string()
  }
}

pub async fn send_sms_code(
  proxy_url: Option<&url::Url>,
  raw_mobile: &str,
) -> Result<XiaodouSmsSendResult, String> {
  let mobile = normalize_sms_mobile(raw_mobile)?;
  let client = build_qr_http_client(proxy_url)?;
  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  let csrf_token = bootstrap_passport_csrf(&client, &mut cookie_map).await;

  let mut body_params = BTreeMap::new();
  body_params.insert("fixed_mix_mode", "1".to_string());
  body_params.insert("is6Digits", "1".to_string());
  body_params.insert("mix_mode", "1".to_string());
  body_params.insert("mobile", xor_mix_encode(&mobile));
  body_params.insert("type", xor_mix_encode("24"));

  let mut query_params = base_passport_web_query();
  let (sign, qs) = compute_passport_sign_qs(&query_params, &body_params);
  query_params.insert("qs", qs);
  query_params.insert("sign", sign);

  let url = format!(
    "{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/send_code/?{}",
    encode_form_map(&query_params)
  );
  let body = encode_form_map(&body_params);

  let mut req = client
    .post(&url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
    .header("Origin", XIAODOU_ACCOUNTS_ORIGIN)
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"));
  let pre_hdr = cookie_map_to_header(&cookie_map);
  if !pre_hdr.is_empty() {
    req = req.header(COOKIE, pre_hdr);
  }
  if let Some(ref csrf) = csrf_token {
    req = req.header("x-tt-passport-csrf-token", csrf);
  }

  let resp = req
    .body(body)
    .send()
    .await
    .map_err(|e| format!("发送验证码请求失败: {e}"))?;

  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let raw_text = resp
    .text()
    .await
    .map_err(|e| format!("读取验证码响应失败: {e}"))?;
  let val: Value =
    serde_json::from_str(&raw_text).map_err(|e| format!("解析验证码响应失败: {e}"))?;
  let data = val.get("data").unwrap_or(&Value::Null);
  let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("");
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);
  if msg.eq_ignore_ascii_case("success") || err_code == 0 {
    let retry_after_secs = data
      .get("retry_time")
      .and_then(|v| v.as_u64())
      .unwrap_or(60)
      .clamp(30, 180);
    return Ok(XiaodouSmsSendResult {
      retry_after_secs,
      session_cookies: cookie_map.into_values().collect(),
    });
  }
  Err(format_passport_sms_error(data, &raw_text, "发送验证码失败"))
}

pub async fn verify_sms_login(
  proxy_url: Option<&url::Url>,
  raw_mobile: &str,
  raw_code: &str,
  pre_cookies: &[ImportedCookieSpec],
) -> Result<XiaodouSmsLoginResult, String> {
  let mobile = normalize_sms_mobile(raw_mobile)?;
  let code: String = raw_code.trim().chars().filter(|c| !c.is_whitespace()).collect();
  if !(4..=8).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
    return Err("请输入 4-8 位短信验证码".to_string());
  }

  let client = build_qr_http_client(proxy_url)?;
  let mut cookie_map = BTreeMap::<(String, String), ImportedCookieSpec>::new();
  for spec in pre_cookies {
    cookie_map.insert((spec.name.clone(), spec.domain.clone()), spec.clone());
  }
  let csrf_token = bootstrap_passport_csrf(&client, &mut cookie_map).await;

  let mut body_params = BTreeMap::new();
  body_params.insert("code", xor_mix_encode(&code));
  body_params.insert("fixed_mix_mode", "1".to_string());
  body_params.insert("login_only", "false".to_string());
  body_params.insert("mix_mode", "1".to_string());
  body_params.insert("mobile", xor_mix_encode(&mobile));

  let mut query_params = base_passport_web_query();
  let (sign, qs) = compute_passport_sign_qs(&query_params, &body_params);
  query_params.insert("qs", qs);
  query_params.insert("sign", sign);

  let url = format!(
    "{XIAODOU_ACCOUNTS_ORIGIN}/passport/web/sms_login/?{}",
    encode_form_map(&query_params)
  );
  let body = encode_form_map(&body_params);

  let mut req = client
    .post(&url)
    .header(USER_AGENT, CHROME_UA)
    .header(ACCEPT, "application/json, text/javascript")
    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
    .header("Origin", XIAODOU_ACCOUNTS_ORIGIN)
    .header("Referer", format!("{XIAODOU_ACCOUNTS_ORIGIN}/"));
  let pre_hdr = cookie_map_to_header(&cookie_map);
  if !pre_hdr.is_empty() {
    req = req.header(COOKIE, pre_hdr);
  }
  if let Some(ref csrf) = csrf_token {
    req = req.header("x-tt-passport-csrf-token", csrf);
  }

  let resp = req
    .body(body)
    .send()
    .await
    .map_err(|e| format!("验证码登录请求失败: {e}"))?;

  collect_set_cookies(resp.headers(), ".doubao.com", &mut cookie_map);

  let raw_text = resp
    .text()
    .await
    .map_err(|e| format!("读取短信登录响应失败: {e}"))?;
  let val: Value =
    serde_json::from_str(&raw_text).map_err(|e| format!("解析短信登录响应失败: {e}"))?;
  let data = val.get("data").unwrap_or(&Value::Null);
  let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("");
  let err_code = data.get("error_code").and_then(|v| v.as_i64()).unwrap_or(-1);

  if !(msg.eq_ignore_ascii_case("success") || err_code == 0) {
    return Err(format_passport_sms_error(data, &raw_text, "短信验证码登录失败"));
  }

  let redir = data.get("redirect_url").and_then(|v| v.as_str());
  follow_passport_redirects(&client, redir, &mut cookie_map).await;

  let hdr = cookie_map_to_header(&cookie_map);
  if extract_xiaodou_session(&hdr).is_none() {
    return Err("短信验证通过，但未获取到小豆会话 Cookie，请尝试扫码或 Cookie 导入".to_string());
  }

  Ok(XiaodouSmsLoginResult {
    cookies: normalize_xiaodou_web_cookies(cookie_map.into_values().collect()),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn extract_session_picks_valid_cookie() {
    assert_eq!(
      extract_xiaodou_session("ttwid=abc; sessionid=sess_123; sid_tt=sid_456"),
      Some("sess_123".to_string())
    );
    assert_eq!(
      extract_xiaodou_session("ttwid=abc; sid_tt=sid_456"),
      Some("sid_456".to_string())
    );
    assert_eq!(extract_xiaodou_session("ttwid=abc; foo=bar"), None);
  }

  #[test]
  fn parse_quota_summary_handles_blance_and_incentive() {
    let sample = json!({
      "code": 0,
      "data": {
        "current_subscription": {
          "sku_key": "doubao_personal_exp_xiaodou",
          "display": { "short_name": "免费体验" }
        },
        "quota_remaining_amount": "12,000",
        "quota_blance_usage": [
          { "category": 1, "title": "套餐", "total_amount": "7,200", "used_amount": "1,800", "used_percent": 25 },
          { "category": 2, "title": "赠送", "total_amount": "4,800", "used_amount": "0", "used_percent": 0 }
        ],
        "window_limit_section": {
          "usage_exhausted": false,
          "window_limit_groups": [{
            "window_limits": [{ "end_time": 1798732800000_i64 }]
          }]
        },
        "incentive_quota_section": { "usage_exhausted": false }
      }
    });
    let (qt, qp, detail) = parse_quota_summary(&sample);
    assert_eq!(qt.as_deref(), Some("剩余 12,000"));
    assert_eq!(qp, Some(15));
    let d = detail.unwrap();
    assert_eq!(d.plan_label, "免费体验");
    assert_eq!(d.plan_value, "已用 1,800 / 7,200");
    assert_eq!(d.plan_used_percent, Some(25));
    assert_eq!(d.extra_label.as_deref(), Some("赠送额度"));
    assert_eq!(d.extra_value.as_deref(), Some("已用 0 / 4,800"));
    assert!(d.plan_subtext.as_deref().unwrap_or("").starts_with("有效期至 "));
  }

  #[test]
  fn parse_quota_summary_marks_exhausted() {
    let sample = json!({
      "code": 0,
      "data": {
        "quota_remaining_amount": "0",
        "window_limit_section": { "usage_exhausted": true }
      }
    });
    let (qt, qp, _) = parse_quota_summary(&sample);
    assert_eq!(qt.as_deref(), Some("已限额"));
    assert_eq!(qp, Some(100));
  }

  #[test]
  fn full_msg_notify_appends_second_bubble_instead_of_overwriting() {
    let mut acc = XiaodouSseAccumulator::new();
    let first = json!({ "message": { "user_type": 2, "content": "{\"text\":\"第一条到了\"}" } });
    let second = json!({ "message": { "user_type": 2, "content": "{\"text\":\"https://example.com\"}" } });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &first.to_string()));
    assert!(acc.push_event("FULL_MSG_NOTIFY", &second.to_string()));
    assert_eq!(acc.combined_text(), "第一条到了\n\nhttps://example.com");
    // 重复通知不重复追加
    assert!(!acc.push_event("FULL_MSG_NOTIFY", &second.to_string()));
    assert_eq!(acc.combined_text(), "第一条到了\n\nhttps://example.com");
  }

  #[test]
  fn recent_pullback_joins_all_bubbles_and_merge_dedupes() {
    let msgs = vec![
      json!({ "user_type": 2, "reply_id": "q1", "create_time": 100, "content": "{\"text\":\"第一条到了\"}" }),
      json!({ "user_type": 2, "reply_id": "q1", "create_time": 101, "content": "{\"text\":\"第二条链接\"}" }),
      json!({ "user_type": 2, "reply_id": "old", "create_time": 10, "content": "{\"text\":\"旧回复\"}" }),
    ];
    let (txt, _) = find_assistant_replies_in_recent(&msgs, Some("q1"), 100, None).unwrap();
    assert_eq!(txt, "第一条到了\n\n第二条链接");
    assert_eq!(merge_reply_texts("第一条到了", &txt), "第一条到了\n\n第二条链接");
    assert_eq!(merge_reply_texts(&txt, "第一条到了"), txt);
    assert_eq!(merge_reply_texts("单条回复", "单条回复"), "单条回复");
  }

  #[test]
  fn combined_text_merges_full_texts_with_block_only_second_bubble() {
    // 第一气泡走 FULL_MSG_NOTIFY，第二气泡只走 patch blocks：
    // 旧逻辑 full_texts 非空就忽略 blocks，第二条会被丢掉。
    let mut acc = XiaodouSseAccumulator::new();
    let first = json!({ "message": { "user_type": 2, "content": "{\"text\":\"第一条到了\"}" } });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &first.to_string()));
    let second_chunk = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b2",
        "patch_value": {
          "content_block": [{
            "block_id": "b2",
            "block_type": 10000,
            "content": { "text_block": { "text": "https://example.com/only-blocks" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &second_chunk.to_string()));
    assert_eq!(
      acc.combined_text(),
      "第一条到了\n\nhttps://example.com/only-blocks"
    );
  }

  #[test]
  fn two_bubbles_stream_delta_then_full_keeps_first_and_url_h() {
    // 真机复现：第一条「在」、第二条百度网址，只显示少 h 的第二条。
    // STREAM_MSG_NOTIFY 是 delta 分片（h / ttps…），旧代码把 message
    // 文本以固定 key overwrite，第二片吃掉第一片的 h、也吃掉第一气泡；
    // FULL_MSG_NOTIFY 的 user_type 在顶层时旧门控又把完整气泡整条忽略，
    // 无从救援，最终只剩「ttps://www.baidu.com」。
    let mut acc = XiaodouSseAccumulator::new();
    let stream = |mid: &str, text: &str| {
      json!({ "message": {
        "message_id": mid, "user_type": 2,
        "content_block": [{ "block_id": "b1", "block_type": 10000,
          "content": { "text_block": { "text": text } } }]
      }})
    };
    let full = |mid: &str, text: &str| {
      // user_type 只在顶层，message 里没有。
      json!({ "user_type": 2, "message": {
        "message_id": mid,
        "content_block": [{ "block_id": "b1", "block_type": 10000,
          "content": { "text_block": { "text": text } } }]
      }})
    };
    acc.push_event("STREAM_MSG_NOTIFY", &stream("m1", "在").to_string());
    acc.push_event("FULL_MSG_NOTIFY", &full("m1", "在").to_string());
    acc.push_event("SSE_REPLY_END", "{}");
    acc.push_event("STREAM_MSG_NOTIFY", &stream("m2", "h").to_string());
    acc.push_event("STREAM_MSG_NOTIFY", &stream("m2", "ttps://www.baidu.com").to_string());
    acc.push_event("FULL_MSG_NOTIFY", &full("m2", "https://www.baidu.com").to_string());
    assert_eq!(acc.combined_text(), "在\n\nhttps://www.baidu.com");
  }

  #[test]
  fn two_bubbles_patch_block_id_reuse_cumulative_snapshots() {
    // 第二气泡复用同一 block_id 且 patch 是 cumulative 快照（h→ht→https…）：
    // 旧 upsert 把快照当 delta 追加到第一气泡的 block 上，拼出垃圾文本，
    // merge 前缀剥离也救不回。气泡边界（FULL/REPLY_END）后必须换代隔离。
    let mut acc = XiaodouSseAccumulator::new();
    let patch = |text: &str| {
      json!({ "patch_op": [{
        "patch_type": 1, "patch_object": "b1",
        "patch_value": { "content_block": [{
          "block_id": "b1", "block_type": 10000,
          "content": { "text_block": { "text": text } }
        }]}
      }]})
    };
    acc.push_event("CHUNK_DELTA", &patch("在").to_string());
    let full_first = json!({ "message": { "message_id": "m1", "user_type": 2,
      "content": "{\"text\":\"在\"}" } });
    acc.push_event("FULL_MSG_NOTIFY", &full_first.to_string());
    acc.push_event("SSE_REPLY_END", "{}");
    for snap in ["h", "ht", "https://www.baidu.com"] {
      acc.push_event("CHUNK_DELTA", &patch(snap).to_string());
    }
    assert_eq!(acc.combined_text(), "在\n\nhttps://www.baidu.com");
  }

  #[test]
  fn full_msg_notify_distinct_message_ids_not_contains_deduped() {
    // 不同 message_id 是两条真气泡：第二条包含第一条全文也不能
    // 被 full_texts 的 contains 去重替换掉第一条。
    let mut acc = XiaodouSseAccumulator::new();
    let first = json!({ "message": { "message_id": "m1", "user_type": 2,
      "content": "{\"text\":\"在\"}" } });
    let second = json!({ "message": { "message_id": "m2", "user_type": 2,
      "content": "{\"text\":\"在 https://www.baidu.com\"}" } });
    acc.push_event("FULL_MSG_NOTIFY", &first.to_string());
    acc.push_event("FULL_MSG_NOTIFY", &second.to_string());
    assert_eq!(acc.combined_text(), "在\n\n在 https://www.baidu.com");
    // 回拉同理：不同 id、文本互含，仍是两条。
    let msgs = vec![
      json!({ "user_type": 2, "message_id": "m1", "conversation_id": "g1",
        "create_time": 100, "content": "{\"text\":\"在\"}" }),
      json!({ "user_type": 2, "message_id": "m2", "conversation_id": "g1",
        "create_time": 101, "content": "{\"text\":\"在 https://www.baidu.com\"}" }),
    ];
    let bubbles = extract_recent_bubbles(&msgs, None, 100, Some("g1"));
    let texts: Vec<&str> = bubbles.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, vec!["在", "在 https://www.baidu.com"]);
  }

  #[test]
  fn sync_extract_tolerates_missing_user_type_and_create_time() {
    // 同步路径 qid=None：历史条目 user_type/create_time 字段缺失时，
    // 只要 conversation 明确命中就应认领（曾严格 ==2 + 时间门必空，
    // 是零回复后同步拉不回的一环）。用户消息（==1）仍排除，
    // 其他会话仍排除（防串话）。
    let msgs = vec![
      json!({ "message_id": "m1", "conversation_id": "g1",
        "content": "{\"text\":\"在\"}" }),
      json!({ "message_id": "m2", "conversation_id": "g1",
        "content": "{\"text\":\"https://www.baidu.com\"}" }),
      json!({ "user_type": 1, "message_id": "u1", "conversation_id": "g1",
        "create_time": 100, "content": "{\"text\":\"用户的话\"}" }),
      json!({ "user_type": 2, "message_id": "x1", "conversation_id": "other",
        "create_time": 100, "content": "{\"text\":\"别的会话\"}" }),
    ];
    let bubbles = extract_recent_bubbles(&msgs, None, 100, Some("g1"));
    let texts: Vec<&str> = bubbles.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, vec!["在", "https://www.baidu.com"]);
  }

  #[test]
  fn extract_prefers_complete_candidate_when_blocks_missing_first_char() {
    // 真机 2026-12-18：「的，我截取当前手机屏幕。」首字「好」丢失。
    // content_block 版缺首字、content 版完整时必须取完整版；
    // 首段只在 content_v2 里时也不能整段丢掉。
    let msg = json!({
      "user_type": 2,
      "content_block": [{ "block_type": 10000,
        "content": { "text_block": { "text": "的，我截取当前手机屏幕。" } } }],
      "content": "{\"text\":\"好的，我截取当前手机屏幕。\"}"
    });
    assert_eq!(extract_text_from_message_obj(&msg), "好的，我截取当前手机屏幕。");

    let msg_v2 = json!({
      "user_type": 2,
      "content_block": [
        { "block_type": 10000,
          "content_v2": "{\"text_block\":{\"text\":\"好\"}}" },
        { "block_type": 10000,
          "content": { "text_block": { "text": "的，我截取当前手机屏幕。" } } }
      ]
    });
    assert_eq!(extract_text_from_message_obj(&msg_v2), "好的，我截取当前手机屏幕。");

    // FULL 版缺首字、blocks 版完整：合并补回首字且不重复。
    assert_eq!(
      merge_full_and_block_texts(
        &["的，我截取当前手机屏幕。".to_string()],
        "好的，我截取当前手机屏幕。"
      ),
      "好的，我截取当前手机屏幕。"
    );
  }

  #[test]
  fn first_char_survives_fenced_missing_head_and_frame_gating() {
    // 真机 0.3.5：「截：先调用…」显示成「：先调用…」。
    // 形态一：content_block 版缺首字但带代码块（更长），
    // content 版完整只有正文——选边/补字后首字与代码都在。
    let msg = json!({
      "user_type": 2,
      "content_block": [
        { "block_type": 10000,
          "content": { "text_block": { "text": "：先调用截图工具。" } } },
        { "block_type": 10001,
          "content": { "code_block": { "language": "fleet-phone",
            "code": "{\"tool\":\"phone_screenshot\"}" } } }
      ],
      "content": "{\"text\":\"截：先调用截图工具。\"}"
    });
    let txt = extract_text_from_message_obj(&msg);
    assert!(txt.starts_with("截：先调用"), "got: {txt}");
    assert!(txt.contains("phone_screenshot"), "got: {txt}");

    // 形态二：content 缺首字、content_v2 完整。
    let msg2 = json!({
      "user_type": 2,
      "content_block": [{ "block_type": 10000,
        "content": { "text_block": { "text": "：先调用。" } },
        "content_v2": "{\"text_block\":{\"text\":\"截：先调用。\"}}" }]
    });
    assert_eq!(extract_text_from_message_obj(&msg2), "截：先调用。");

    // 形态三：首字独立成段 + FULL 缺首字，正文含「截图」子串
    // 不许把首字段吞掉。
    assert_eq!(
      merge_full_and_block_texts(
        &[":先调用截图工具。".to_string()],
        "截\n\n:先调用截图工具。"
      ),
      "截:先调用截图工具。"
    );

    // 形态四：同 id FULL 后到缺首字+代码块版，不覆盖完整版首字。
    let mut acc = XiaodouSseAccumulator::new();
    let full1 = json!({"message": {"user_type": 2, "message_id": "m1",
      "content": "{\"text\":\"截：先调用。\"}"}});
    acc.push_event("FULL_MSG_NOTIFY", &full1.to_string());
    let full2 = json!({"message": {"user_type": 2, "message_id": "m1",
      "content": "{\"text\":\"：先调用。\\n```fleet-phone\\n{\\\"tool\\\":\\\"phone_screenshot\\\"}\\n```\"}"}});
    acc.push_event("FULL_MSG_NOTIFY", &full2.to_string());
    let combined = acc.combined_text();
    assert!(combined.starts_with("截：先调用"), "got: {combined}");
    assert!(combined.contains("phone_screenshot"), "got: {combined}");

    // 形态五：用户回声帧捎带 patch 首片，首字不陪葬。
    let mut acc2 = XiaodouSseAccumulator::new();
    let echo = json!({
      "message": {"user_type": 1, "content": "{\"text\":\"截个图\"}"},
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "截"}}}]}}]
    });
    acc2.push_event("STREAM_MSG_NOTIFY", &echo.to_string());
    let delta = json!({
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "：先调用。"}}}]}}]
    });
    acc2.push_event("STREAM_MSG_NOTIFY", &delta.to_string());
    assert_eq!(acc2.combined_text(), "截：先调用。");
  }

  #[test]
  fn merge_full_and_block_texts_dedupes_cumulative_blocks() {
    // blocks 累计包含第一条+第二条（粘连无分隔）：剥前缀后只补第二条。
    assert_eq!(
      merge_full_and_block_texts(
        &["第一条到了".to_string()],
        "第一条到了https://example.com/x"
      ),
      "第一条到了\n\nhttps://example.com/x"
    );
    // blocks 只是第一条的流式残影：不重复。
    assert_eq!(
      merge_full_and_block_texts(&["收到！".to_string()], "收到"),
      "收到！"
    );
    // 第一条提到链接、blocks 里是单独链接气泡：保留。
    assert_eq!(
      merge_full_and_block_texts(
        &["链接是 https://example.com/x 单独发你".to_string()],
        "https://example.com/x"
      ),
      "链接是 https://example.com/x 单独发你\n\nhttps://example.com/x"
    );
    // 无 full 时原样返回 blocks；无 blocks 时拼接 full。
    assert_eq!(merge_full_and_block_texts(&[], "只有blocks"), "只有blocks");
    assert_eq!(
      merge_full_and_block_texts(
        &["第一条".to_string(), "https://example.com/x".to_string()],
        ""
      ),
      "第一条\n\nhttps://example.com/x"
    );
  }

  #[test]
  fn recent_pullback_keeps_different_reply_id_and_pure_link_bubble() {
    // 第二气泡 reply_id 与 question_id 不同、且纯链接已被第一条提到：
    // 两者都不能成为丢弃理由；旧回复（时间窗外）仍排除。
    let msgs = vec![
      json!({ "user_type": 2, "reply_id": "old", "create_time": 10, "content": "{\"text\":\"旧回复\"}" }),
      json!({ "user_type": 2, "reply_id": "q1", "create_time": 100, "content": "{\"text\":\"链接是 https://example.com/x 单独发你\"}" }),
      json!({ "user_type": 2, "reply_id": "q2-different", "create_time": 100, "content": "{\"text\":\"https://example.com/x\"}" }),
    ];
    let (txt, _) = find_assistant_replies_in_recent(&msgs, Some("q1"), 100, None).unwrap();
    assert_eq!(
      txt,
      "链接是 https://example.com/x 单独发你\n\nhttps://example.com/x"
    );
    // 同一秒到达时保持原始顺序。
    let msgs_same_sec = vec![
      json!({ "user_type": 2, "reply_id": "q1", "create_time": 100, "content": "{\"text\":\"第一条\"}" }),
      json!({ "user_type": 2, "reply_id": "q2", "create_time": 100, "content": "{\"text\":\"第二条\"}" }),
    ];
    let (txt, _) = find_assistant_replies_in_recent(&msgs_same_sec, Some("q1"), 100, None).unwrap();
    assert_eq!(txt, "第一条\n\n第二条");
  }

  #[test]
  fn merge_reply_texts_appends_missing_link_and_rebuilds_glued() {
    // 回拉补回第二条纯链接（第一条已提到该链接也不能吞）。
    assert_eq!(
      merge_reply_texts(
        "链接是 https://example.com/x 单独发你",
        "链接是 https://example.com/x 单独发你\n\nhttps://example.com/x"
      ),
      "链接是 https://example.com/x 单独发你\n\nhttps://example.com/x"
    );
    // 流式粘连成一段时用回拉的分段版本。
    assert_eq!(
      merge_reply_texts(
        "第一条到了 https://example.com/x",
        "第一条到了\n\nhttps://example.com/x"
      ),
      "第一条到了\n\nhttps://example.com/x"
    );
    // 回拉滞后（只有第一条）不回退流式已收到的第二条。
    assert_eq!(
      merge_reply_texts("第一条到了\n\nhttps://example.com/x", "第一条到了"),
      "第一条到了\n\nhttps://example.com/x"
    );
  }

  #[test]
  fn sse_accumulator_ignores_user_echo_and_merges_assistant_chunks() {
    let mut acc = XiaodouSseAccumulator::new();
    let ack = json!({
      "query_list": [{ "question_id": "q123" }],
      "ack_client_meta": { "conversation_id": "c999" }
    });
    assert!(!acc.push_event("SSE_ACK", &ack.to_string()));
    assert_eq!(acc.question_id.as_deref(), Some("q123"));
    assert_eq!(acc.conversation_id.as_deref(), Some("c999"));

    let user_echo = json!({
      "message": {
        "user_type": 1,
        "content": "{\"text\":\"你好\"}"
      }
    });
    assert!(!acc.push_event("FULL_MSG_NOTIFY", &user_echo.to_string()));
    assert_eq!(acc.combined_text(), "");

    let chunk1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "收" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("STREAM_CHUNK", &chunk1.to_string()));
    assert_eq!(acc.combined_text(), "收");

    let chunk2 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "到" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk2.to_string()));
    assert_eq!(acc.combined_text(), "收到");

    let full_reply = json!({
      "message": {
        "user_type": 2,
        "content_block": [{
          "block_id": "b1",
          "block_type": 10000,
          "content": { "text_block": { "text": "收到！" } }
        }]
      }
    });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &full_reply.to_string()));
    assert_eq!(acc.combined_text(), "收到！");

    assert!(!acc.push_event("SSE_REPLY_END", "{}"));
    assert!(acc.finished);
  }

  #[test]
  fn sse_accumulator_preserves_first_chunk_on_patch_type_2() {
    let mut acc = XiaodouSseAccumulator::new();
    let chunk1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "我" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk1.to_string()));
    assert_eq!(acc.combined_text(), "我");

    let chunk2 = json!({
      "patch_op": [{
        "patch_type": 2,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "是豆包，" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk2.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，");

    let chunk3 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "你好" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &chunk3.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，你好");

    let snapshot_chunk = json!({
      "patch_op": [{
        "patch_type": 2,
        "patch_object": "b1",
        "patch_value": {
          "content_block": [{
            "block_id": "b1",
            "block_type": 10000,
            "content": { "text_block": { "text": "我是豆包，你好！" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &snapshot_chunk.to_string()));
    assert_eq!(acc.combined_text(), "我是豆包，你好！");
  }

  #[test]
  fn sse_accumulator_captures_auth_error() {
    let mut acc = XiaodouSseAccumulator::new();
    let err = json!({ "error_code": 710012001, "error_msg": "login invalid" });
    acc.push_event("STREAM_ERROR", &err.to_string());
    assert!(acc.finished);
    assert_eq!(acc.error_code, Some(710012001));
    assert_eq!(acc.error_msg.as_deref(), Some("login invalid"));
  }

  #[test]
  fn sse_accumulator_merges_streamed_code_block_chunks() {
    let mut acc = XiaodouSseAccumulator::new();
    let text_chunk = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "t1",
        "patch_value": {
          "content_block": [{
            "block_id": "t1",
            "block_type": 10000,
            "content": { "text_block": { "text": "点击添加 IP：" } }
          }]
        }
      }]
    });
    let code_chunk_1 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "c1",
        "patch_value": {
          "content_block": [{
            "block_id": "c1",
            "block_type": 10001,
            "content": { "code_block": { "language": "json", "code": "{\"type\":\"click\"," } }
          }]
        }
      }]
    });
    let code_chunk_2 = json!({
      "patch_op": [{
        "patch_type": 1,
        "patch_object": "c1",
        "patch_value": {
          "content_block": [{
            "block_id": "c1",
            "block_type": 10001,
            "content": { "code_block": { "language": "json", "code": "\"elementId\":\"e11\"}" } }
          }]
        }
      }]
    });
    assert!(acc.push_event("CHUNK_DELTA", &text_chunk.to_string()));
    assert!(acc.push_event("CHUNK_DELTA", &code_chunk_1.to_string()));
    assert!(acc.push_event("CHUNK_DELTA", &code_chunk_2.to_string()));
    let combined = acc.combined_text();
    assert_eq!(
      combined,
      "点击添加 IP：\n```json\n{\"type\":\"click\",\"elementId\":\"e11\"}\n```"
    );
    #[cfg(desktop)]
    {
      let parsed = crate::browser_bridge::parse_browser_action(&combined);
      assert!(parsed.is_some());
    }
  }


  #[test]
  fn xiaodou_thread_url_roundtrips_section_id() {
    let url = format_xiaodou_thread_url("conv123", Some("sec 9"));
    assert_eq!(url, "https://www.doubao.com/chat/conv123?section_id=sec+9");
    assert_eq!(
      parse_xiaodou_thread_url(&url),
      Some(("conv123".to_string(), Some("sec 9".to_string())))
    );
    // 旧绑定无 query 仍可解析。
    assert_eq!(
      parse_xiaodou_thread_url("https://www.doubao.com/chat/conv123"),
      Some(("conv123".to_string(), None))
    );
  }

  #[test]
  fn recent_bubbles_filter_by_conversation_and_dual_parse() {
    let msgs = vec![
      // 群对话：content_block 数组形态
      json!({ "user_type": 2, "conversation_id": "group1", "section_id": "s1", "reply_id": "q1", "create_time": 100,
        "content_block": [{ "block_type": 10000, "content": { "text_block": { "text": "第一条" } } }] }),
      // 单聊同时间窗：必须被 conversation 过滤掉
      json!({ "user_type": 2, "conversation_id": "direct1", "reply_id": "q9", "create_time": 101,
        "content": "{\"text\":\"单聊内容不能串进群\"}" }),
      // 群对话第二气泡：字段嵌在 message 里 + content JSON 字符串
      json!({ "message": { "user_type": 2, "conversation_id": "group1", "reply_id": "q2", "create_time": 102,
        "content": "{\"text\":\"https://example.com/x\"}" } }),
      // JSON 字符串条目
      json!(r#"{"user_type":2,"conversation_id":"group1","reply_id":"q3","create_time":103,"content":"{\"text\":\"第三条\"}"}"#),
    ];
    let bubbles = extract_recent_bubbles(&msgs, Some("q1"), 100, Some("group1"));
    let texts: Vec<&str> = bubbles.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, vec!["第一条", "https://example.com/x", "第三条"]);
    assert_eq!(section_id_for_conversation(&msgs, "group1").as_deref(), Some("s1"));
  }

  #[test]
  fn parse_set_cookie_and_qr_status_mapping() {
    let parsed = parse_set_cookie_header(
      "sessionid=s123; Domain=.doubao.com; Path=/; Max-Age=2592000; HttpOnly; Secure; SameSite=None",
      "www.doubao.com",
    )
    .unwrap();
    assert_eq!(parsed.name, "sessionid");
    assert_eq!(parsed.value, "s123");
    assert_eq!(parsed.domain, ".doubao.com");
    assert!(parsed.http_only);
    assert!(parsed.secure);
    assert_eq!(parsed.max_age_secs, Some(2592000));
    assert_eq!(parsed.same_site.as_deref(), Some("none"));

    assert!(parse_set_cookie_header("sessionid=; Max-Age=0; Domain=.doubao.com", "doubao.com").is_none());
    assert!(parse_set_cookie_header("foo=bar; Domain=.evil.com", "doubao.com").is_none());

    assert_eq!(normalize_qr_data_url("iVBORw0KGgo="), "data:image/png;base64,iVBORw0KGgo=");
    assert_eq!(
      normalize_qr_data_url("data:image/png;base64,ABC"),
      "data:image/png;base64,ABC"
    );
    assert_eq!(map_qr_status(&json!("new")), "new");
    assert_eq!(map_qr_status(&json!("scanned")), "scanned");
    assert_eq!(map_qr_status(&json!("confirmed")), "confirmed");
    assert_eq!(map_qr_status(&json!(5)), "expired");
    assert_eq!(map_qr_status(&json!("refused")), "refused");
  }

  #[test]
  fn xor_mix_and_mobile_normalization() {
    assert_eq!(xor_mix_encode("138"), "34363d");
    assert_eq!(xor_mix_encode("24"), "3731");
    assert_eq!(
      normalize_sms_mobile("138-0013-8000").as_deref(),
      Ok("+86 13800138000")
    );
    assert_eq!(
      normalize_sms_mobile("+86 13800138000").as_deref(),
      Ok("+86 13800138000")
    );
    assert_eq!(
      normalize_sms_mobile("+852 9123 4567").as_deref(),
      Ok("+85291234567")
    );
    assert!(normalize_sms_mobile("12345").is_err());

    let risk = json!({ "error_code": 1104, "captcha": "slide" });
    assert!(format_passport_sms_error(&risk, "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 4038 }), "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 2156 }), "", "err").contains("2156"));
    assert!(format_passport_sms_error(&json!({ "error_code": 2191 }), "", "err").contains("扫码登录"));
    assert!(format_passport_sms_error(&json!({ "error_code": 1454 }), "", "err").contains("多个"));

    let q = base_passport_web_query();
    let mut b = BTreeMap::new();
    b.insert("fixed_mix_mode", "1".to_string());
    b.insert("is6Digits", "1".to_string());
    b.insert("mix_mode", "1".to_string());
    b.insert("mobile", xor_mix_encode("+86 10000000000"));
    b.insert("type", xor_mix_encode("24"));
    let (sign, qs) = compute_passport_sign_qs(&q, &b);
    assert_eq!(sign.len(), 64);
    assert!(sign.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let expected_keys = q.keys().copied().collect::<Vec<_>>().join(",");
    assert_eq!(qs, xor_mix_encode(&expected_keys));
  }

  #[test]
  fn xiaodou_extracts_image_video_and_document_blocks() {
    let mut acc = XiaodouSseAccumulator::new();
    let payload = json!({
      "message": {
        "user_type": 2,
        "content_block": [
          {
            "block_id": "b1",
            "content": {
              "image_block": {
                "image_ori": { "url": "https://cdn.doubao.com/gen/img-01.png" }
              }
            }
          },
          {
            "block_id": "b2",
            "content": {
              "video_block": {
                "play_info": { "main_url": "https://cdn.doubao.com/gen/vid-01.mp4" }
              }
            }
          },
          {
            "block_id": "b3",
            "content": {
              "file_block": {
                "file_name": "notes.txt",
                "download_url": "https://cdn.doubao.com/files/notes.txt"
              }
            }
          }
        ]
      }
    });
    acc.push_event("FULL_MSG_NOTIFY", &payload.to_string());
    assert_eq!(acc.media.len(), 3);
    assert_eq!(acc.media[0].kind, "image");
    assert_eq!(acc.media[0].url, "https://cdn.doubao.com/gen/img-01.png");
    assert_eq!(acc.media[1].kind, "video");
    assert_eq!(acc.media[1].url, "https://cdn.doubao.com/gen/vid-01.mp4");
    assert_eq!(acc.media[2].kind, "document");
    assert_eq!(acc.media[2].name.as_deref(), Some("notes.txt"));
  }

  #[test]
  fn xiaodou_root_cookie_normalization_mirrors_subdomains_without_duplicates() {
    let mk = |name: &str, value: &str, domain: &str| ImportedCookieSpec {
      name: name.to_string(),
      value: value.to_string(),
      domain: domain.to_string(),
      path: "/passport".to_string(),
      secure: true,
      http_only: true,
      same_site: Some("lax".to_string()),
      max_age_secs: Some(3600),
    };
    let input = vec![
      mk("sessionid", "s_root", ".doubao.com"),
      mk("sessionid", "s_api", "api-normal.doubao.com"),
      mk("sid_tt", "sid_1", "api-normal.doubao.com"),
      mk("sid_guard", "guard_1", "accounts.doubao.com"),
      mk("sid_tt", "sid_dup", "accounts.doubao.com"),
      mk("other_tok", "x", "bytedance.com"),
    ];
    let missing = collect_missing_xiaodou_root_cookies(&input);
    assert_eq!(missing.len(), 2);
    assert_eq!(missing[0].name, "sid_tt");
    assert_eq!(missing[0].value, "sid_1");
    assert_eq!(missing[0].domain, ".doubao.com");
    assert_eq!(missing[0].path, "/");
    assert_eq!(missing[1].name, "sid_guard");
    assert_eq!(missing[1].domain, ".doubao.com");
    assert_eq!(missing[1].path, "/");
    assert_eq!(normalize_xiaodou_web_cookies(input).len(), 8);
  }

  #[test]
  fn first_char_survives_missing_head_snapshot_and_heartbeat_payload() {
    // delta 先到完整前缀，之后 patch 快照缺首字带长尾：
    // 旧启发式把快照当 delta 追加拼垃圾/覆盖丢首字。
    let mut acc = XiaodouSseAccumulator::new();
    let delta = json!({
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "正在截"}}}]}}]
    });
    acc.push_event("STREAM_MSG_NOTIFY", &delta.to_string());
    let snapshot = json!({
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "在截取当前手机屏幕。"}}}]}}]
    });
    acc.push_event("STREAM_MSG_NOTIFY", &snapshot.to_string());
    assert_eq!(acc.combined_text(), "正在截取当前手机屏幕。");

    // 状态帧捎带 patch 首片不整帧丢弃。
    let mut acc2 = XiaodouSseAccumulator::new();
    acc2.push_event("SSE_LOADING_STATE", &delta.to_string());
    assert_eq!(acc2.combined_text(), "正在截");

    // FULL 完整、blocks 缺首字带代码块：反方向同样补头。
    let merged = merge_full_and_block_texts(
      &["正在截取当前屏幕。".to_string()],
      "在截取当前屏幕。\n```fleet-phone\n{\"tool\":\"phone_screenshot\"}\n```",
    );
    assert!(merged.starts_with("正在截取"), "{merged}");
    assert!(merged.contains("fleet-phone"), "{merged}");
  }
  #[test]
  fn frame_gating_never_discards_text_carrying_frames() {
    // 统一帧门控（0.3.7 真机首字丢失定案）：ACK/回声/FULL 三门
    // 此前只认 patch_op 或只读内层，携带文本的帧整帧丢弃。
    // 形态一：ACK 捎带 message 首片（无 patch_op）。
    let mut acc = XiaodouSseAccumulator::new();
    let ack = json!({
      "query_list": [{"question_id": "q1", "content": "{\"text\":\"截个图\"}"}],
      "message": {"user_type": 2, "content": "{\"text\":\"截\"}"}
    });
    assert!(acc.push_event("SSE_ACK", &ack.to_string()));
    assert_eq!(acc.question_id.as_deref(), Some("q1"));
    assert_eq!(acc.combined_text(), "截");

    // 形态二：ACK 捎带 root content 首片；提问镜像不收。
    let mut acc = XiaodouSseAccumulator::new();
    let ack = json!({
      "query_list": [{"question_id": "q1", "content": "{\"text\":\"截个图\"}"}],
      "content": "{\"text\":\"截\"}"
    });
    assert!(acc.push_event("SSE_ACK", &ack.to_string()));
    assert_eq!(acc.combined_text(), "截");
    let mut acc = XiaodouSseAccumulator::new();
    let ack_mirror = json!({
      "query_list": [{"question_id": "q1", "content": "{\"text\":\"截个图\"}"}],
      "content": "{\"text\":\"截个图\"}"
    });
    assert!(!acc.push_event("SSE_ACK", &ack_mirror.to_string()));
    assert_eq!(acc.combined_text(), "");

    // 形态三：用户回声帧捎带 root content_block 助手首片
    // （无 patch_op）；与回声相同的 root 镜像不收。
    let mut acc = XiaodouSseAccumulator::new();
    let echo = json!({
      "message": {"user_type": 1, "content": "{\"text\":\"截个图\"}"},
      "content_block": [{"block_id": "b1", "block_type": 10000,
        "content": {"text_block": {"text": "截"}}}]
    });
    assert!(acc.push_event("STREAM_MSG_NOTIFY", &echo.to_string()));
    assert_eq!(acc.combined_text(), "截");
    let mut acc = XiaodouSseAccumulator::new();
    let echo_mirror = json!({
      "message": {"user_type": 1, "content": "{\"text\":\"截个图\"}"},
      "content": "{\"text\":\"截个图\"}"
    });
    assert!(!acc.push_event("STREAM_MSG_NOTIFY", &echo_mirror.to_string()));
    assert_eq!(acc.combined_text(), "");

    // 形态四：FULL 外层完整、内层缺首字（旧只读内层）。
    let mut acc = XiaodouSseAccumulator::new();
    let full = json!({
      "user_type": 2,
      "content": "{\"text\":\"正在截取当前手机屏幕。\"}",
      "message": {"user_type": 2, "message_id": "m1",
        "content": "{\"text\":\"在截取当前手机屏幕。\"}"}
    });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &full.to_string()));
    assert_eq!(acc.combined_text(), "正在截取当前手机屏幕。");

    // 形态五：FULL 同帧捎带 patch 分片（旧直接 return 陪葬）；
    // FULL 用户回声捎带 patch 助手首片同样救援。
    let mut acc = XiaodouSseAccumulator::new();
    let full_patch = json!({
      "message": {"user_type": 2, "message_id": "m1",
        "content": "{\"text\":\"在截取当前手机屏幕。\"}"},
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "正在截"}}}]}}]
    });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &full_patch.to_string()));
    assert_eq!(acc.combined_text(), "正在截取当前手机屏幕。");
    let mut acc = XiaodouSseAccumulator::new();
    let full_echo_patch = json!({
      "message": {"user_type": 1, "content": "{\"text\":\"截个图\"}"},
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "截"}}}]}}]
    });
    assert!(acc.push_event("FULL_MSG_NOTIFY", &full_echo_patch.to_string()));
    assert_eq!(acc.combined_text(), "截");

    // 形态六：状态帧捎带 content_v2 首片；纯状态裸 text 不收。
    let mut acc = XiaodouSseAccumulator::new();
    let loading = json!({"content_v2": "{\"text_block\":{\"text\":\"截\"}}"});
    assert!(acc.push_event("SSE_LOADING_STATE", &loading.to_string()));
    assert_eq!(acc.combined_text(), "截");
    let mut acc = XiaodouSseAccumulator::new();
    let loading_text = json!({"text": "加载中"});
    assert!(!acc.push_event("SSE_LOADING_STATE", &loading_text.to_string()));
    assert_eq!(acc.combined_text(), "");

    // 形态七：patch_op 单对象 + patch_value 字符串分片；
    // 同帧 patch 与 message 重复表示不拼接重复。
    let mut acc = XiaodouSseAccumulator::new();
    let patch_obj = json!({
      "patch_op": {"patch_type": 1, "patch_object": "b1",
        "patch_value": "截"}
    });
    assert!(acc.push_event("STREAM_MSG_NOTIFY", &patch_obj.to_string()));
    assert_eq!(acc.combined_text(), "截");
    let mut acc = XiaodouSseAccumulator::new();
    let both = json!({
      "message": {"user_type": 2, "content": "{\"text\":\"截\"}"},
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "截"}}}]}}]
    });
    assert!(acc.push_event("STREAM_MSG_NOTIFY", &both.to_string()));
    assert_eq!(acc.combined_text(), "截");

    // 形态八：错误帧捎带 patch 首片先救援再报错。
    let mut acc = XiaodouSseAccumulator::new();
    let err = json!({
      "error_code": 123, "error_msg": "boom",
      "patch_op": [{"patch_type": 1, "patch_object": "b1",
        "patch_value": {"content_block": [{"block_id": "b1", "block_type": 10000,
          "content": {"text_block": {"text": "截"}}}]}}]
    });
    assert!(acc.push_event("STREAM_ERROR", &err.to_string()));
    assert_eq!(acc.combined_text(), "截");
    assert!(acc.finished);
  }

  #[test]
  fn decode_possible_base64_http_url_variants() {
    let url = "https://v3.bytevod.com/abc?token=>>>???";
    // 标准 base64（含 +/ 与 padding）
    let std_b64 = base64::engine::general_purpose::STANDARD.encode(url);
    assert_eq!(
      decode_possible_base64_http_url(&std_b64).as_deref(),
      Some(url)
    );
    // urlsafe 无 padding
    let urlsafe = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(url);
    assert!(urlsafe.contains('-') || urlsafe.contains('_'));
    assert_eq!(
      decode_possible_base64_http_url(&urlsafe).as_deref(),
      Some(url)
    );
    // 标准编码去掉 padding
    let no_pad = std_b64.trim_end_matches('=');
    assert_eq!(
      decode_possible_base64_http_url(no_pad).as_deref(),
      Some(url)
    );
    // 明文 URL 原样返回
    assert_eq!(
      decode_possible_base64_http_url(url).as_deref(),
      Some(url)
    );
    // 非 URL 的 base64 / 普通字符串不误认
    let not_url = base64::engine::general_purpose::STANDARD.encode("hello world not a url");
    assert_eq!(decode_possible_base64_http_url(&not_url), None);
    assert_eq!(decode_possible_base64_http_url("just_some_text_value"), None);
    assert_eq!(decode_possible_base64_http_url(""), None);
    assert_eq!(decode_possible_base64_http_url("short"), None);
  }

  #[test]
  fn collect_media_from_play_addr_and_ori_containers() {
    // play_addr.url_list（base64 项）+ backup 变体只取首个，
    // 拿到视频后 cover/poster/first_frame 不进列表。
    let video_url = "https://v3.bytevod.com/movie/abc";
    let encoded = base64::engine::general_purpose::STANDARD.encode(video_url);
    let val = json!({
      "content_block": [{
        "block_type": 2075,
        "content": {
          "video_block": {
            "play_addr": { "url_list": [encoded, "https://v3.bytevod.com/movie/backup"] },
            "backup_url_1": "https://v3.bytevod.com/movie/backup1",
            "cover": { "url": "https://p3.byteimg.com/cover.jpg" },
            "poster": "https://p3.byteimg.com/poster.jpg",
            "first_frame": { "url": "https://p3.byteimg.com/first.jpg" },
            "video_preview": { "url": "https://v3.bytevod.com/preview" }
          }
        }
      }]
    });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].kind, "video");
    assert_eq!(out[0].url, video_url);

    // video_ori_raw 子容器 + main_play_url base64 直达键
    let val = json!({ "video_ori_raw": { "main_url": "https://v.douyinvod.com/ori" } });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].url, "https://v.douyinvod.com/ori");
    assert_eq!(out[0].kind, "video");

    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
      .encode("https://v3.bytevod.com/main-play");
    let val = json!({
      "main_play_url": encoded,
      "backup_play_url": "https://v3.bytevod.com/backup-play"
    });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].url, "https://v3.bytevod.com/main-play");

    // image_ori_raw 容器（url_list）与 ori_url 键
    let val = json!({
      "image_ori_raw": { "url_list": ["https://p3.byteimg.com/ori.png", "https://p3.byteimg.com/ori2.png"] },
      "image_preview": { "url": "https://p3.byteimg.com/thumb.png" }
    });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].kind, "image");
    assert_eq!(out[0].url, "https://p3.byteimg.com/ori.png");

    let val = json!({ "ori_url": "https://p3.byteimg.com/a.image", "large_url": "https://p3.byteimg.com/b.png" });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].url, "https://p3.byteimg.com/a.image");

    // 通用 url_list 首项回退 + /icon 过滤
    let val = json!({ "url_list": ["https://p3.byteimg.com/gen.png"], "file_name": "gen.png" });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].url, "https://p3.byteimg.com/gen.png");
    let val = json!({ "url": "https://p3.byteimg.com/icon/logo.png", "file_name": "logo.png" });
    let mut out = Vec::new();
    collect_xiaodou_media_from_value(&val, &mut out, 0);
    assert!(out.is_empty(), "{out:?}");
  }

  #[test]
  fn creation_placeholder_sets_flags_user_echo_does_not() {
    // 助手侧生视频占位帧：无文本无媒体（no-payload）也要置位。
    let mut acc = XiaodouSseAccumulator::new();
    let frame = json!({
      "message": { "user_type": 2, "content_block": [
        { "block_type": 2075, "content": { "video_block": { "video_model": {} } } }
      ]}
    });
    acc.push_event("STREAM_MSG_NOTIFY", &frame.to_string());
    assert!(acc.saw_media_creation);
    assert!(acc.saw_video_creation);

    // 助手侧生图占位（creation_block 键）：只置媒体位。
    let mut acc = XiaodouSseAccumulator::new();
    let frame = json!({
      "patch_op": [{ "patch_value": { "content_block": [
        { "block_type": 2010, "content": { "creation_block": {} } }
      ]}}]
    });
    acc.push_event("STREAM_MSG_NOTIFY", &frame.to_string());
    assert!(acc.saw_media_creation);
    assert!(!acc.saw_video_creation);

    // 用户上传图回声（user_type=1 带 image_block）：不置位。
    let mut acc = XiaodouSseAccumulator::new();
    let echo = json!({
      "message": { "user_type": 1, "content_block": [
        { "block_type": 2010, "content": { "image_block": { "image_ori": { "url": "https://p3.byteimg.com/user.png" } } } }
      ]}
    });
    acc.push_event("STREAM_MSG_NOTIFY", &echo.to_string());
    assert!(!acc.saw_media_creation);
    assert!(!acc.saw_video_creation);
    assert!(acc.media.is_empty());
  }

  #[test]
  fn recent_media_filtered_by_qid_and_time_window() {
    // 上一轮旧图（时间窗外、qid 不符）不串入；本轮图与
    // markdown 图合并进回拉结果。
    let msgs = vec![
      json!({ "user_type": 2, "reply_id": "old-q", "create_time": 50,
        "content_block": [{ "content": { "image_block": { "ori_url": "https://p3.byteimg.com/old.png" } } }] }),
      json!({ "user_type": 2, "reply_id": "q1", "create_time": 110,
        "content": "{\"text\":\"图好了 ![图](https://p3.byteimg.com/md.png)\"}",
        "content_block": [{ "content": { "image_block": { "ori_url": "https://p3.byteimg.com/new.png" } } }] }),
    ];
    let (txt, media) = find_assistant_replies_in_recent(&msgs, Some("q1"), 100, None).unwrap();
    assert!(txt.contains("图好了"));
    let urls: Vec<&str> = media.iter().map(|m| m.url.as_str()).collect();
    assert!(urls.contains(&"https://p3.byteimg.com/new.png"), "{urls:?}");
    assert!(urls.contains(&"https://p3.byteimg.com/md.png"), "{urls:?}");
    assert!(!urls.contains(&"https://p3.byteimg.com/old.png"), "{urls:?}");
  }

  #[test]
  fn normalize_keeps_outer_and_inner_text_reprs() {
    // 回拉归一化：外层 content_block 数组完整、内层缺首字，
    // 旧内层覆盖外层把完整版销毁；消息层 content_v2 此前不认。
    let msg = json!({
      "user_type": 2,
      "content_block": [{"block_type": 10000,
        "content": {"text_block": {"text": "正在截取当前手机屏幕。"}}}],
      "message": {"user_type": 2,
        "content_block": [{"block_type": 10000,
          "content": {"text_block": {"text": "在截取当前手机屏幕。"}}}]}
    });
    assert_eq!(
      extract_text_from_message_obj(&msg),
      "正在截取当前手机屏幕。"
    );
    // 内外层 content 都是 JSON 字符串：分别解析后合并，
    // 不合并原始 JSON 串拼垃圾。
    let msg = json!({
      "user_type": 2,
      "content": "{\"text\":\"正在截取当前手机屏幕。\"}",
      "message": {"user_type": 2,
        "content": "{\"text\":\"在截取当前手机屏幕。\"}"}
    });
    assert_eq!(
      extract_text_from_message_obj(&msg),
      "正在截取当前手机屏幕。"
    );
    // 首字只在消息层 content_v2 里。
    let msg = json!({
      "user_type": 2,
      "content": "{\"text\":\"在截取当前手机屏幕。\"}",
      "content_v2": "{\"text_block\":{\"text\":\"正在截取当前手机屏幕。\"}}"
    });
    assert_eq!(
      extract_text_from_message_obj(&msg),
      "正在截取当前手机屏幕。"
    );
    // 回拉气泡同形态：完整版进气泡列表。
    let msgs = vec![json!({
      "user_type": 2, "conversation_id": "c1", "create_time": 100,
      "content": "{\"text\":\"正在截取当前手机屏幕。\"}",
      "message": {"user_type": 2, "conversation_id": "c1",
        "content": "{\"text\":\"在截取当前手机屏幕。\"}"}
    })];
    let bubbles = extract_recent_bubbles(&msgs, None, 100, Some("c1"));
    assert_eq!(bubbles.len(), 1);
    assert_eq!(bubbles[0].1, "正在截取当前手机屏幕。");
  }
}
