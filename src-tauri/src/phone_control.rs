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
    crate::platform::new_reqwest_client_builder()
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
        "phone_read_screen" => {
            let mut p = json!({"visible_only":true,"max_children":50});
            if let Some(f) = a.get("filter") { p["filter"] = f.clone(); }
            if let Some(v) = a.get("visible_only") { p["visible_only"] = v.clone(); }
            ("page_source".into(), p)
        }
        "phone_screen_text" => {
            let mut p = json!({});
            if let Some(id) = get_str("element_id") { p["element_id"] = json!(id); }
            ("screen_text".into(), p)
        }
        "phone_find_element" => {
            let id = get_str("element_id").ok_or("phone_find_element 缺 element_id")?;
            let mut p = json!({"element_id": id});
            if let Some(m) = get_str("match") { p["match"] = json!(m); }
            if let Some(t) = get_str("element_type") { p["element_type"] = json!(t); }
            ("find_element".into(), p)
        }
        "phone_tap" => {
            if let Some(id) = get_str("element_id") {
                // 单调用兜底映射；execute 实际走 find_element
                // exact→contains→tap{ref}（见 tap_element_id）。
                // find_and_tap 默认 exact，占位符/带图标文案常对不上。
                ("find_and_tap".into(), json!({"element_id": id, "match": "contains"}))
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
        "phone_type" => ("type".into(), type_rpc_params(action)?),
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

fn arg_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

/// iCTRL `type` 参数（协议见 iCTRL RPCMethod.swift）：text 必填，
/// x/y = 输入前先点该坐标聚焦，clear = 先清空，submit = 附带
/// 回车，via:"keyboard" = 点软键盘逐字输入（自绘聊天栏丢焦点时
/// 的正道）。旧映射只发 {text}，成员给了 x/y/clear/submit 全被
/// 丢掉——给了坐标也不聚焦，是「没落地」的一条根因。
pub fn type_rpc_params(action: &PhoneAction) -> Result<Value, String> {
    let a = &action.args;
    let text = a.get("text").and_then(|v| v.as_str()).ok_or("phone_type 缺 text")?;
    let clear = a.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
    if text.is_empty() && !clear {
        return Err("phone_type 缺 text".into());
    }
    let mut p = json!({ "text": text });
    if clear {
        p["clear"] = json!(true);
    }
    if a.get("submit").and_then(|v| v.as_bool()).unwrap_or(false) {
        p["submit"] = json!(true);
    }
    if let Some(via) = arg_str(a, "via") {
        p["via"] = json!(via);
    }
    // element_id/ref 聚焦由 execute 先 tap 完成，不进 type 参数；
    // 只有纯坐标时把 x/y 交给 iCTRL 原生「先点后打」。
    if arg_str(a, "element_id").is_none() && arg_str(a, "ref").is_none() {
        if let (Some(x), Some(y)) = (
            a.get("x").and_then(|v| v.as_f64()),
            a.get("y").and_then(|v| v.as_f64()),
        ) {
            p["x"] = json!(x);
            p["y"] = json!(y);
        }
    }
    Ok(p)
}

/// iCTRL type 无焦点时不报错：synthesize 成功就回 message:"Typed: …"
/// 只在 warning 里 advisory 提示「Could not confirm a focused text
/// field」。旧逻辑把这当成功回喂，成员以为输入了——假成功根因。
/// 措辞随 iCTRL 版本会变（官方 schema 只承诺 warning 存在），按
/// focused/keyboard 关键词认，不绑死整句；输入法改字类 warning
/// （如大小写丢失）不含这两个词，不会误触发重试。
fn type_warning_unconfirmed(result: &Value) -> bool {
    result
        .get("warning")
        .and_then(|v| v.as_str())
        .is_some_and(|w| {
            let w = w.to_lowercase();
            w.contains("focused") || w.contains("keyboard")
        })
}

fn normalize_for_match(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

/// screen_text(OCR) 结果里是否读到 needle（去空白后子串匹配，
/// 容忍 OCR 把一句话拆成多个 text box）。
fn screen_text_contains(result: &Value, needle: &str) -> bool {
    let want = normalize_for_match(needle);
    if want.is_empty() {
        return false;
    }
    let Some(items) = result.get("items").and_then(|v| v.as_array()) else {
        return false;
    };
    let joined: String = items
        .iter()
        .filter_map(|it| it.get("label").and_then(|v| v.as_str()))
        .map(normalize_for_match)
        .collect();
    joined.contains(&want)
}

type RpcFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send>>;
type RpcFn<'a> = &'a mut (dyn FnMut(String, Value) -> RpcFuture + Send);

/// 按 element_id 点击：find_element exact → contains → tap{ref}
/// （iCTRL 官方推荐路径，ref 重解析活元素）。旧逻辑 find_and_tap
/// 默认 exact：占位符文案与无障碍 label 差一点就找不到/点错，
/// 且合成点击在 SwiftUI 自绘界面上可能报成功却没落点。
/// 找不到直接 Err，绝不盲点盲打。
async fn tap_element_id(rpc: RpcFn<'_>, element_id: &str) -> Result<Value, String> {
    let found = match rpc("find_element".into(), json!({"element_id": element_id})).await {
        Ok(v) => v,
        Err(exact_err) => rpc(
            "find_element".into(),
            json!({"element_id": element_id, "match": "contains"}),
        )
        .await
        .map_err(|contains_err| {
            format!("找不到元素「{element_id}」（精确与包含匹配都失败）：{contains_err}；精确匹配错误：{exact_err}")
        })?,
    };
    tap_found_element(&mut *rpc, &found).await?;
    Ok(found)
}

async fn tap_found_element(rpc: RpcFn<'_>, found: &Value) -> Result<(), String> {
    if let Some(r) = found.get("ref").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
        rpc("tap".into(), json!({"ref": r})).await.map(|_| ())
    } else if let (Some(x), Some(y)) = (
        found.get("center_x").and_then(|v| v.as_f64()),
        found.get("center_y").and_then(|v| v.as_f64()),
    ) {
        rpc("tap".into(), json!({"x": x, "y": y})).await.map(|_| ())
    } else {
        Err("找到元素但没有 ref/坐标，无法点击".into())
    }
}

/// 回读验证：OCR 屏幕上是否已有这段文字。None = 验证不了
/// （RPC 失败/文字太短 OCR 不可靠），与「确认没有」严格区分。
async fn verify_text_on_screen(rpc: RpcFn<'_>, text: &str) -> Option<bool> {
    if text.trim().chars().count() < 2 {
        return None;
    }
    // 不带 element_id：iCTRL 的 element_id 是服务端单盒子串过滤，
    // 输入文字被 OCR 拆成多个 text box（如「你」「好」）时过滤
    // 直接返回空，本地拼接匹配永远等不到——回读假阴性会误判
    // 未落地、诱发重复输入。全量 OCR 成本相同（服务端先 OCR
    // 再过滤），items 只含目标 App 文字、系统横幅在 overlay_text。
    match rpc("screen_text".into(), json!({})).await {
        Ok(result) => Some(screen_text_contains(&result, text)),
        Err(_) => None,
    }
}

async fn execute_phone_type(
    rpc: RpcFn<'_>,
    action: &PhoneAction,
    focus_wait: Duration,
) -> Result<PhoneToolOutput, String> {
    let a = &action.args;
    let text = a.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let params = type_rpc_params(action)?;
    let submit = params.get("submit").and_then(|v| v.as_bool()).unwrap_or(false);
    let via_keyboard_already =
        params.get("via").and_then(|v| v.as_str()) == Some("keyboard");

    // 聚焦：element_id/ref 先 tap；纯坐标已进 type 参数由 iCTRL
    // 原生先点后打；什么都没带则假设上一动作已聚焦（靠下面的
    // warning+回读兜底，不再假成功）。
    let mut found: Option<Value> = None;
    let mut focus_ref: Option<String> = None;
    if let Some(id) = arg_str(a, "element_id") {
        found = Some(
            tap_element_id(&mut *rpc, id)
                .await
                .map_err(|e| format!("输入前点击聚焦失败，未输入任何文字：{e}"))?,
        );
        tokio::time::sleep(focus_wait).await;
    } else if let Some(r) = arg_str(a, "ref") {
        rpc("tap".into(), json!({"ref": r}))
            .await
            .map_err(|e| format!("输入前点击聚焦失败，未输入任何文字：{e}"))?;
        focus_ref = Some(r.to_string());
        tokio::time::sleep(focus_wait).await;
    }

    // 输入前先看屏幕上是否已有相同文字（聊天记录/用户原话里常有），
    // 有则回读验证只能算「无法独立确认」，不许拿它当落地证据。
    let pre_present = if submit {
        None
    } else {
        verify_text_on_screen(&mut *rpc, &text).await
    };

    let result = rpc("type".into(), params.clone()).await?;
    let unconfirmed = type_warning_unconfirmed(&result);
    let raw = serde_json::to_string(&result).unwrap_or_else(|_| "null".into());

    if submit {
        // 已回车发送，文字离开输入框，回读无意义；warning 仍如实标注。
        let note = if unconfirmed {
            "\n[输入验证] iCTRL 未能确认输入框焦点，文字可能没落地就回车了；请读屏确认，不要盲目重发。"
        } else {
            "\n[输入验证] 已输入并回车（submit），请读屏确认发送结果。"
        };
        return Ok(PhoneToolOutput {
            text: truncate_tool_text(&format!("{raw}{note}"), 6000),
            screenshot_jpeg_b64: None,
        });
    }

    let post_present = verify_text_on_screen(&mut *rpc, &text).await;
    let note = match (pre_present, post_present, unconfirmed) {
        (Some(true), Some(true), false) => {
            "\n[输入验证] 屏幕上输入前已有相同文字，无法独立确认本次落地；请读屏核对输入框内容，不要盲目重输。"
        }
        (Some(true), Some(true), true) => {
            "\n[输入验证] iCTRL 未能确认焦点且屏幕上原有相同文字，本次是否落地无法确认；请截图核对输入框，不要盲目重输。"
        }
        (_, Some(true), _) => {
            return Ok(PhoneToolOutput {
                text: truncate_tool_text(
                    &format!("{raw}\n[输入验证] 已回读到输入文字，确认落地。"),
                    6000,
                ),
                screenshot_jpeg_b64: None,
            });
        }
        (_, Some(false), false) => {
            // iCTRL 报成功、键盘在场，但 OCR 没读到：可能被遮罩/
            // 密码点/滚动出屏。自动重输会打两遍，只如实标注。
            "\n[输入验证] iCTRL 报成功但回读没看到文字，未自动重输（防重复输入）；请截图或读屏确认输入框内容后再决定。"
        }
        (_, None, true) => {
            "\n[输入验证] iCTRL 未能确认输入框焦点且回读验证不可用，文字可能没落地；请截图确认，不要盲目重输。"
        }
        (_, None, false) => "",
        (_, Some(false), true) => {
            // 无焦点假成功的典型形态：键盘没起、文字不在屏上。
            // 重新聚焦后改走软键盘逐字输入重试一次（自绘聊天栏
            // 丢焦点时 iCTRL 官方正道）；已是 keyboard 方式则不再重试。
            if via_keyboard_already {
                return Err(format!(
                    "输入未落地：iCTRL 未能确认输入框焦点，回读也没看到「{text}」（软键盘方式已试过）。请先读屏找到输入框，带 element_id 或坐标重试。iCTRL 原始结果：{raw}"
                ));
            }
            // 重新聚焦：element_id 的 ref 可能已失效，失败退坐标点；
            // ref 聚焦的重新 tap ref。聚焦全失败就报错，绝不盲打
            // 软键盘（旧逻辑吞掉坐标 tap 的失败照样重试输入）。
            // 纯坐标聚焦时 x/y 还在 retry_params 里，由 iCTRL 原生
            // 先点后打；什么都没带则靠软键盘本身（键盘没起会报错）。
            let refocus: Result<(), String> = if let Some(f) = &found {
                match tap_found_element(&mut *rpc, f).await {
                    Ok(()) => Ok(()),
                    Err(ref_err) => {
                        if let (Some(x), Some(y)) = (
                            f.get("center_x").and_then(|v| v.as_f64()),
                            f.get("center_y").and_then(|v| v.as_f64()),
                        ) {
                            rpc("tap".into(), json!({"x": x, "y": y}))
                                .await
                                .map(|_| ())
                                .map_err(|coord_err| {
                                    format!("ref 点击失败（{ref_err}），坐标点击也失败（{coord_err}）")
                                })
                        } else {
                            Err(ref_err)
                        }
                    }
                }
            } else if let Some(r) = &focus_ref {
                rpc("tap".into(), json!({"ref": r})).await.map(|_| ())
            } else {
                Ok(())
            };
            if let Err(e) = refocus {
                return Err(format!(
                    "输入未落地且重新聚焦失败，未再输入任何文字：{e}。请先读屏找到输入框，带 element_id 或坐标重试。iCTRL 原始结果：{raw}"
                ));
            }
            if found.is_some() || focus_ref.is_some() {
                tokio::time::sleep(focus_wait).await;
            }
            let mut retry_params = params.clone();
            retry_params["via"] = json!("keyboard");
            // clear 与 via:keyboard 互斥（iCTRL 会报错），重试去掉。
            if let Some(obj) = retry_params.as_object_mut() {
                obj.remove("clear");
            }
            let retry_result = rpc("type".into(), retry_params).await.map_err(|e| {
                format!("输入未落地且软键盘重试失败：{e}。请读屏确认输入框状态后再试，不要盲目重发。")
            })?;
            let retry_raw =
                serde_json::to_string(&retry_result).unwrap_or_else(|_| "null".into());
            match verify_text_on_screen(&mut *rpc, &text).await {
                Some(true) => {
                    // 输入前屏幕已有同文时回读到也不能算独立证据，
                    // 但文字确实在屏上，不许误报「仍未回读到」诱发重输。
                    let note = if pre_present == Some(true) {
                        "[输入验证] 首次输入未落地，已重新聚焦并用软键盘重试；屏幕上原有相同文字，无法独立确认本次落地，请读屏核对输入框，不要盲目重输。"
                    } else {
                        "[输入验证] 首次输入未落地，已重新聚焦并用软键盘重试，回读确认文字已落地。"
                    };
                    return Ok(PhoneToolOutput {
                        text: truncate_tool_text(&format!("{retry_raw}\n{note}"), 6000),
                        screenshot_jpeg_b64: None,
                    });
                }
                _ => {
                    return Err(format!(
                        "输入未落地：首次 iCTRL 未能确认焦点、回读无文字，软键盘重试后仍未回读到「{text}」。请先读屏找到输入框（带 element_id 或坐标）再重试，不要盲目重发。重试结果：{retry_raw}"
                    ));
                }
            }
        }
    };
    Ok(PhoneToolOutput {
        text: truncate_tool_text(&format!("{raw}{note}"), 6000),
        screenshot_jpeg_b64: None,
    })
}

async fn execute_phone_tool_with(
    action: &PhoneAction,
    focus_wait: Duration,
    rpc: RpcFn<'_>,
) -> Result<PhoneToolOutput, String> {
    if action.tool == "phone_type" {
        return execute_phone_type(&mut *rpc, action, focus_wait).await;
    }
    if action.tool == "phone_tap" {
        if let Some(id) = arg_str(&action.args, "element_id") {
            let found = tap_element_id(&mut *rpc, id).await?;
            let label = found.get("label").and_then(|v| v.as_str()).unwrap_or(id);
            return Ok(PhoneToolOutput {
                text: truncate_tool_text(
                    &format!("已点击「{label}」：{}", serde_json::to_string(&found).unwrap_or_default()),
                    6000,
                ),
                screenshot_jpeg_b64: None,
            });
        }
    }
    let (method, params) = phone_tool_rpc(action)?;
    let mut result = rpc(method.clone(), params).await?;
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

pub async fn execute_phone_tool(
    app: &tauri::AppHandle,
    action: &PhoneAction,
) -> Result<PhoneToolOutput, String> {
    let app_owned = app.clone();
    let mut rpc = move |method: String, params: Value| -> RpcFuture {
        let app = app_owned.clone();
        Box::pin(async move { rpc_call(&app, &method, params).await })
    };
    execute_phone_tool_with(action, Duration::from_millis(450), &mut rpc).await
}

pub fn build_phone_control_prompt() -> String {
    "[手机控制协议·最高优先级]\n\
你已连接用户授权的「舰队手机控制器」（本机 iCTRL），你真的能截图、读屏幕、点击、滑动、输入、打开 App。\
用户要求截图/看屏幕/操作手机时，必须直接输出 ```fleet-phone 代码块调用工具，\
禁止回复「没法截图」「无法直接截取」「请按电源键」之类拒绝话术——那是错的，工具就在你手里。\
例：用户说「截个图」，你只输出 ```fleet-phone\n{\"tool\":\"phone_screenshot\",\"intent\":\"截图给用户看\",\"args\":{}}\n```\
系统自动执行并把结果/截图回传给你继续；普通问答勿输出。坐标为屏幕 point（读屏幕返回的坐标）。\
先读后动：操作前先 phone_read_screen 看清界面，再点击。输入文字固定套路：先 phone_read_screen 找到输入框，再输出 phone_type 并在 args 里带 element_id（输入框文字/占位符，系统会先点它聚焦再输入并自动回读验证；验证不过系统会自己重试一次并如实报错）。看到「输入验证」标注未确认时，先截图/读屏核对，不要盲目重输同一段文字（会打两遍）。\n\
格式：```fleet-phone\n{\"tool\":\"工具名\",\"intent\":\"这一步做什么（人话）\",\"args\":{参数}}\n```\n\
可用工具：\n\
- phone_read_screen: {} — 读当前界面元素树（优先）\n\
- phone_screen_text: {} — OCR 读屏幕文字\n\
- phone_screenshot: {} — 截图\n\
- phone_find_element: {\"element_id\":\"元素文字\"}\n\
- phone_tap: {\"element_id\":\"按钮文字\"} 或 {\"x\":100,\"y\":200}\n\
- phone_swipe: {\"direction\":\"up|down|left|right\",\"distance\":300}\n\
- phone_type: {\"text\":\"要输入的文字\",\"element_id\":\"输入框文字\"}（element_id 必带，先聚焦后输入；也可用 x/y 坐标聚焦；可选 clear:true 先清空、submit:true 输入后回车、via:\"keyboard\" 点软键盘逐字输入）\n\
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
        assert_eq!(
            phone_tool_rpc(&tap).unwrap(),
            ("find_and_tap".into(), json!({"element_id":"确定","match":"contains"}))
        );
        let bad = PhoneAction { tool: "phone_tap".into(), intent: "".into(), args: json!({}) };
        assert!(phone_tool_rpc(&bad).is_err());
        let unknown = PhoneAction { tool: "phone_shell".into(), intent: "".into(), args: json!({}) };
        assert!(phone_tool_rpc(&unknown).is_err());
        let open = PhoneAction { tool: "phone_open_app".into(), intent: "".into(), args: json!({"bundle_id":"com.apple.Preferences"}) };
        assert_eq!(phone_tool_rpc(&open).unwrap(), ("launch_app".into(), json!({"bundle_id":"com.apple.Preferences"})));
    }

    #[test]
    fn type_params_pass_through_focus_and_flags() {
        // 坐标聚焦/clear/submit/via 必须进 iCTRL type 参数，
        // 旧映射只发 text，成员给了坐标也不聚焦。
        let act = PhoneAction {
            tool: "phone_type".into(), intent: "".into(),
            args: json!({"text":"你好","x":100,"y":700,"clear":true,"submit":true}),
        };
        assert_eq!(
            type_rpc_params(&act).unwrap(),
            json!({"text":"你好","clear":true,"submit":true,"x":100.0,"y":700.0})
        );
        // element_id 聚焦由 execute 先 tap，坐标不进 type 参数
        let act = PhoneAction {
            tool: "phone_type".into(), intent: "".into(),
            args: json!({"text":"你好","element_id":"输入消息","x":100,"y":700}),
        };
        assert_eq!(type_rpc_params(&act).unwrap(), json!({"text":"你好"}));
        let empty = PhoneAction {
            tool: "phone_type".into(), intent: "".into(), args: json!({"text":""}),
        };
        assert!(type_rpc_params(&empty).is_err());
    }

    /// 脚本化假 iCTRL：按序返回预置结果并记录调用序列。
    struct FakeRpc {
        script: std::collections::VecDeque<Result<Value, String>>,
        calls: Vec<(String, Value)>,
    }

    impl FakeRpc {
        fn new(script: Vec<Result<Value, String>>) -> Self {
            Self { script: script.into(), calls: Vec::new() }
        }
        fn methods(&self) -> Vec<&str> {
            self.calls.iter().map(|(m, _)| m.as_str()).collect()
        }
    }

    async fn run_fake(
        action: &PhoneAction,
        fake: &mut FakeRpc,
    ) -> Result<PhoneToolOutput, String> {
        let script = std::sync::Arc::new(std::sync::Mutex::new(std::mem::take(&mut fake.script)));
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (s2, c2) = (script.clone(), calls.clone());
        let mut rpc = move |method: String, params: Value| -> RpcFuture {
            c2.lock().unwrap().push((method, params));
            let next = s2.lock().unwrap().pop_front()
                .unwrap_or_else(|| Err("fake rpc script exhausted".into()));
            Box::pin(async move { next })
        };
        let out = execute_phone_tool_with(action, Duration::ZERO, &mut rpc).await;
        fake.calls = calls.lock().unwrap().clone();
        out
    }

    fn type_action(args: Value) -> PhoneAction {
        PhoneAction { tool: "phone_type".into(), intent: "输入".into(), args }
    }

    fn ocr(items: &[&str]) -> Result<Value, String> {
        Ok(json!({"count": items.len(), "items": items.iter().map(|l| json!({"label": l})).collect::<Vec<_>>()}))
    }

    const UNCONFIRMED_WARNING: &str = "Could not confirm a focused text field / visible keyboard (detection can't see all keyboards). VERIFY BEFORE RETRYING";

    #[tokio::test]
    async fn type_with_element_id_focuses_contains_fallback_and_verifies() {
        // exact 找不到（占位符与 label 不完全一致）→ contains 找到
        // → tap ref 聚焦 → type → 回读确认落地。
        let mut fake = FakeRpc::new(vec![
            Err("no element matching '输入消息'".into()),
            Ok(json!({"exists":true,"ref":"r1","label":"输入消息…","is_text_input":true,"center_x":200.0,"center_y":700.0})),
            Ok(json!({"message":"Tapped"})),
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好"})),
            ocr(&["你好", "发送"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好","element_id":"输入消息"})), &mut fake)
            .await.expect("type should land");
        assert!(out.text.contains("确认落地"), "got: {}", out.text);
        assert_eq!(
            fake.methods(),
            ["find_element", "find_element", "tap", "screen_text", "type", "screen_text"]
        );
        assert_eq!(fake.calls[1].1["match"], "contains");
        assert_eq!(fake.calls[2].1["ref"], "r1");
    }

    #[tokio::test]
    async fn type_missing_input_box_never_types_blind() {
        let mut fake = FakeRpc::new(vec![
            Err("no element".into()),
            Err("no element contains".into()),
        ]);
        let err = run_fake(&type_action(json!({"text":"你好","element_id":"不存在的框"})), &mut fake)
            .await.err().expect("must fail honestly");
        assert!(err.contains("未输入任何文字"), "got: {err}");
        assert!(!fake.methods().contains(&"type"), "聚焦失败绝不盲打: {:?}", fake.methods());
    }

    #[tokio::test]
    async fn type_unconfirmed_warning_retries_via_keyboard_once() {
        // 无 element_id、无焦点：iCTRL 报 Typed 但 warning 未确认
        // 焦点且回读无文字 = 假成功。重新走软键盘重试并验证。
        let mut fake = FakeRpc::new(vec![
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好","via":"keyboard"})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("retry should land");
        assert!(out.text.contains("软键盘重试"), "got: {}", out.text);
        let type_calls: Vec<&Value> = fake.calls.iter()
            .filter(|(m, _)| m == "type").map(|(_, p)| p).collect();
        assert_eq!(type_calls.len(), 2);
        assert_eq!(type_calls[1]["via"], "keyboard");
    }

    #[tokio::test]
    async fn type_still_missing_after_retry_reports_failure() {
        let mut fake = FakeRpc::new(vec![
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","via":"keyboard"})),
            ocr(&[]),
        ]);
        let err = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.err().expect("must not fake success");
        assert!(err.contains("输入未落地"), "got: {err}");
    }

    #[tokio::test]
    async fn type_success_without_warning_but_ocr_miss_does_not_retype() {
        // 键盘在场、iCTRL 报成功但 OCR 没读到（遮罩/密码点）：
        // 不自动重输防打两遍，如实标注未确认。
        let mut fake = FakeRpc::new(vec![
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好"})),
            ocr(&[]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("should return with unverified note");
        assert!(out.text.contains("未自动重输"), "got: {}", out.text);
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
    }

    #[tokio::test]
    async fn type_preexisting_text_is_not_claimed_as_verified() {
        // 屏幕上原有「你好」（如用户原话气泡）：回读到也不能算
        // 本次落地证据。
        let mut fake = FakeRpc::new(vec![
            ocr(&["你好"]),
            Ok(json!({"message":"Typed: 你好"})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("ok with inconclusive note");
        assert!(out.text.contains("无法独立确认"), "got: {}", out.text);
        assert!(!out.text.contains("确认落地"), "got: {}", out.text);
    }

    #[tokio::test]
    async fn type_verify_uses_unfiltered_ocr_and_joins_split_boxes() {
        // iCTRL element_id 是服务端单盒子串过滤：文字被 OCR 拆成
        // 「你」「好」两盒时带过滤回读必空。必须全量 OCR 本地拼接。
        let mut fake = FakeRpc::new(vec![
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好"})),
            ocr(&["你", "好", "发送"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("split-box OCR should verify");
        assert!(out.text.contains("确认落地"), "got: {}", out.text);
        for (method, params) in &fake.calls {
            if method == "screen_text" {
                assert_eq!(*params, json!({}), "回读不许带 element_id 过滤");
            }
        }
    }

    #[tokio::test]
    async fn type_retry_refocus_failure_never_types_blind() {
        // 首次无焦点未落地；重新聚焦 ref 与坐标都失败时绝不盲打
        // 软键盘（旧逻辑吞掉坐标 tap 失败照样重试）。
        let mut fake = FakeRpc::new(vec![
            Ok(json!({"exists":true,"ref":"r1","label":"输入消息","center_x":200.0,"center_y":700.0})),
            Ok(json!({"message":"Tapped"})),
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&["发送"]),
            Err("ref stale".into()),
            Err("tap refused".into()),
        ]);
        let err = run_fake(
            &type_action(json!({"text":"你好","element_id":"输入消息"})),
            &mut fake,
        )
        .await
        .err()
        .expect("refocus failure must fail honestly");
        assert!(err.contains("重新聚焦失败"), "got: {err}");
        assert_eq!(
            fake.calls.iter().filter(|(m, _)| m == "type").count(),
            1,
            "聚焦失败绝不盲打: {:?}",
            fake.methods()
        );
    }

    #[tokio::test]
    async fn type_retry_refocuses_by_ref() {
        // ref 聚焦首次未落地：重试前重新 tap ref，再软键盘输入。
        let mut fake = FakeRpc::new(vec![
            Ok(json!({"message":"Tapped"})),
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&[]),
            Ok(json!({"message":"Tapped"})),
            Ok(json!({"message":"Typed: 你好","via":"keyboard"})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好","ref":"r7"})), &mut fake)
            .await.expect("ref refocus retry should land");
        assert!(out.text.contains("软键盘重试"), "got: {}", out.text);
        assert_eq!(
            fake.methods(),
            ["tap", "screen_text", "type", "screen_text", "tap", "type", "screen_text"]
        );
        assert_eq!(fake.calls[4].1["ref"], "r7");
    }

    #[tokio::test]
    async fn type_keyboard_already_unconfirmed_does_not_retry_again() {
        let mut fake = FakeRpc::new(vec![
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","via":"keyboard","warning":UNCONFIRMED_WARNING})),
            ocr(&[]),
        ]);
        let err = run_fake(
            &type_action(json!({"text":"你好","via":"keyboard"})),
            &mut fake,
        )
        .await
        .err()
        .expect("must not fake success or double-type");
        assert!(err.contains("输入未落地"), "got: {err}");
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
    }

    #[tokio::test]
    async fn type_submit_unconfirmed_warns_without_resend() {
        // submit 已回车：无焦点 warning 必须如实标注，不自动重发。
        let mut fake = FakeRpc::new(vec![
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好","submit":true})), &mut fake)
            .await.expect("submit returns with warning note");
        assert!(out.text.contains("可能没落地"), "got: {}", out.text);
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
    }

    #[tokio::test]
    async fn type_ocr_unavailable_or_single_char_never_retypes() {
        // 回读不可用（OCR 报错）+ 无焦点 warning：无法区分落地与
        // 未落地，不自动重输防打两遍，如实标注未确认。
        let mut fake = FakeRpc::new(vec![
            Err("ocr timeout".into()),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            Err("ocr timeout".into()),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("ok with unverified note");
        assert!(out.text.contains("可能没落地"), "got: {}", out.text);
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
        // 单字回读不可靠（<2 字不验证）：同理不重输、标注未确认。
        let mut fake = FakeRpc::new(vec![
            Ok(json!({"message":"Typed: 好","warning":UNCONFIRMED_WARNING})),
        ]);
        let out = run_fake(&type_action(json!({"text":"好"})), &mut fake)
            .await.expect("ok with unverified note");
        assert!(out.text.contains("可能没落地"), "got: {}", out.text);
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
    }

    #[tokio::test]
    async fn type_preexisting_unconfirmed_does_not_retry() {
        // 屏幕原有同文 + 无焦点 warning：回读到也分不清是谁的，
        // 不重试（防重复），标注无法确认。
        let mut fake = FakeRpc::new(vec![
            ocr(&["你好"]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("ok with inconclusive note");
        assert!(out.text.contains("无法确认"), "got: {}", out.text);
        assert_eq!(fake.calls.iter().filter(|(m, _)| m == "type").count(), 1);
    }

    #[tokio::test]
    async fn type_retry_after_preexisting_gone_reports_inconclusive_not_failure() {
        // 输入前有同文、输入后回读无（被清掉/滚走）+ 无焦点：
        // 软键盘重试后回读到文字，不许误报「仍未回读到」。
        let mut fake = FakeRpc::new(vec![
            ocr(&["你好"]),
            Ok(json!({"message":"Typed: 你好","warning":UNCONFIRMED_WARNING})),
            ocr(&["发送"]),
            Ok(json!({"message":"Typed: 你好","via":"keyboard"})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(&type_action(json!({"text":"你好"})), &mut fake)
            .await.expect("retry readback present must not be failure");
        assert!(out.text.contains("无法独立确认"), "got: {}", out.text);
    }

    #[tokio::test]
    async fn type_retry_drops_clear_keeps_coords_and_warning_wording_variant() {
        // clear 与 via:keyboard 互斥必须去掉；坐标聚焦保留给
        // iCTRL 先点后打；warning 措辞变体也要认出无焦点。
        let mut fake = FakeRpc::new(vec![
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","warning":"No focused keyboard could be confirmed"})),
            ocr(&[]),
            Ok(json!({"message":"Typed: 你好","via":"keyboard"})),
            ocr(&["你好"]),
        ]);
        let out = run_fake(
            &type_action(json!({"text":"你好","x":100,"y":700,"clear":true})),
            &mut fake,
        )
        .await
        .expect("retry should land");
        assert!(out.text.contains("软键盘重试"), "got: {}", out.text);
        let type_calls: Vec<&Value> = fake.calls.iter()
            .filter(|(m, _)| m == "type").map(|(_, p)| p).collect();
        assert_eq!(type_calls.len(), 2);
        assert_eq!(type_calls[1]["via"], "keyboard");
        assert!(type_calls[1].get("clear").is_none(), "clear 必须去掉: {}", type_calls[1]);
        assert_eq!(type_calls[1]["x"], 100.0);
        assert_eq!(type_calls[1]["y"], 700.0);
    }

    #[tokio::test]
    async fn tap_element_id_exact_miss_contains_hit() {
        let mut fake = FakeRpc::new(vec![
            Err("no element".into()),
            Ok(json!({"exists":true,"ref":"r9","label":"设置 > 通用","center_x":10.0,"center_y":20.0})),
            Ok(json!({"message":"Tapped"})),
        ]);
        let act = PhoneAction {
            tool: "phone_tap".into(), intent: "".into(), args: json!({"element_id":"设置"}),
        };
        let out = run_fake(&act, &mut fake).await.expect("tap ok");
        assert!(out.text.contains("已点击"), "got: {}", out.text);
        assert_eq!(fake.methods(), ["find_element", "find_element", "tap"]);
    }

    #[test]
    fn prompt_forbids_refusal_and_gives_screenshot_example() {
        let p = build_phone_control_prompt();
        assert!(p.contains("禁止回复「没法截图」"));
        assert!(p.contains("phone_screenshot"));
        assert!(p.contains("截个图"));
    }
}
