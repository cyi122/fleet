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
