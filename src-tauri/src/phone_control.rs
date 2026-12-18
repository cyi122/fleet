//! 操控手机：本机 iCTRL 客户端（OpenMinis/iCTRL，Apache-2.0）。
//! 只连 127.0.0.1:8200。配对走本机 plain 模式（仅 localhost 可用），
//! 之后请求用协议 v1 加密信封：HMAC-SHA256 派生密钥 + PRF-CTR 异或。
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Manager;

type HmacSha256 = Hmac<Sha256>;

const HOST: &str = "127.0.0.1:8200";
const LABEL_MAC: &[u8] = b"ictrl-v1|mac";
const LABEL_ENC_REQ: &[u8] = b"ictrl-v1|enc-req";
const LABEL_ENC_RESP: &[u8] = b"ictrl-v1|enc-resp";

#[derive(Serialize, Deserialize, Clone)]
struct KeyRecord {
    key_hex: String,
    tok: String,
}

fn key_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("找不到应用数据目录：{e}"))?;
    Ok(dir.join("ictrl-key.json"))
}

fn load_key(app: &tauri::AppHandle) -> Option<KeyRecord> {
    let path = key_path(app).ok()?;
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("网络客户端初始化失败：{e}"))
}

fn hmac_bytes(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac key");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn keystream_xor(key: &[u8], nonce: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u32 = 0;
    while out.len() < data.len() {
        let mut block_input = nonce.to_vec();
        block_input.extend_from_slice(&counter.to_be_bytes());
        let block = hmac_bytes(key, &block_input);
        for (i, b) in block.iter().enumerate() {
            if out.len() >= data.len() {
                break;
            }
            out.push(data[out.len()] ^ b);
            let _ = i;
        }
        counter += 1;
    }
    out
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("密钥格式不对，请重新配对".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "密钥格式不对，请重新配对".to_string()))
        .collect()
}

async fn rpc_call(app: &tauri::AppHandle, method: &str, params: Value) -> Result<Value, String> {
    let record = load_key(app).ok_or("还没配对：先在「操控手机」页点配对")?;
    let key = hex_decode(&record.key_hex)?;
    let tok_bytes = hex_decode(&record.tok)?;
    let body = serde_json::to_vec(&json!({
        "jsonrpc": "2.0", "method": method, "params": params, "id": 1
    }))
    .map_err(|e| e.to_string())?;
    let mut nonce = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut nonce);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut enc_label = LABEL_ENC_REQ.to_vec();
    enc_label.extend_from_slice(&nonce);
    let k_enc = hmac_bytes(&key, &enc_label);
    let mut mac_label = LABEL_MAC.to_vec();
    mac_label.extend_from_slice(&nonce);
    let k_mac = hmac_bytes(&key, &mac_label);

    let ct = keystream_xor(&k_enc, &nonce, &body);
    let mut signed = b"v1".to_vec();
    signed.extend_from_slice(&tok_bytes);
    signed.extend_from_slice(&ts.to_be_bytes());
    signed.extend_from_slice(&nonce);
    signed.extend_from_slice(&ct);
    let tag = hmac_bytes(&k_mac, &signed);

    let resp = client(60)?
        .post(format!("http://{HOST}/rpc"))
        .json(&json!({
            "v": 1, "tok": record.tok, "ts": ts,
            "nonce": hex_encode(&nonce),
            "ct": B64.encode(&ct), "tag": hex_encode(&tag)
        }))
        .send()
        .await
        .map_err(|_| "连不上 iCTRL：确认 iCTRL 已启动服务（教程第 5 步）".to_string())?;
    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|_| "iCTRL 返回了看不懂的数据".to_string())?;
    if !status.is_success() {
        if status.as_u16() == 401 {
            return Err("配对已失效：请重新配对".into());
        }
        return Err(format!("iCTRL 拒绝了请求（{status}）"));
    }
    let resp_ct = B64
        .decode(payload["ct"].as_str().unwrap_or(""))
        .map_err(|_| "iCTRL 返回数据损坏".to_string())?;
    let resp_tag = hex_decode(payload["tag"].as_str().unwrap_or(""))?;
    let mut expect_input = b"resp".to_vec();
    expect_input.extend_from_slice(&nonce);
    expect_input.extend_from_slice(&resp_ct);
    let expect = hmac_bytes(&k_mac, &expect_input);
    if expect != resp_tag {
        return Err("iCTRL 返回校验失败，已丢弃".into());
    }
    let mut resp_label = LABEL_ENC_RESP.to_vec();
    resp_label.extend_from_slice(&nonce);
    let k_enc_resp = hmac_bytes(&key, &resp_label);
    let plain = keystream_xor(&k_enc_resp, &nonce, &resp_ct);
    let decoded: Value =
        serde_json::from_slice(&plain).map_err(|_| "iCTRL 返回数据损坏".to_string())?;
    if let Some(err) = decoded.get("error") {
        let msg = err["message"].as_str().unwrap_or("未知错误");
        return Err(format!("手机操作失败：{msg}"));
    }
    Ok(decoded.get("result").cloned().unwrap_or(Value::Null))
}

#[derive(Serialize)]
pub struct PhoneStatus {
    running: bool,
    paired: bool,
    device_name: Option<String>,
    detail: String,
}

#[tauri::command]
pub async fn phone_status(app: tauri::AppHandle) -> Result<PhoneStatus, String> {
    let paired = load_key(&app).is_some();
    let whoami = client(3)?
        .get(format!("http://{HOST}/whoami"))
        .send()
        .await;
    match whoami {
        Ok(resp) if resp.status().is_success() => {
            let info: Value = resp.json().await.unwrap_or(Value::Null);
            let name = info["name"].as_str().map(|s| s.to_string());
            if paired {
                match rpc_call(&app, "device_info", json!({})).await {
                    Ok(_) => Ok(PhoneStatus {
                        running: true,
                        paired: true,
                        device_name: name,
                        detail: "已连接，可以操控手机".into(),
                    }),
                    Err(e) => Ok(PhoneStatus {
                        running: true,
                        paired: false,
                        device_name: name,
                        detail: e,
                    }),
                }
            } else {
                Ok(PhoneStatus {
                    running: true,
                    paired: false,
                    device_name: name,
                    detail: "iCTRL 在运行，还没配对".into(),
                })
            }
        }
        _ => Ok(PhoneStatus {
            running: false,
            paired,
            device_name: None,
            detail: "没检测到 iCTRL：先按教程装好并启动服务".into(),
        }),
    }
}

#[tauri::command]
pub async fn phone_pair(app: tauri::AppHandle) -> Result<String, String> {
    let resp = client(90)?
        .post(format!("http://{HOST}/pair"))
        .json(&json!({ "client_name": "舰队", "plain": true }))
        .send()
        .await
        .map_err(|_| "连不上 iCTRL：确认 iCTRL 已启动服务".to_string())?;
    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|_| "iCTRL 返回了看不懂的数据".to_string())?;
    if !status.is_success() {
        return Err("配对被拒绝或超时：在通知里长按点「允许」后重试".into());
    }
    let token_hex = payload["token"]
        .as_str()
        .ok_or("配对返回缺少密钥，请重试")?
        .to_string();
    let key = hex_decode(&token_hex)?;
    let tok = hex_encode(&Sha256::digest(&key)[..4]);
    let record = KeyRecord {
        key_hex: token_hex,
        tok,
    };
    let path = key_path(&app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(
        &path,
        serde_json::to_string(&record).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("保存配对密钥失败：{e}"))?;
    Ok("配对成功".into())
}

#[tauri::command]
pub async fn phone_unpair(app: tauri::AppHandle) -> Result<String, String> {
    if let Ok(path) = key_path(&app) {
        let _ = std::fs::remove_file(path);
    }
    Ok("已解除配对".into())
}

#[tauri::command]
pub async fn phone_call(
    app: tauri::AppHandle,
    method: String,
    params: Option<Value>,
) -> Result<Value, String> {
    rpc_call(&app, &method, params.unwrap_or_else(|| json!({}))).await
}

// ---- 第二层：成员自动操控（通用 fleet-phone 代码块）----

#[derive(Debug, Clone, PartialEq)]
pub struct PhoneAction {
    pub tool: String,
    pub args: Value,
    pub intent: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneRisk {
    ReadOnly,
    Gui,
    Sensitive,
}

pub fn is_phone_tool(name: &str) -> bool {
    matches!(
        name,
        "phone_screenshot"
            | "phone_read_screen"
            | "phone_screen_text"
            | "phone_find_element"
            | "phone_tap"
            | "phone_swipe"
            | "phone_type"
            | "phone_open_app"
            | "phone_open_url"
            | "phone_home"
    )
}

pub fn is_paired_in_dir(dir: &std::path::Path) -> bool {
    dir.join("ictrl-key.json").exists()
}

fn push_phone_value(val: Value, out: &mut Vec<PhoneAction>) {
    let items = match val {
        Value::Array(a) => a,
        other => vec![other],
    };
    for item in items {
        let tool = item
            .get("tool")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if !is_phone_tool(&tool) {
            continue;
        }
        // args 兼容三种形态：args 对象、args 字符串化 JSON、
        // 参数平铺在顶层（{"tool":"phone_type","text":"你好"}）。
        // 旧逻辑只认 args 对象，平铺时 phone_type 直接缺 text。
        let args = match item.get("args").or_else(|| item.get("arguments")) {
            Some(Value::Object(_)) => item
                .get("args")
                .or_else(|| item.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({})),
            Some(Value::String(raw)) => {
                serde_json::from_str::<Value>(raw.trim()).unwrap_or_else(|_| json!({}))
            }
            _ => {
                let mut flat = serde_json::Map::new();
                if let Some(obj) = item.as_object() {
                    for (k, v) in obj {
                        if !matches!(k.as_str(), "tool" | "name" | "intent" | "label" | "args" | "arguments") {
                            flat.insert(k.clone(), v.clone());
                        }
                    }
                }
                Value::Object(flat)
            }
        };
        let intent = item
            .get("intent")
            .or_else(|| item.get("label"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        out.push(PhoneAction { tool, args, intent });
        if out.len() >= 6 {
            break;
        }
    }
}

pub fn parse_phone_action_blocks(reply: &str) -> Vec<PhoneAction> {
    let mut out = Vec::new();
    let mut rest = reply;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        // 同行 JSON 可能整块没有换行（```fleet-phone {...}```）。
        let line_end = after.find('\n').unwrap_or(after.len());
        let tag_line = after[..line_end].trim();
        // tag 归一化：fleet_phone / fleet phone / Fleet-Phone 都认；
        // 同行写 JSON（```fleet-phone {"tool":...}）时 tag 后面
        // 就是块体，不能整行当 tag 吞掉。
        let (tag, inline_body) = match tag_line.find(['{', '[']) {
            Some(pos) => (tag_line[..pos].trim(), Some(tag_line[pos..].to_string())),
            None => (tag_line, None),
        };
        let tag_norm = tag.to_ascii_lowercase().replace(['_', ' '], "-");
        let explicit = tag_norm == "fleet-phone" || tag_norm.starts_with("fleet-phone-");
        let generic = tag_norm.is_empty() || tag_norm == "json" || tag_norm == "jsonc";
        if !explicit && !generic {
            rest = after.get(line_end + 1..).unwrap_or("");
            continue;
        }
        let body_owned;
        let body: &str = match &inline_body {
            Some(inline) => {
                body_owned = format!("{inline}\n{}", after.get(line_end + 1..).unwrap_or(""));
                &body_owned
            }
            None => after.get(line_end + 1..).unwrap_or(""),
        };
        let (block, next) = if let Some((ls, le)) =
            crate::note_agent::find_closing_fence_line(body)
        {
            (body[..ls].to_string(), le)
        } else if let Some(end) = body.find("```") {
            (body[..end].to_string(), end + 3)
        } else if explicit {
            (body.to_string(), body.len())
        } else {
            break;
        };
        // inline_body 时 body 是拼出来的 owned 串，rest 只能按
        // 原文偏移推进：块体在原文里从 line_end+1 开始，next 含
        // inline 前缀长度，扣掉后即原文内偏移。
        let orig_body = after.get(line_end + 1..).unwrap_or("");
        rest = if inline_body.is_some() {
            let inline_len = inline_body.as_ref().map(|v| v.len() + 1).unwrap_or(0);
            let off = next.saturating_sub(inline_len).min(orig_body.len());
            &orig_body[off..]
        } else {
            &orig_body[next.min(orig_body.len())..]
        };
        if let Ok(val) = serde_json::from_str::<Value>(block.trim()) {
            let before = out.len();
            push_phone_value(val, &mut out);
            if generic && out.len() == before {
                // 普通 JSON 不是手机指令，忽略
            }
        }
        if out.len() >= 6 {
            break;
        }
    }
    out
}

const SENSITIVE_WORDS: &[&str] = &[
    "付款", "支付", "转账", "汇款", "下单", "购买", "删除", "移除", "注销",
    "发送", "发消息", "回复消息", "密码", "验证码", "校验码", "口令",
    "pay", "payment", "transfer", "delete", "remove", "send message",
    "password", "passcode", "verification code", "otp", "checkout",
];

pub fn classify_phone_risk(action: &PhoneAction) -> PhoneRisk {
    if matches!(
        action.tool.as_str(),
        "phone_screenshot" | "phone_read_screen" | "phone_screen_text" | "phone_find_element"
    ) {
        return PhoneRisk::ReadOnly;
    }
    let hay = format!("{} {}", action.intent, action.args).to_lowercase();
    if SENSITIVE_WORDS.iter().any(|w| hay.contains(w)) {
        return PhoneRisk::Sensitive;
    }
    // 输入纯数字串（疑似验证码）或打开拨号/短信/支付 scheme 一律确认
    if action.tool == "phone_type" {
        if let Some(text) = action.args.get("text").and_then(|v| v.as_str()) {
            let t = text.trim();
            if (4..=8).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()) {
                return PhoneRisk::Sensitive;
            }
        }
    }
    if action.tool == "phone_open_url" {
        if let Some(url) = action.args.get("url").and_then(|v| v.as_str()) {
            let u = url.to_lowercase();
            if u.starts_with("tel:") || u.starts_with("sms:") || u.contains("alipays://")
                || u.contains("pay") {
                return PhoneRisk::Sensitive;
            }
        }
    }
    PhoneRisk::Gui
}

pub fn summarize_phone_action(action: &PhoneAction) -> String {
    if !action.intent.is_empty() {
        return format!("手机：{}", action.intent);
    }
    let detail = match action.tool.as_str() {
        "phone_screenshot" => "截图".into(),
        "phone_read_screen" => "读屏幕".into(),
        "phone_screen_text" => "读屏幕文字".into(),
        "phone_find_element" => format!("查找元素 {}", action.args.get("element_id").and_then(|v| v.as_str()).unwrap_or("")),
        "phone_tap" => format!("点击 {}", action.args.get("element_id").and_then(|v| v.as_str()).unwrap_or("坐标")),
        "phone_swipe" => format!("滑动 {}", action.args.get("direction").and_then(|v| v.as_str()).unwrap_or("")),
        "phone_type" => "输入文字".into(),
        "phone_open_app" => format!("打开 App {}", action.args.get("bundle_id").or_else(|| action.args.get("name")).and_then(|v| v.as_str()).unwrap_or("")),
        "phone_open_url" => format!("打开链接 {}", action.args.get("url").and_then(|v| v.as_str()).unwrap_or("")),
        "phone_home" => "回桌面".into(),
        other => other.to_string(),
    };
    format!("手机：{detail}")
}

/// 工具 -> iCTRL RPC (method, params)。未知/参数不全返回 Err。
pub fn phone_tool_rpc(action: &PhoneAction) -> Result<(String, Value), String> {
    let a = &action.args;
    let get_str = |k: &str| a.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
    Ok(match action.tool.as_str() {
        "phone_screenshot" => ("screenshot".into(), json!({"format":"jpeg","quality":0.6})),
        "phone_read_screen" => ("page_source".into(), json!({"visible_only":true,"max_children":50})),
        "phone_screen_text" => ("screen_text".into(), json!({})),
        "phone_find_element" => {
            let id = get_str("element_id").ok_or("phone_find_element 缺 element_id")?;
            ("find_element".into(), json!({"element_id": id}))
        }
        "phone_tap" => {
            if let Some(id) = get_str("element_id") {
                ("find_and_tap".into(), json!({"element_id": id}))
            } else if let Some(r) = get_str("ref") {
                ("tap".into(), json!({"ref": r}))
            } else {
                let x = a.get("x").and_then(|v| v.as_f64()).ok_or("phone_tap 缺 x/y 或 element_id")?;
                let y = a.get("y").and_then(|v| v.as_f64()).ok_or("phone_tap 缺 x/y 或 element_id")?;
                ("tap".into(), json!({"x": x, "y": y}))
            }
        }
        "phone_swipe" => {
            let dir = get_str("direction").unwrap_or("up");
            let mut p = json!({"direction": dir});
            if let Some(d) = a.get("distance") { p["distance"] = d.clone(); }
            ("swipe".into(), p)
        }
        "phone_type" => {
            let text = a.get("text").and_then(|v| v.as_str()).ok_or("phone_type 缺 text")?;
            ("type".into(), json!({"text": text}))
        }
        "phone_open_app" => {
            let id = get_str("bundle_id").ok_or("phone_open_app 缺 bundle_id（先用 intent 说明 App 名并给出 bundle_id）")?;
            ("launch_app".into(), json!({"bundle_id": id}))
        }
        "phone_open_url" => {
            let url = get_str("url").ok_or("phone_open_url 缺 url")?;
            ("open_url".into(), json!({"url": url}))
        }
        "phone_home" => ("home".into(), json!({})),
        other => return Err(format!("未知手机工具 {other}")),
    })
}


/// 工具结果截断：按字符截，不许字节 truncate——page_source 是
/// 中文元素树 JSON，字节 6000 大概率切在汉字中间，String::truncate
/// 直接 panic，整轮执行静默死亡（真机 GLM read 后 type 没落地）。
pub fn truncate_tool_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("…（已截断）");
    out
}

/// 截图 b64 清洗：剥 data: 前缀与折行空白。源头清洗保证
/// 回喂成员与缓存成图片消息两份都可用（此前只有缓存那份洗）。
pub fn clean_screenshot_b64(raw: &str) -> String {
    let t = raw.trim();
    let body = t
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| t.strip_prefix("data:image/png;base64,"))
        .unwrap_or(t);
    body.chars().filter(|c| !c.is_whitespace()).collect()
}

pub struct PhoneToolOutput {
    pub text: String,
    pub screenshot_jpeg_b64: Option<String>,
}

pub async fn execute_phone_tool(
    app: &tauri::AppHandle,
    action: &PhoneAction,
) -> Result<PhoneToolOutput, String> {
    // phone_type 带 element_id/ref/x/y 时先 tap 聚焦再输入：
    // iCTRL type 是往当前焦点打字，无焦点（键盘未起）会成功
    // 返回却没落地。聚焦失败直接报错回喂，不假装输入成功。
    if action.tool == "phone_type" {
        let a = &action.args;
        let has_focus_target = a.get("element_id").and_then(|v| v.as_str()).is_some_and(|v| !v.trim().is_empty())
            || a.get("ref").and_then(|v| v.as_str()).is_some_and(|v| !v.trim().is_empty())
            || (a.get("x").is_some() && a.get("y").is_some());
        if has_focus_target {
            let tap = PhoneAction {
                tool: "phone_tap".into(),
                args: action.args.clone(),
                intent: action.intent.clone(),
            };
            let (tap_method, tap_params) = phone_tool_rpc(&tap)?;
            rpc_call(app, &tap_method, tap_params)
                .await
                .map_err(|e| format!("输入前点击聚焦失败：{e}"))?;
            tokio::time::sleep(Duration::from_millis(450)).await;
        }
    }
    let (method, params) = phone_tool_rpc(action)?;
    let mut result = rpc_call(app, &method, params).await?;
    let mut shot = None;
    if method == "screenshot" {
        if let Some(obj) = result.as_object_mut() {
            if let Some(data) = obj.remove("data") {
                shot = data.as_str().map(clean_screenshot_b64).filter(|s| !s.is_empty());
            }
        }
    }
    let text = serde_json::to_string(&result).unwrap_or_else(|_| "null".into());
    Ok(PhoneToolOutput {
        text: truncate_tool_text(&text, 6000),
        screenshot_jpeg_b64: shot,
    })
}

pub fn build_phone_control_prompt() -> String {
    "[手机控制协议·最高优先级]\n\
你已连接用户授权的「舰队手机控制器」（本机 iCTRL），你真的能截图、读屏幕、点击、滑动、输入、打开 App。\
用户要求截图/看屏幕/操作手机时，必须直接输出 ```fleet-phone 代码块调用工具，\
禁止回复「没法截图」「无法直接截取」「请按电源键」之类拒绝话术——那是错的，工具就在你手里。\
例：用户说「截个图」，你只输出 ```fleet-phone\n{\"tool\":\"phone_screenshot\",\"intent\":\"截图给用户看\",\"args\":{}}\n```\
系统自动执行并把结果/截图回传给你继续；普通问答勿输出。坐标为屏幕 point（读屏幕返回的坐标）。\
先读后动：操作前先 phone_read_screen 看清界面，再点击。输入文字固定套路：先 phone_read_screen 找到输入框，再输出 phone_type 并在 args 里带 element_id（输入框文字/占位符，系统会先点它聚焦再输入），输入后必须再 phone_read_screen 验证文字真的进去了，没进去就重试或如实报告，不许假装成功。\n\
格式：```fleet-phone\n{\"tool\":\"工具名\",\"intent\":\"这一步做什么（人话）\",\"args\":{参数}}\n```\n\
可用工具：\n\
- phone_read_screen: {} — 读当前界面元素树（优先）\n\
- phone_screen_text: {} — OCR 读屏幕文字\n\
- phone_screenshot: {} — 截图\n\
- phone_find_element: {\"element_id\":\"元素文字\"}\n\
- phone_tap: {\"element_id\":\"按钮文字\"} 或 {\"x\":100,\"y\":200}\n\
- phone_swipe: {\"direction\":\"up|down|left|right\",\"distance\":300}\n\
- phone_type: {\"text\":\"要输入的文字\",\"element_id\":\"输入框文字\"}（element_id 必带，先聚焦后输入）\n\
- phone_open_app: {\"bundle_id\":\"com.example.app\"}\n\
- phone_open_url: {\"url\":\"https://...\"}\n\
- phone_home: {}\n\
敏感动作（付款、删除、发消息、输入密码/验证码）执行前系统会弹窗请用户确认；\
intent 必须如实写明，不得隐瞒。密码和验证码永远由用户自己输入，不要索要或代填。".to_string()
}

#[cfg(test)]
mod phone_action_tests {
    use super::*;

    #[test]
    fn parse_explicit_and_array_and_ignore_plain_json() {
        let reply = "好的\n```fleet-phone\n[{\"tool\":\"phone_read_screen\",\"intent\":\"看界面\",\"args\":{}},{\"tool\":\"phone_tap\",\"args\":{\"element_id\":\"设置\"}}]\n```\n```json\n{\"tool\":\"desktop_mouse\",\"args\":{}}\n```";
        let acts = parse_phone_action_blocks(reply);
        assert_eq!(acts.len(), 2);
        assert_eq!(acts[0].tool, "phone_read_screen");
        assert_eq!(acts[1].args["element_id"], "设置");
        assert!(parse_phone_action_blocks("普通回复").is_empty());
    }

    #[test]
    fn clean_screenshot_b64_strips_prefix_and_wrapping() {
        assert_eq!(clean_screenshot_b64("data:image/jpeg;base64,ab\ncd "), "abcd");
        assert_eq!(clean_screenshot_b64(" ab cd "), "abcd");
    }

    #[test]
    fn truncate_tool_text_never_panics_on_cjk_boundary() {
        // 真机 GLM：page_source 中文元素树 >6000 字节，旧字节
        // truncate(6000) 切在汉字中间 panic，read 后 type 没落地。
        let tree = format!("{{\"elements\":[{}]}}", "\"输入框你好舰队\"".repeat(800));
        assert!(tree.len() > 6000);
        let out = truncate_tool_text(&tree, 6000);
        assert!(out.ends_with("…（已截断）"));
        assert_eq!(out.chars().count(), 6000 + "…（已截断）".chars().count());
        assert_eq!(truncate_tool_text("短", 6000), "短");
    }

    #[test]
    fn parse_flat_args_stringified_args_and_tag_variants() {
        // 平铺参数（无 args 包裹）
        let acts = parse_phone_action_blocks(
            "```fleet-phone\n{\"tool\":\"phone_type\",\"text\":\"你好\",\"element_id\":\"输入消息\"}\n```",
        );
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].args["text"], "你好");
        assert_eq!(acts[0].args["element_id"], "输入消息");
        // args 字符串化 JSON
        let acts = parse_phone_action_blocks(
            "```fleet_phone\n{\"tool\":\"phone_type\",\"args\":\"{\\\"text\\\":\\\"你好\\\"}\"}\n```",
        );
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].args["text"], "你好");
        // 同行 JSON
        let acts = parse_phone_action_blocks(
            "先读屏 ```fleet-phone {\"tool\":\"phone_read_screen\",\"args\":{}}``` 然后输入",
        );
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].tool, "phone_read_screen");
        // 多块顺序保留：read 在前、type 在后
        let acts = parse_phone_action_blocks(
            "```fleet-phone\n{\"tool\":\"phone_read_screen\",\"args\":{}}\n```\n```fleet-phone\n{\"tool\":\"phone_type\",\"args\":{\"text\":\"你好\",\"element_id\":\"输入消息\"}}\n```",
        );
        assert_eq!(acts.len(), 2);
        assert_eq!(acts[0].tool, "phone_read_screen");
        assert_eq!(acts[1].tool, "phone_type");
    }

    #[test]
    fn sensitive_classification() {
        let mk = |tool: &str, intent: &str, args: Value| PhoneAction {
            tool: tool.into(), intent: intent.into(), args,
        };
        assert_eq!(classify_phone_risk(&mk("phone_screenshot", "", json!({}))), PhoneRisk::ReadOnly);
        assert_eq!(classify_phone_risk(&mk("phone_tap", "点确认付款", json!({"element_id":"确认"}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_tap", "删除这条记录", json!({}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_type", "输入验证码", json!({"text":"123456"}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_type", "", json!({"text":"654321"}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_type", "搜索关键词", json!({"text":"舰队"}))), PhoneRisk::Gui);
        assert_eq!(classify_phone_risk(&mk("phone_tap", "点发送按钮发消息", json!({}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_open_url", "", json!({"url":"tel:10086"}))), PhoneRisk::Sensitive);
        assert_eq!(classify_phone_risk(&mk("phone_swipe", "上滑", json!({"direction":"up"}))), PhoneRisk::Gui);
    }

    #[test]
    fn rpc_mapping_and_validation() {
        let tap = PhoneAction { tool: "phone_tap".into(), intent: "".into(), args: json!({"element_id":"确定"}) };
        assert_eq!(phone_tool_rpc(&tap).unwrap().0, "find_and_tap");
        let bad = PhoneAction { tool: "phone_tap".into(), intent: "".into(), args: json!({}) };
        assert!(phone_tool_rpc(&bad).is_err());
        let unknown = PhoneAction { tool: "phone_shell".into(), intent: "".into(), args: json!({}) };
        assert!(phone_tool_rpc(&unknown).is_err());
        let open = PhoneAction { tool: "phone_open_app".into(), intent: "".into(), args: json!({"bundle_id":"com.apple.Preferences"}) };
        assert_eq!(phone_tool_rpc(&open).unwrap(), ("launch_app".into(), json!({"bundle_id":"com.apple.Preferences"})));
    }

    #[test]
    fn prompt_forbids_refusal_and_gives_screenshot_example() {
        let p = build_phone_control_prompt();
        assert!(p.contains("禁止回复「没法截图」"));
        assert!(p.contains("phone_screenshot"));
        assert!(p.contains("截个图"));
    }
}
