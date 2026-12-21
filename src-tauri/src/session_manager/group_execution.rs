use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StageMemberKind {
  Api,
  Protocol,
  Web,
}


pub(super) fn usage_limit_notice(member_label: &str, kind: &str, detail: &str) -> String {
  let what = match kind {
    "image" => "图片生成额度已达上限",
    "context" => "上下文/对话长度已达上限",
    "rate" => "请求过于频繁，被站点限流",
    "daily" => "今日使用额度已达上限",
    _ => "消息额度已达上限",
  };
  let advice = if kind == "context" {
    "建议新开群聊或换指挥官继续；原对话太长时等恢复也没用"
  } else {
    "建议换指挥官/换成员继续，或等额度恢复后再试"
  };
  let detail = detail.trim();
  if detail.is_empty() || detail == "HTTP 429" {
    format!("「{member_label}」{what}。{advice}。")
  } else {
    format!("「{member_label}」{what}。{advice}。（站点提示：{detail}）")
  }
}

// 气泡合并/去重/拆分统一走 crate::reply_capture（所有成员类型共用），
// 这里只保留旧名转发，避免调用点散落成员特判。
fn protocol_is_pure_link(text: &str) -> bool {
  crate::reply_capture::is_pure_link(text)
}

fn protocol_text_covered_by(existing: &[String], needle: &str) -> bool {
  crate::reply_capture::text_covered_by(existing, needle)
}

pub(super) fn protocol_followup_new_bubbles(
  existing: &[String],
  bubbles: &[(Option<String>, String)],
) -> Vec<(Option<String>, String)> {
  crate::reply_capture::followup_new_bubbles(existing, bubbles)
}

fn split_trailing_pure_link_bubble(text: &str) -> Option<(String, String)> {
  crate::reply_capture::split_trailing_pure_link_bubble(text)
}

/// 仅 context 上限才自动新开对话续答一次；额度/限流/图片等一律不重试。
pub(super) fn context_limit_should_retry(kind: &str, already_retried: bool) -> bool {
  kind == "context" && !already_retried
}

pub(super) fn format_context_recovery_prompt(
  recent: &[(String, String)],
  raw_user_content: &str,
  stage_instruction: Option<&str>,
) -> String {
  let mut lines = vec![
    "（系统说明：上一段群聊专属对话已达上下文上限，现已自动新开对话。以下为此前群聊的摘要性上下文，请承接语境直接继续回答，不要提及切换对话本身。）".to_string(),
  ];
  for (speaker, content) in recent.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev() {
    let snippet: String = content.trim().chars().take(500).collect();
    if !snippet.is_empty() {
      lines.push(format!("{speaker}：{snippet}"));
    }
  }
  if let Some(stage) = stage_instruction.map(str::trim).filter(|v| !v.is_empty()) {
    lines.push(format!("本轮任务要求：{}", stage.chars().take(1500).collect::<String>()));
  }
  lines.push(format!("用户本轮问题：{}", raw_user_content.trim()));
  lines.join("\n\n")
}

fn protocol_watcher_registry(
) -> &'static std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>> {
  static REG: std::sync::OnceLock<std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>> =
    std::sync::OnceLock::new();
  REG.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn fresh_web_entry_url(provider_id: &ProviderId, fallback: &str) -> String {
  match provider_id.as_str() {
    "chatgpt" | "codex" => "https://chatgpt.com/".to_string(),
    "claude" => "https://claude.ai/new".to_string(),
    "gemini" => "https://gemini.google.com/app".to_string(),
    "deepseek" => "https://chat.deepseek.com/".to_string(),
    "kimi" => "https://kimi.moonshot.cn/".to_string(),
    "qwen" => "https://www.qianwen.com/".to_string(),
    "grok" => "https://grok.com/".to_string(),
    _ => fallback.to_string(),
  }
}

fn urls_same_thread(a: &str, b: &str) -> bool {
  let norm = |u: &str| u.trim().trim_end_matches('/').split('#').next().unwrap_or("").to_string();
  !a.trim().is_empty() && norm(a) == norm(b)
}

impl SessionManager {

  pub(super) fn cancel_group_protocol_watcher(&self, group_id: &str, member_key: &AccountKey) {
    let key = format!("{group_id}:{}:{}", member_key.provider_id.as_str(), member_key.uuid);
    if let Ok(mut map) = protocol_watcher_registry().lock() {
      if let Some(tx) = map.remove(&key) { let _ = tx.send(true); }
    }
  }

  /// 历史回拉统一分发：按能力注册表走对应协议适配层。
  /// 新增 ProtocolHistory 成员在此加一个 match 臂（编译器穷尽检查），
  /// watcher / 同步回复 / 空回复兜底全部自动套用，不许 else 默认成员。
  pub(super) async fn fetch_history_bubbles_for_member(
    provider_id: &ProviderId,
    proxy_url: Option<&Url>,
    cookie_header: &str,
    bound_thread_url: Option<&str>,
    hint: &str,
    since_sec: i64,
  ) -> crate::protocol_client::ProtocolOutcome<Vec<(Option<String>, String)>> {
    match provider_id.capabilities().protocol_kind() {
      Some(ProtocolKind::Muse) => {
        crate::protocol_muse::fetch_group_history_bubbles(
          proxy_url, cookie_header, bound_thread_url, hint,
        )
        .await
      }
      Some(ProtocolKind::Xiaodou) => {
        crate::protocol_xiaodou::fetch_group_history_bubbles(
          proxy_url, cookie_header, bound_thread_url, since_sec,
        )
        .await
      }
      _ => crate::protocol_client::ProtocolOutcome::FallbackWebView(
        "该成员不支持历史回拉同步，请使用重试".to_string(),
      ),
    }
  }

  /// 通用 follow-up watcher（HistoryPullback::ProtocolHistory 成员）：
  /// 本轮结束后继续回拉群专属会话历史，第二气泡迟到时作为 reply_to
  /// 本轮的独立消息补入；本轮零回复/Error 时迟到回复直接填回主消息
  /// 并转 Done（空回复兜底，所有可回拉成员通用）。
  #[allow(clippy::too_many_arguments)]
  pub(super) fn spawn_group_protocol_followup_watcher(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: String,
    member_key: AccountKey,
    initial_msg_id: String,
    bound_thread_url: Option<String>,
    turn_started_ms: u64,
    proxy_url: Option<Url>,
    cookie_header: String,
    hop_depth: u8,
  ) {
    if member_key.provider_id.capabilities().history_pullback
      != HistoryPullback::ProtocolHistory
    {
      return;
    }
    if bound_thread_url.as_deref().is_none_or(|u| u.trim().is_empty()) { return; }
    let watcher_key = format!("{group_id}:{}:{}", member_key.provider_id.as_str(), member_key.uuid);
    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = protocol_watcher_registry().lock() {
      if let Some(old) = map.insert(watcher_key.clone(), cancel_tx.clone()) {
        let _ = old.send(true);
      }
    }
    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let hard_deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(crate::reply_capture::WATCHER_HARD_SECS);
      let mut idle_deadline =
        (tokio::time::Instant::now()
          + std::time::Duration::from_secs(crate::reply_capture::WATCHER_IDLE_SECS))
        .min(hard_deadline);
      // 首查提前到 2s：第二气泡常已落历史，8s 首查窗口内同成员下一轮
      // 发送会 cancel 本 watcher，气泡就永远补不回来。
      let mut first_poll = true;
      loop {
        let wait = if first_poll {
          crate::reply_capture::WATCHER_FIRST_POLL_SECS
        } else {
          crate::reply_capture::WATCHER_POLL_SECS
        };
        first_poll = false;
        tokio::select! {
          _ = tokio::time::sleep(std::time::Duration::from_secs(wait)) => {}
          _ = cancel_rx.changed() => { if *cancel_rx.borrow() { break; } }
        }
        if *cancel_rx.borrow() { break; }
        let now = tokio::time::Instant::now();
        if now >= hard_deadline || now >= idle_deadline { break; }
        // 本地已有文本（本轮 + 已补气泡）与消息存活检查。
        let existing: Option<Vec<String>> = {
          let locked = mgr.inner.lock().await;
          locked.store.group_chats.iter().find(|g| g.id == group_id).and_then(|g| {
            if !g.messages.iter().any(|m| m.id == initial_msg_id) { return None; }
            Some(g.messages.iter()
              .filter(|m| m.id == initial_msg_id
                || m.reply_to_id.as_deref() == Some(initial_msg_id.as_str()))
              .map(|m| m.content.clone()).collect())
          })
        };
        let Some(existing) = existing else { break; };
        let hint = existing.join("\n\n");
        let bubbles = Self::fetch_history_bubbles_for_member(
          &member_key.provider_id,
          proxy_url.as_ref(),
          &cookie_header,
          bound_thread_url.as_deref(),
          &hint,
          (turn_started_ms / 1000) as i64,
        )
        .await;
        let bubbles = match bubbles {
          crate::protocol_client::ProtocolOutcome::Ok(b) => b,
          crate::protocol_client::ProtocolOutcome::NeedsAuth(_) => break,
          _ => continue,
        };
        if *cancel_rx.borrow() { break; }
        let fresh = protocol_followup_new_bubbles(&existing, &bubbles);
        if fresh.is_empty() { continue; }
        let mut cleaned = Vec::new();
        for (rid, text) in fresh {
          let (clean, _media) = mgr.process_reply_text_and_media(
            text, Vec::new(), &member_key.provider_id, proxy_url.as_ref(), &cookie_header,
          ).await;
          if clean.trim().is_empty() { continue; }
          // watcher 补回的气泡同样拆 [[气泡]] 标记（与终局/同步
          // 口径统一），单段标记只剥。
          match crate::reply_capture::split_marker_bubbles(clean.trim()) {
            Some(segs) => {
              for (i, seg) in segs.into_iter().enumerate() {
                cleaned.push((if i == 0 { rid.clone() } else { None }, seg));
              }
            }
            None => cleaned.push((
              rid,
              crate::reply_capture::strip_marker_bubbles(clean.trim()),
            )),
          }
        }
        if cleaned.is_empty() { continue; }
        let emitted = {
          let mut locked = mgr.inner.lock().await;
          let alias = Self::resolve_member_alias_locked(&locked, &member_key)
            .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
          let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) else { break; };
          if !g.messages.iter().any(|m| m.id == initial_msg_id) { break; }
          let mut mutated = false;
          // 空回复兜底：主消息为空/Error 时，迟到回复第一条直接填回
          // 主消息并转 Done，其余仍作 reply_to 气泡。否则零回复卡片
          // 永远挂着 Error，用户只能手动同步。
          let mut cleaned = cleaned.into_iter();
          let initial_needs_fill = g.messages.iter().any(|m| {
            m.id == initial_msg_id
              && (m.content.trim().is_empty()
                || m.status == GroupReplyStatus::Error)
          });
          if initial_needs_fill {
            if let Some((rid, clean)) = cleaned.next() {
              if let Some(m) = g.messages.iter_mut().find(|m| m.id == initial_msg_id) {
                m.content = clean;
                m.status = GroupReplyStatus::Done;
                m.error = None;
                if m.remote_id.is_none() {
                  m.remote_id = rid;
                }
                mutated = true;
              }
            }
          }
          for (rid, clean) in cleaned {
            // 回拉气泡是已有气泡的完整版（已有缺首字）：更新已有
            // 气泡补头，不把完整版作为新气泡追加在缺字版下面。
            let existing_texts: Vec<String> = g.messages.iter()
              .filter(|m| m.id == initial_msg_id
                || m.reply_to_id.as_deref() == Some(initial_msg_id.as_str()))
              .map(|m| m.content.clone()).collect();
            if let Some((idx, merged)) =
              crate::reply_capture::head_restore_target(&existing_texts, &clean)
            {
              let target_id = g.messages.iter()
                .filter(|m| m.id == initial_msg_id
                  || m.reply_to_id.as_deref() == Some(initial_msg_id.as_str()))
                .nth(idx).map(|m| m.id.clone());
              if let Some(target_id) = target_id {
                if let Some(m) = g.messages.iter_mut().find(|m| m.id == target_id) {
                  if m.content != merged {
                    m.content = merged;
                    mutated = true;
                  }
                }
              }
              continue;
            }
            let suffix = rid.clone().unwrap_or_else(|| {
              use std::hash::{Hash, Hasher};
              let mut h = std::collections::hash_map::DefaultHasher::new();
              clean.hash(&mut h);
              format!("{:x}", h.finish())
            });
            let msg_id = format!("proto-grp-{initial_msg_id}-{suffix}");
            if g.messages.iter().any(|m| m.id == msg_id) { continue; }
            g.messages.push(GroupChatMessage {
              id: msg_id,
              role: "assistant".to_string(),
              sender: Some(member_key.clone()),
              sender_name: alias.clone(),
              content: clean,
              created_at_ms: now_ms(),
              status: GroupReplyStatus::Done,
              targets: Vec::new(),
              error: None,
              stage_label: None,
              hop_depth,
              auto_routed_channel: None,
              media: Vec::new(),
              pending_approval: None,
              remote_id: rid,
              note_actions: Vec::new(),
              reply_to_id: Some(initial_msg_id.clone()),
              task: None,
            });
            mutated = true;
          }
          if mutated {
            locked.persist_or_notify(MessageWrites::All);
            Some(Self::snapshot_from_locked(&locked))
          } else { None }
        };
        if let Some(snap) = emitted {
          mgr.emit_snapshot(&app_h, &snap);
          idle_deadline =
            (tokio::time::Instant::now()
              + std::time::Duration::from_secs(crate::reply_capture::WATCHER_IDLE_SECS))
            .min(hard_deadline);
        }
      }
      if let Ok(mut map) = protocol_watcher_registry().lock() {
        if map.get(&watcher_key).is_some_and(|tx| tx.same_channel(&cancel_tx)) {
          map.remove(&watcher_key);
        }
      }
    });
  }


/// 阶段结论消息判定：sender=None + stage_label 标记。下一轮
/// prompt 上下文必须过滤它（系统状态播报不是成员回复）。
pub(super) fn is_stage_conclusion_message(message: &GroupChatMessage) -> bool {
message.sender.is_none()
&& message.stage_label.as_deref() == Some("阶段结论")
}

/// 候场软截止分级（秒）：API 成员快、协议成员居中、网页/CLI
/// 候场长。原需求单成员 15s/整体 30s 与外部建议 API 10s/网页
/// 45s 取折中：第一阶按成员类别到期（10/15/30），第二阶 45s
/// 补报，整体必发不晚于网页成员 30s 到期。软截止不取消轮询：
/// QUEUE_WAIT_CAP 240s 不动，成员 future 不 timeout。
pub(super) fn stage_deadline_secs(kind: StageMemberKind) -> u64 {
match kind {
StageMemberKind::Api => 10,
StageMemberKind::Protocol => 15,
StageMemberKind::Web => 30,
}
}

pub(super) fn stage_pending_label(
status: GroupReplyStatus,
submission_unconfirmed: bool,
) -> &'static str {
if submission_unconfirmed || status == GroupReplyStatus::WaitingApproval {
"待确认"
} else {
match status {
GroupReplyStatus::Queued => "候场未发送",
GroupReplyStatus::Sending | GroupReplyStatus::Streaming => "已发送排队",
_ => "未回",
}
}
}

pub(super) fn build_stage_conclusion_content(
done_names: &[String],
failed_names: &[String],
pending: &[(String, String)],
total: usize,
late_names: &[String],
second_stage: bool,
) -> String {
let replied = done_names.len();
if pending.is_empty() {
let mut text = format!(
"\u{3010}全部回复\u{3011}{replied}/{total} 已全部回复：{}。",
if done_names.is_empty() {
"无".to_string()
} else {
done_names.join("、")
}
);
if!failed_names.is_empty() {
text.push_str(&format!("未成功：{}。", failed_names.join("、")));
}
return text;
}
let mut text = String::new();
if!late_names.is_empty() {
text.push_str(&format!("补报：{} 已回复。", late_names.join("、")));
}
text.push_str(&format!(
"\u{3010}阶段结论\u{3011}已回复 {replied}/{total}{}。未回：{}。{}软截止不取消等待，迟到回复会填回原气泡并在此补报。",
if done_names.is_empty() {
String::new()
} else {
format!("（{}）", done_names.join("、"))
},
pending
.iter()
.map(|(name, label)| format!("{name}（{label}）"))
.collect::<Vec<_>>()
.join("、"),
if second_stage {
"第二阶：已等待较久仍未回齐。"
} else {
""
}
));
if!failed_names.is_empty() {
text.push_str(&format!("未成功：{}。", failed_names.join("、")));
}
text
}

/// 网页候场阶段结论 watcher（仿 protocol followup watcher 旁观
/// store，不碰成员 future）：Parallel/Commander/Review/A2A 共用，
/// 只播报不跳阶段。确定性 id 幂等，sender=None。
pub(super) fn spawn_group_stage_watcher(
self: &Arc<Self>,
app: &AppHandle,
group_id: String,
user_msg_id: String,
round: u8,
member_msg_ids: Vec<String>,
) {
if member_msg_ids.is_empty() {
return;
}
let mgr = Arc::clone(self);
let app_h = app.clone();
tauri::async_runtime::spawn(async move {
// 成员类别在派发时定格（API/协议/网页），决定各自软截止。
let kinds: HashMap<String, StageMemberKind> = {
let locked = mgr.inner.lock().await;
let mut map = HashMap::new();
if let Some(group) = locked.store.group_chats.iter().find(|g| g.id == group_id) {
for msg_id in &member_msg_ids {
if let Some(message) = group.messages.iter().find(|m| &m.id == msg_id) {
let kind = match message.sender.as_ref() {
Some(sender) if sender.provider_id.is_external() => {
match locked
.store
.external_agents
.iter()
.find(|agent| agent.id == sender.uuid)
.map(|agent| agent.kind)
{
Some(ExternalAgentKind::OpenaiApi) => StageMemberKind::Api,
_ => StageMemberKind::Web,
}
}
Some(sender)
if sender.provider_id.capabilities().protocol_kind().is_some() =>
{
StageMemberKind::Protocol
}
_ => StageMemberKind::Web,
};
map.insert(msg_id.clone(), kind);
}
}
}
map
};
let stage_id = format!("stage-{group_id}-{user_msg_id}-r{round}");
let started = tokio::time::Instant::now();
let mut stage_shown = false;
let mut second_stage_sent = false;
let mut prev_done: HashSet<String> = HashSet::new();
let mut last_signature = String::new();
loop {
tokio::time::sleep(std::time::Duration::from_secs(1)).await;
let elapsed = started.elapsed().as_secs();
if elapsed > 600 {
break;
}
// (name, status, unconfirmed, deadline)
let states: Option<Vec<(String, String, GroupReplyStatus, bool, u64)>> = {
let locked = mgr.inner.lock().await;
locked
.store
.group_chats
.iter()
.find(|g| g.id == group_id)
.map(|group| {
member_msg_ids
.iter()
.filter_map(|msg_id| {
group.messages.iter().find(|m| &m.id == msg_id).map(|m| {
(
msg_id.clone(),
m.sender_name.clone(),
m.status,
m.task
.as_ref()
.is_some_and(|task| task.submission_unconfirmed),
Self::stage_deadline_secs(
kinds.get(msg_id).copied().unwrap_or(StageMemberKind::Web),
),
)
})
})
.collect()
})
};
let Some(states) = states else { break};
if states.is_empty() {
break;
}
let total = states.len();
let mut done_names = Vec::new();
let mut failed_names = Vec::new();
let mut pending: Vec<(String, String)> = Vec::new();
let mut any_pending_past_deadline = false;
let mut all_past_deadline = true;
for (_, name, status, unconfirmed, deadline) in &states {
match status {
GroupReplyStatus::Done => done_names.push(name.clone()),
GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth => {
failed_names.push(name.clone())
}
_ => {
pending.push((
name.clone(),
Self::stage_pending_label(*status, *unconfirmed).to_string(),
));
if elapsed >= *deadline {
any_pending_past_deadline = true;
} else {
all_past_deadline = false;
}
}
}
if elapsed < *deadline {
all_past_deadline = false;
}
}
let terminal = done_names.len() + failed_names.len();
if pending.is_empty() {
if stage_shown {
let content = Self::build_stage_conclusion_content(
&done_names,
&failed_names,
&pending,
total,
&[],
false,
);
mgr
.upsert_stage_conclusion(&app_h, &group_id, &stage_id, &user_msg_id, round, content)
.await;
}
break;
}
let stage_due = any_pending_past_deadline
&& (terminal > 0 || all_past_deadline || total == 1);
if!stage_due {
continue;
}
let done_set: HashSet<String> = done_names.iter().cloned().collect();
let late_names: Vec<String> = if stage_shown {
done_set.difference(&prev_done).cloned().collect()
} else {
Vec::new()
};
let second_stage = stage_shown &&!second_stage_sent && elapsed >= 45;
let signature = format!(
"{}|{}|{}|{}",
done_names.join(","),
failed_names.join(","),
pending
.iter()
.map(|(n, l)| format!("{n}:{l}"))
.collect::<Vec<_>>()
.join(","),
second_stage
);
if stage_shown && signature == last_signature {
continue;
}
last_signature = signature;
if second_stage {
second_stage_sent = true;
}
let content = Self::build_stage_conclusion_content(
&done_names,
&failed_names,
&pending,
total,
&late_names,
second_stage,
);
prev_done = done_set;
stage_shown = true;
mgr
.upsert_stage_conclusion(&app_h, &group_id, &stage_id, &user_msg_id, round, content)
.await;
}
});
}

async fn upsert_stage_conclusion(
&self,
app: &AppHandle,
group_id: &str,
stage_id: &str,
user_msg_id: &str,
round: u8,
content: String,
) {
let snap = {
let mut locked = self.inner.lock().await;
let Some(group) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id)
else {
return;
};
if let Some(existing) = group.messages.iter_mut().find(|m| m.id == stage_id) {
if existing.content == content {
return;
}
existing.content = content;
} else {
group.messages.push(GroupChatMessage {
id: stage_id.to_string(),
role: "assistant".to_string(),
sender: None,
sender_name: "阶段结论".to_string(),
content,
created_at_ms: now_ms(),
status: GroupReplyStatus::Done,
targets: Vec::new(),
error: None,
stage_label: Some("阶段结论".to_string()),
hop_depth: round,
auto_routed_channel: None,
media: Vec::new(),
pending_approval: None,
remote_id: None,
note_actions: Vec::new(),
reply_to_id: Some(user_msg_id.to_string()),
task: None,
});
}
locked.persist_or_notify(MessageWrites::All);
Self::snapshot_from_locked(&locked)
};
self.emit_snapshot(app, &snap);
}


  /// 指挥官每轮结论摘要同步回单聊：只注入本地单聊记录（确定性 id 幂等），
  /// 不向远程会话发任何消息、不触发回复。单聊下次提问时本地历史会带上它。
  pub(super) async fn inject_group_summary_to_direct(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    commander_key: &AccountKey,
    user_msg_id: &str,
    round: u8,
    summary: &str,
  ) {
    if !commander_key.provider_id.capabilities().summary_sync_to_direct {
      return;
    }
    let summary = summary.trim();
    if summary.is_empty() { return; }
    let base_key = base_account_key(commander_key);
    let summary_id = format!("group-summary-{group_id}-{user_msg_id}-r{round}");
    let snap = {
      let mut locked = self.inner.lock().await;
      let group_name = locked.store.group_chats.iter().find(|g| g.id == group_id)
        .map(|g| g.name.clone()).unwrap_or_else(|| "群聊".to_string());
      let content = format!("【群聊「{group_name}」本轮结论摘要】\n{summary}");
      let alias = Self::resolve_member_alias_locked(&locked, commander_key)
        .unwrap_or_else(|| "指挥官".to_string());
      let pos = locked.store.cue_direct_chats.iter().position(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &base_key.provider_id
          && c.account_uuid == base_key.uuid
      }).unwrap_or_else(|| {
        locked.store.cue_direct_chats.push(CueDirectChatRecord {
          provider_id: Some(base_key.provider_id.clone()),
          account_uuid: base_key.uuid.clone(),
          thread_url: None,
          last_remote_event_id: None,
          active_topic_id: None,
          active_topic_title: None,
          archived_topics: Vec::new(),
          messages: Vec::new(),
        });
        locked.store.cue_direct_chats.len() - 1
      });
      let chat = &mut locked.store.cue_direct_chats[pos];
      if let Some(existing) = chat.messages.iter_mut().find(|m| m.id == summary_id) {
        if existing.content == content { return; }
        existing.content = content;
      } else {
        chat.messages.push(GroupChatMessage {
          id: summary_id,
          role: "assistant".to_string(),
          sender: Some(base_key.clone()),
          sender_name: alias,
          content,
          created_at_ms: now_ms(),
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: Some("群聊摘要同步".to_string()),
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: None,
        });
      }
      if locked.persist_metadata().is_err() { return; }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
  }

  pub(super) async fn build_context_recovery_prompt(
    &self,
    group_id: &str,
    msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
  ) -> String {
    let recent = {
      let locked = self.inner.lock().await;
      locked.store.group_chats.iter().find(|g| g.id == group_id)
        .map(|g| g.messages.iter()
          .filter(|m| m.id != msg_id && !m.content.trim().is_empty()
            && !Self::is_stage_conclusion_message(m)
            && matches!(m.status, GroupReplyStatus::Done))
          .map(|m| {
            let speaker = if m.role == "user" { "用户".to_string() } else { m.sender_name.clone() };
            (speaker, m.content.clone())
          }).collect::<Vec<_>>())
        .unwrap_or_default()
    };
    format_context_recovery_prompt(&recent, raw_user_content, stage_instruction)
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn try_protocol_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    fallback_stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
  ) -> Option<Option<String>> {
    let base_key = base_account_key(member_key);
    enum SetupAbort {
      Fallback,
      MobileError(String),
    }
    let setup = {
      let locked = self.inner.lock().await;
      match Self::find_group_member_account_locked(&locked, member_key) {
        None => Err(if cfg!(not(desktop)) {
          SetupAbort::MobileError("未找到群聊成员账号".to_string())
        } else {
          SetupAbort::Fallback
        }),
        Some(acc) => {
          if !locked.store.settings.enable_protocol_transport
            && !acc.lightweight_chat
            && !member_key.provider_id.capabilities().force_protocol
          {
            Err(if cfg!(not(desktop)) {
              SetupAbort::MobileError(
                "请先在设置中开启「协议直连」，移动端群聊仅支持协议直连".to_string(),
              )
            } else {
              SetupAbort::Fallback
            })
          } else {
            let Some(spec) = resolve_provider(&member_key.provider_id) else {
              return None;
            };
            match Self::resolve_account_effective_proxy(&locked.store, acc) {
              Err(err) => Err(if cfg!(not(desktop)) {
                SetupAbort::MobileError(format!("代理配置未就绪：{err}"))
              } else {
                SetupAbort::Fallback
              }),
              Ok(proxy) => {
                let group_opt = locked.store.group_chats.iter().find(|g| g.id == group_id);
                let bound = group_opt
                  .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
                  .map(|tb| tb.thread_url.clone())
                  .or_else(|| {
                    if !member_key.provider_id.is_cue() {
                      return None;
                    }
                    let aid = cue_role_uid_from_key(member_key).or_else(|| {
                      group_opt
                        .and_then(|g| g.member_roles.iter().find(|mr| &mr.member == member_key))
                        .and_then(|mr| mr.cue_agent_uid.as_deref())
                    })?;
                    acc
                      .cue_agents
                      .iter()
                      .find(|p| p.agent_uid == aid)
                      .map(|p| format!("https://cue.im/chat/{}", p.session_uid))
                  });
                Ok((true, proxy, acc.timezone.clone(), spec.info.entry_url, bound))
              }
            }
          }
        }
      }
    };
    let (enabled, proxy_url, timezone, entry_url, bound_thread_url) = match setup {
      Ok(val) => val,
      Err(SetupAbort::Fallback) => return None,
      Err(SetupAbort::MobileError(msg)) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(msg)),
            true,
          )
          .await;
        return Some(None);
      }
    };
    if !enabled {
      return None;
    }
    let await_dispatch = member_key.provider_id.capabilities().async_dispatch && {
      let locked = self.inner.lock().await;
      locked.store.group_chats.iter().find(|group| group.id == group_id)
        .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
        .and_then(|message| message.task.as_ref())
        .is_some_and(|task| task.await_dispatch)
    };

    let inlined_stage = match attachment {
      Some(att) => {
        if let Some(fb) = fallback_stage_instruction.filter(|s| !s.trim().is_empty()) {
          Some(fb.to_string())
        } else {
          let clipped: String = att.content.trim().chars().take(6000).collect();
          let header = stage_instruction.unwrap_or("请完整阅读以下附加资料并给出回答：");
          Some(format!("{header}\n\n[{}]\n{clipped}", att.filename))
        }
      }
      None => stage_instruction.map(ToString::to_string),
    };

    let Some((_, _, base_prompt, fingerprint, context_ids)) = self
      .build_turn_prompt_for_member(
        group_id,
        member_key,
        0,
        msg_id,
        user_msg_id,
        raw_user_content,
        inlined_stage.as_deref(),
        hop_depth,
      )
      .await
    else {
      return None;
    };
    let followup_atts = crate::desktop_tools::take_group_followup_attachments(msg_id);
    let user_uploads: Vec<crate::protocol_client::DirectUploadAttachment> = if !followup_atts.is_empty() {
      followup_atts
    } else {
      let should_attach_uploads = self
        .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, attachment.is_some())
        .await;
      if should_attach_uploads {
        self
          .load_user_turn_attachments(group_id, user_msg_id)
          .await
          .into_iter()
          .map(|(att, _)| att)
          .collect()
      } else {
        Vec::new()
      }
    };
    let prompt = if !user_uploads.is_empty()
      && !member_key.provider_id.capabilities().native_uploads
    {
      let notes = user_uploads
        .iter()
        .map(|u| format!("[用户附件: {} ({}, {} bytes)]", u.name, u.mime_type, u.size))
        .collect::<Vec<_>>()
        .join("\n");
      format!("{}\n\n{notes}", base_prompt.trim())
    } else {
      base_prompt
    };
    if prompt.trim().is_empty() && user_uploads.is_empty() {
      #[cfg(not(desktop))]
      {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(
              "消息内容为空或附件未能读取，请重新选择附件后发送".to_string(),
            )),
            true,
          )
          .await;
        return Some(None);
      }
      #[cfg(desktop)]
      return None;
    }

    let Ok(url) = Url::parse(&entry_url) else {
      return None;
    };
    let _ = &url;

    let dot_profile_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("profiles").join(&base_key.uuid)
    };
    let cookie_header = self
      .read_protocol_cookie_header_for_key(app, &base_key)
      .await
      .unwrap_or_default();

    let missing_member_auth = if member_key.provider_id.is_dot() {
      !crate::protocol_dot::has_oauth_credentials(&dot_profile_dir)
        && !crate::protocol_dot::has_dot_auth_cookie(&cookie_header)
    } else {
      cookie_header.trim().is_empty()
        || (member_key.provider_id.is_xiaodou()
          && crate::protocol_xiaodou::extract_xiaodou_session(&cookie_header).is_none())
    };
    if missing_member_auth {
      if cfg!(not(desktop))
        || member_key.provider_id.capabilities().force_protocol
        || member_key.provider_id.capabilities().history_pullback
          == HistoryPullback::Receipt
      {
        let msg = if member_key.provider_id.is_cue() {
          "未读取到 Cue 登录凭据，请重新授权"
        } else if member_key.provider_id.is_dot() {
          "请先在 Dot 账号页完成系统浏览器 OpenAI 授权"
        } else if member_key.provider_id.is_xiaodou() {
          "未读取到小豆登录 Cookie，请重新登录或导入 Cookie"
        } else if member_key.provider_id.is_muse() {
          "未读取到 Muse 登录 Cookie，请重新登录或同步登录态"
        } else if member_key.provider_id.capabilities().weak_context {
          "未读取到 Hark 登录 Cookie，请重新登录或同步登录态"
        } else {
          "未读取到账号登录 Cookie，请重新登录或同步登录态"
        };
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some(msg.to_string())),
            true,
          )
          .await;
        return Some(None);
      }
      return None;
    }

    self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        None,
        false,
      )
      .await;

    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mgr_prog = Arc::clone(self);
    let app_prog = app.clone();
    let gid_prog = group_id.to_string();
    let mid_prog = msg_id.to_string();
    let fwd_handle = tauri::async_runtime::spawn(async move {
      while let Some(partial) = prog_rx.recv().await {
        let _ = mgr_prog
          .update_group_message_state(
            &app_prog,
            &gid_prog,
            &mid_prog,
            GroupReplyStatus::Streaming,
            Some(partial),
            None,
            false,
          )
          .await;
      }
    });

    let turn_started_ms = now_ms();
    let mut cue_followup_meta: Option<(Option<String>, Option<String>)> = None;
    let mut dot_followup_meta: Option<crate::protocol_dot::DotFollowupMeta> = None;
    let mut dot_complete = true;
    let checkpoint = |unconfirmed: bool| -> futures_util::future::BoxFuture<'_, Result<(), String>> {
      Box::pin(self.store_group_submission(
        group_id, msg_id, None, unconfirmed, unconfirmed.then_some(prompt.as_str()),
      ))
    };
    // 协议分发按能力注册表穷尽 match：新增协议成员漏改这里直接
    // 编译报错，绝不 else 默认落到某个已有成员的协议上。
    let initial_outcome = match member_key.provider_id.capabilities().protocol_kind() {
      Some(ProtocolKind::Hark) => {
      crate::protocol_hark::send_and_poll_reply(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        &prompt,
        &user_uploads,
        bound_thread_url.as_deref(),
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
      }
      Some(ProtocolKind::Cue) => {
      self.cancel_group_cue_watcher_for_account(&base_key.uuid);
      let cue_lock = {
        let mut locks = self.cue_account_turn_locks.lock().unwrap();
        Arc::clone(
          locks
            .entry(base_key.uuid.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
      };
      let _cue_guard = cue_lock.lock().await;
      match crate::protocol_cue::send_and_stream_reply_with_meta(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        &prompt,
        bound_thread_url.as_deref(),
        None,
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
      {
        crate::protocol_client::ProtocolOutcome::Ok(res) => {
          cue_followup_meta = Some((res.last_event_id, res.assistant_remote_id));
          crate::protocol_client::ProtocolOutcome::Ok(res.reply)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
          crate::protocol_client::ProtocolOutcome::NeedsAuth(m)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => {
          crate::protocol_client::ProtocolOutcome::FallbackWebView(m)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        } => crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        },
      }
      }
      Some(ProtocolKind::Xiaodou) => {
      self.cancel_group_protocol_watcher(group_id, member_key);
      crate::protocol_xiaodou::send_and_stream_reply(
        proxy_url.as_ref(),
        &cookie_header,
        &prompt,
        &user_uploads,
        false,
        Some(bound_thread_url.as_deref()),
        Some(prog_tx.clone()),
        Some(&checkpoint),
      )
      .await
      }
      Some(ProtocolKind::Dot) => {
      self.cancel_dot_watcher(&format!("group:{group_id}:{msg_id}:{}", base_key.uuid));
      let dot_prompt = if await_dispatch {
        crate::group_orchestrator::dot_dispatch_instruction(&prompt)
      } else {
        prompt.clone()
      };
      let checkpoint = |receipt| -> futures_util::future::BoxFuture<'_, Result<(), String>> {
        Box::pin(self.store_group_submission(group_id, msg_id, receipt, true, None))
      };
      let result = crate::protocol_dot::send_and_stream_reply_with_meta(
        &dot_profile_dir,
        proxy_url.as_ref(),
        &cookie_header,
        &dot_prompt,
        bound_thread_url.as_deref(),
        Some(prog_tx.clone()),
        Some(&checkpoint),
        await_dispatch,
      ).await;
      match result {
        crate::protocol_client::ProtocolOutcome::Ok(res) => {
          dot_complete = res.complete;
          dot_followup_meta = res.followup_meta;
          crate::protocol_client::ProtocolOutcome::Ok(res.reply)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
          crate::protocol_client::ProtocolOutcome::NeedsAuth(m)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => {
          crate::protocol_client::ProtocolOutcome::FallbackWebView(m)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        } => crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        },
      }
      }
      Some(ProtocolKind::Muse) => {
      self.cancel_group_protocol_watcher(group_id, member_key);
      // Muse 群聊走群专属旁聊 session，不写单聊主会话。
      let group_title = {
        let locked = self.inner.lock().await;
        locked
          .store
          .group_chats
          .iter()
          .find(|g| g.id == group_id)
          .map(|g| format!("舰队群聊·{}", g.name.trim()))
          .filter(|t| t.len() > "舰队群聊·".len())
          .unwrap_or_else(|| format!("舰队群聊·{group_id}"))
      };
      self
        .send_muse_protocol_with_tracking(
          &base_key,
          proxy_url.as_ref(),
          &cookie_header,
          &prompt,
          &user_uploads,
          Some(prog_tx.clone()),
          Some(&checkpoint),
          Some((&group_title, bound_thread_url.as_deref())),
        )
        .await
      }
      None => {
        // 非协议成员不该进到这里（入口已按能力过滤）；防御性返回
        // 回落信号，绝不当作某个协议成员发送。
        crate::protocol_client::ProtocolOutcome::FallbackWebView(
          "该成员不是原生协议成员".to_string(),
        )
      }
    };
    let outcome = auto_resolve_protocol_approvals(
      &member_key.provider_id,
      proxy_url.as_ref(),
      &cookie_header,
      bound_thread_url.as_deref(),
      &self.auto_approve,
      true,
      initial_outcome,
      Some(prog_tx),
    )
    .await;
    let _ = fwd_handle.await;

    match outcome {
      crate::protocol_client::ProtocolOutcome::Ok(reply) => {
        eprintln!(
          "[protocol] {:?} {} -> Ok (text_len={}, media={})",
          member_key.provider_id,
          member_key.uuid,
          reply.text.chars().count(),
          reply.media.len()
        );
        let reply_thread_url = reply.thread_url.clone();
        if let Some(new_thread_url) = reply.thread_url {
          self
            .save_group_thread_url_binding(app, group_id, member_key, new_thread_url)
            .await;
        }
        if member_key.provider_id.is_dot()
          && (!dot_complete || reply.text.trim().is_empty()
            || (await_dispatch && !crate::group_orchestrator::has_complete_dispatch(&reply.text)))
        {
          self.update_group_message_state(
            app, group_id, msg_id, GroupReplyStatus::Error, Some(reply.text),
            Some(Some(if await_dispatch {
              "派单超时，重试时会先同步原请求"
            } else {
              "原请求尚未返回回复，重试时会先同步原请求"
            }.to_string())), true,
          ).await;
          return Some(None);
        }
        self
          .record_group_context_delivery(group_id, member_key, msg_id, 0, fingerprint, context_ids)
          .await;
        if let Some((_, Some(ref remote_aid))) = cue_followup_meta {
          let mut locked = self.inner.lock().await;
          if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
            if let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) {
              m.remote_id = Some(remote_aid.clone());
            }
          }
        }
        if let Some(ref dmeta) = dot_followup_meta {
          if dmeta.initial_remote_ids.len() == 1 {
            let mut locked = self.inner.lock().await;
            if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
              if let Some(m) = g.messages.iter_mut().find(|m| m.id == msg_id) {
                m.remote_id = Some(dmeta.initial_remote_ids[0].clone());
              }
            }
          }
        }
        let (clean_text, cached_media) = self
          .process_reply_text_and_media(
            reply.text,
            reply.media,
            &member_key.provider_id,
            proxy_url.as_ref(),
            &cookie_header,
          )
          .await;
        let media_count = cached_media.len();
        if !cached_media.is_empty() {
          self
            .update_group_message_media(app, group_id, msg_id, cached_media)
            .await;
        }
        // 空回复统一守卫（所有成员）：清洗后文本+媒体都空不许 Done。
        // 转 Error 可重试/可同步；可回拉成员同时启动 watcher，
        // 迟到回复自动填回主消息（见 watcher 空回复兜底）。
        if crate::reply_capture::is_empty_reply(&clean_text, media_count) {
          eprintln!(
            "[reply-capture] empty reply provider={} msg={} history_pullback={:?}",
            member_key.provider_id.as_str(),
            msg_id,
            member_key.provider_id.capabilities().history_pullback
          );
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              Some(String::new()),
              Some(Some(
                "这轮没有返回可显示的回复（可能还在生成，或被站点拦截）。可点「同步回复」不重发直接拉取，或重试。"
                  .to_string(),
              )),
              true,
            )
            .await;
          if member_key.provider_id.capabilities().history_pullback
            == HistoryPullback::ProtocolHistory
          {
            self.spawn_group_protocol_followup_watcher(
              app,
              group_id.to_string(),
              member_key.clone(),
              msg_id.to_string(),
              reply_thread_url.or(bound_thread_url.clone()),
              turn_started_ms,
              proxy_url.clone(),
              cookie_header.clone(),
              hop_depth,
            );
          }
          return Some(None);
        }
        // 两气泡合并成一段时把尾部纯链接拆成独立气泡显示（一行折叠
        // 否则只露第一条）——所有成员通用；clean_text 本身保持完整，
        // 指挥官汇总/派活解析仍用全文，watcher existing 含两段不重复补。
        // 分段标记优先：成员用 [[气泡]] 分段时本地拆多气泡；
        // 无标记再走尾部纯链接拆分。
        let follow_segments: Vec<String> =
          match crate::reply_capture::split_marker_bubbles(&clean_text) {
            Some(segs) => segs,
            None => match split_trailing_pure_link_bubble(&clean_text) {
              Some((head, link)) => vec![head, link],
              None => vec![clean_text.clone()],
            },
          };
        let display_text = follow_segments[0].clone();
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Done,
            Some(display_text),
            Some(None),
            true,
          )
          .await;
        for (seg_idx, link) in follow_segments.into_iter().skip(1).enumerate() {
          let snap = {
            let mut locked = self.inner.lock().await;
            let alias = Self::resolve_member_alias_locked(&locked, member_key)
              .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
            let mut snap = None;
            if let Some(g) = locked.store.group_chats.iter_mut().find(|g| g.id == group_id) {
              let follow_id = format!("proto-grp-{msg_id}-seg{seg_idx}");
              if !g.messages.iter().any(|m| m.id == follow_id) {
                g.messages.push(GroupChatMessage {
                  id: follow_id,
                  role: "assistant".to_string(),
                  sender: Some(member_key.clone()),
                  sender_name: alias,
                  content: link,
                  created_at_ms: now_ms(),
                  status: GroupReplyStatus::Done,
                  targets: Vec::new(),
                  error: None,
                  stage_label: None,
                  hop_depth,
                  auto_routed_channel: None,
                  media: Vec::new(),
                  pending_approval: None,
                  remote_id: None,
                  note_actions: Vec::new(),
                  reply_to_id: Some(msg_id.to_string()),
                  task: None,
                });
                locked.persist_or_notify(MessageWrites::All);
                snap = Some(Self::snapshot_from_locked(&locked));
              }
            }
            snap
          };
          if let Some(snap) = snap {
            self.emit_snapshot(app, &snap);
          }
        }
        if member_key.provider_id.is_cue() {
          let (last_eid, asst_rid) = cue_followup_meta.unwrap_or((None, None));
          self.spawn_group_cue_followup_watcher(
            app,
            group_id.to_string(),
            member_key.clone(),
            base_key.uuid.clone(),
            msg_id.to_string(),
            reply_thread_url.or(bound_thread_url),
            last_eid,
            asst_rid,
            turn_started_ms,
            proxy_url.clone(),
            cookie_header.clone(),
            timezone.clone(),
            hop_depth,
          );
          let mgr_q = Arc::clone(self);
          let app_q = app.clone();
          let uuid_q = base_key.uuid.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_q.refresh_cue_account_status(&app_q, &uuid_q).await;
          });
        } else if member_key.provider_id.is_dot() && !await_dispatch {
          if let Some(dmeta) = dot_followup_meta {
            if crate::desktop_tools::parse_desktop_action_blocks(&clean_text).is_empty() {
              self.spawn_group_dot_followup_watcher(
                app,
                group_id.to_string(),
                member_key.clone(),
                base_key.uuid.clone(),
                msg_id.to_string(),
                user_msg_id.to_string(),
                raw_user_content.to_string(),
                dot_profile_dir.clone(),
                proxy_url.clone(),
                cookie_header.clone(),
                hop_depth,
                dmeta,
              );
            }
          }
        } else if member_key.provider_id.capabilities().history_pullback
          == HistoryPullback::ProtocolHistory
        {
          self.spawn_group_protocol_followup_watcher(
            app,
            group_id.to_string(),
            member_key.clone(),
            msg_id.to_string(),
            reply_thread_url.or(bound_thread_url),
            turn_started_ms,
            proxy_url.clone(),
            cookie_header.clone(),
            hop_depth,
          );
          if member_key.provider_id.is_xiaodou() {
            let mgr_q = Arc::clone(self);
            let app_q = app.clone();
            let key_q = member_key.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_q.refresh_lightweight_account_status(&app_q, key_q, false).await;
            });
          }
        }
        Some(Some(clean_text))
      }
      crate::protocol_client::ProtocolOutcome::NeedsAuth(reason) => {
        if member_key.provider_id.is_dot() {
          let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
        }
        self.invalidate_windows_protocol_cookie_cache(&base_key);
        eprintln!(
          "[protocol] {:?} {} -> NeedsAuth: {}",
          member_key.provider_id, member_key.uuid, reason
        );
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::NeedsAuth,
            None,
            Some(Some(reason)),
            true,
          )
          .await;
        Some(None)
      }
      crate::protocol_client::ProtocolOutcome::NeedsApproval {
        partial_text,
        thread_url,
        approval,
      } => {
        if let Some(new_thread_url) = thread_url {
          self
            .save_group_thread_url_binding(app, group_id, member_key, new_thread_url)
            .await;
        }
        let partial_opt = if partial_text.trim().is_empty() {
          None
        } else {
          Some(partial_text)
        };
        self
          .update_group_message_approval_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::WaitingApproval,
            partial_opt,
            Some(None),
            Some(Some(approval)),
            true,
          )
          .await;
        Some(None)
      }
      crate::protocol_client::ProtocolOutcome::FallbackWebView(reason) => {
        eprintln!(
          "[protocol] {:?} {} -> FallbackWebView: {}",
          member_key.provider_id, member_key.uuid, reason
        );
        let submission_unconfirmed = {
          let locked = self.inner.lock().await;
          locked.store.group_chats.iter().find(|group| group.id == group_id)
            .and_then(|group| group.messages.iter().find(|message| message.id == msg_id))
            .and_then(|message| message.task.as_ref())
            .is_some_and(|task| task.submission_unconfirmed)
        };
        if submission_unconfirmed
          || cfg!(not(desktop))
          || member_key.provider_id.capabilities().no_webview_fallback
        {
          // 不回落 WebView 的成员（回落会把群消息写进单聊记录）。
          let reason = if member_key.provider_id.capabilities().history_pullback
            == HistoryPullback::ProtocolHistory
            && !reason.contains("同步回复")
          {
            format!("{reason}。已避免回落网页单聊以免污染记录；可点「同步回复」拉取群专属对话，或重试。")
          } else { reason };
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              None,
              Some(Some(reason)),
              true,
            )
            .await;
          // 空回复/抓取失败兜底：可回拉成员启动 watcher，迟到回复
          // 自动填回主消息，不必等用户手动点「同步回复」。
          // （此前 watcher 只在 Ok 路径启动，零回复永远等不到补救，
          // 是小豆时好时坏零回复的一环。）
          if member_key.provider_id.capabilities().history_pullback
            == HistoryPullback::ProtocolHistory
          {
            self.spawn_group_protocol_followup_watcher(
              app,
              group_id.to_string(),
              member_key.clone(),
              msg_id.to_string(),
              bound_thread_url.clone(),
              turn_started_ms,
              proxy_url.clone(),
              cookie_header.clone(),
              hop_depth,
            );
          }
          return Some(None);
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Queued,
            None,
            Some(None),
            false,
          )
          .await;
        None
      }
    }
  }

  #[cfg(desktop)]
  pub async fn run_protocol_smoke_test(&self, app: &AppHandle) {
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let only_cue = std::env::var("MAAM_PROTOCOL_SMOKE_TEST").as_deref() == Ok("cue");
    let targets = {
      let locked = self.inner.lock().await;
      let mut picked = Vec::new();
      let range = if only_cue { 1..2 } else { 0..5 };
      for idx_p in range {
        if let Some(acc) = locked.store.accounts.iter().find(|a| {
          a.auth_state == AuthState::Authenticated
            && match idx_p {
              0 => a.provider_id.capabilities().weak_context,
              1 => a.provider_id.is_cue(),
              2 => a.provider_id.is_xiaodou(),
              3 => a.provider_id.is_dot(),
              _ => a.provider_id.is_muse(),
            }
        }) {
          if let Some(spec) = resolve_provider(&acc.provider_id) {
            let proxy = Self::resolve_account_effective_proxy(&locked.store, acc).ok().flatten();
            picked.push((
              acc.provider_id.clone(),
              acc.uuid.clone(),
              acc.alias.clone(),
              acc.timezone.clone(),
              proxy,
              spec.info.entry_url,
            ));
          }
        }
      }
      picked
    };

    eprintln!("[smoke] found {} authenticated targets", targets.len());
    for (pid, uuid, alias, tz, proxy, entry_url) in targets {
      let Ok(url) = Url::parse(&entry_url) else { continue };
      #[cfg(not(target_os = "macos"))]
      let _ = &url;
      let cookie_header = {
        #[cfg(target_os = "macos")]
        {
          let Ok(u) = Uuid::parse_str(&uuid) else { continue };
          platform::read_macos_cookies_for_url(app, u, url)
            .await
            .map(|(h, _)| h)
            .unwrap_or_default()
        }
        #[cfg(not(target_os = "macos"))]
        {
          String::new()
        }
      };
      eprintln!(
        "[smoke] testing {:?} '{}' cookie_len={} proxy={:?}",
        pid,
        alias,
        cookie_header.len(),
        proxy.as_ref().map(|u| u.as_str())
      );
      if pid.is_hark() {
        let sess = crate::protocol_hark::check_session(proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] hark check_session => {:?}", sess);
        let reply = crate::protocol_hark::send_and_poll_reply(
          proxy.as_ref(),
          &cookie_header,
          tz.as_deref(),
          "请只回复两个字母：OK",
          &[],
          None,
          None,
          None,
        )
        .await;
        eprintln!("[smoke] hark send_and_poll_reply => {:?}", reply);
      } else if pid.is_cue() {
        let cookie_all = {
          #[cfg(target_os = "macos")]
          {
            let Ok(u) = Uuid::parse_str(&uuid) else { continue };
            platform::read_macos_cookie_specs_for_hosts(
              app,
              u,
              vec!["cue.im".into(), "manus.im".into(), "api.manus.im".into()],
            )
            .await
            .map(|specs| {
              specs
                .into_iter()
                .filter(|c| !c.name.trim().is_empty())
                .map(|c| format!("{}={}", c.name.trim(), c.value))
                .collect::<Vec<_>>()
                .join("; ")
            })
            .unwrap_or_default()
          }
          #[cfg(not(target_os = "macos"))]
          {
            cookie_header.clone()
          }
        };
        let sess = crate::protocol_cue::check_session(proxy.as_ref(), &cookie_all).await;
        eprintln!("[smoke] cue check_session => {:?}", sess);
        let reply = crate::protocol_cue::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_all,
          tz.as_deref(),
          "请只回复两个字母：OK",
          None,
          None,
        )
        .await;
        eprintln!("[smoke] cue send_and_stream_reply => {:?}", reply);
      } else if pid.is_xiaodou() {
        let key_xd = AccountKey {
          provider_id: pid.clone(),
          uuid: uuid.clone(),
        };
        let cookie_all = self
          .read_xiaodou_cookie_header_for_key(app, &key_xd)
          .await
          .unwrap_or(cookie_header);
        let st = crate::protocol_xiaodou::fetch_account_status(proxy.as_ref(), &cookie_all).await;
        eprintln!("[smoke] xiaodou status => {:?}", st);
        let reply = crate::protocol_xiaodou::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_all,
          "请只回复两个字母：OK",
          &[],
          false,
          None,
          None,
          None,
        )
        .await;
        eprintln!("[smoke] xiaodou send_and_stream_reply => {:?}", reply);
      } else if pid.is_dot() {
        let dot_pdir = {
          let locked = self.inner.lock().await;
          locked.app_data_dir.join("profiles").join(&uuid)
        };
        let sess = crate::protocol_dot::resolve_session_info(&dot_pdir, proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] dot resolve_session_info => {:?}", sess);
        let reply = crate::protocol_dot::send_and_stream_reply_with_profile(
          &dot_pdir,
          proxy.as_ref(),
          &cookie_header,
          "请只回复两个字母：OK",
          None,
          None,
        )
        .await;
        eprintln!("[smoke] dot send_and_stream_reply => {:?}", reply);
      } else {
        let auth = crate::protocol_muse::auth_check(proxy.as_ref(), &cookie_header).await;
        eprintln!("[smoke] muse auth_check => {:?}", auth);
        let reply = crate::protocol_muse::send_and_stream_reply(
          proxy.as_ref(),
          &cookie_header,
          "请只回复两个字母：OK",
          &[],
          None,
        )
        .await;
        eprintln!("[smoke] muse send_and_stream_reply => {:?}", reply);
      }
    }
    eprintln!("[smoke] done, exiting");
    app.exit(0);
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    fallback_stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
  ) -> Option<String> {
    self
      .run_group_member_turn_inner(
        app,
        group_id,
        member_key,
        msg_id,
        user_msg_id,
        raw_user_content,
        stage_instruction,
        fallback_stage_instruction,
        attachment,
        hop_depth,
        true,
      )
      .await
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_member_turn_inner(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    fallback_stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
    allow_read_followup: bool,
  ) -> Option<String> {
    let transport = {
      let mut locked = self.inner.lock().await;
      let message = locked.store.group_chats.iter_mut().find(|group| group.id == group_id)?
        .messages.iter_mut().find(|message| message.id == msg_id)?;
      if message.task.is_none() {
        let mut task = GroupReplyTask::new(user_msg_id, raw_user_content, GroupTaskKind::Reply);
        task.instruction = stage_instruction.map(str::to_owned);
        task.fallback_instruction = fallback_stage_instruction.map(str::to_owned);
        task.attachment = attachment.cloned();
        message.task = Some(Box::new(task));
      }
      Self::resolve_member_transport_locked(&locked, member_key).await
    };

    let transport = match transport {
      Ok(t) => t,
      Err(err) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(err)),
            true,
          )
          .await;
        return None;
      }
    };

    let member_guard = if matches!(&transport, ResolvedMemberTransport::WebView { .. }) {
      let member_lock = {
        let mut locked = self.inner.lock().await;
        Arc::clone(locked.group_member_locks.entry(base_account_key(member_key)).or_default())
      };
      Some(member_lock.lock_owned().await)
    } else {
      None
    };
    let reply_opt = match transport {
      ResolvedMemberTransport::WebView { .. } => {
        let mut proto_done: Option<Option<String>> = None;
        if member_key.provider_id.capabilities().is_protocol() {
          proto_done = self
            .try_protocol_member_turn(
              app,
              group_id,
              member_key,
              msg_id,
              user_msg_id,
              raw_user_content,
              stage_instruction,
              fallback_stage_instruction,
              attachment,
              hop_depth,
            )
            .await;
          if proto_done.is_none()
            && (member_key.provider_id.capabilities().force_protocol
              || member_key.provider_id.capabilities().history_pullback
                == HistoryPullback::ProtocolHistory)
          {
            let msg = "原生协议调用未能启动，已避免回落网页单聊；请检查账号登录态后重试，或点「同步回复」拉取群专属会话";
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                None,
                Some(Some(msg.to_string())),
                true,
              )
              .await;
            proto_done = Some(None);
          }
        }
        if let Some(res) = proto_done {
          res
        } else {
          #[cfg(desktop)]
          {
            {
              let mut locked = self.inner.lock().await;
              *locked
                .in_flight_group_members
                .entry(member_key.clone())
                .or_insert(0) += 1;
              Self::apply_desktop_layout_locked(app, &locked);
            }
            let reply = if let Ok(_permit) = Arc::clone(&self.group_worker_semaphore).acquire_owned().await {
              self
                .execute_webview_member_turn(
                  app,
                  group_id,
                  member_key,
                  msg_id,
                  user_msg_id,
                  raw_user_content,
                  stage_instruction,
                  fallback_stage_instruction,
                  attachment,
                  hop_depth,
                  None,
                )
                .await
            } else {
              None
            };

            {
              let mut locked = self.inner.lock().await;
              if let Some(cnt) = locked.in_flight_group_members.get_mut(member_key) {
                *cnt = cnt.saturating_sub(1);
                if *cnt == 0 {
                  locked.in_flight_group_members.remove(member_key);
                }
              }
              if let Some(entry) = locked.warm_pool.get_mut(member_key) {
                entry.last_used_ms = now_ms();
              }
              Self::apply_desktop_layout_locked(app, &locked);
            }
            reply
          }
          #[cfg(not(desktop))]
          {
            // Mobile web members (ChatGPT/Qwen/Grok/...): drive an
            // offscreen account WebView (same profile as single chat)
            // with the same send/poll JS as desktop. Serialized: one
            // hidden WebView turn at a time to bound memory.
            let _ = fallback_stage_instruction;
            if let Ok(_permit) = Arc::clone(&self.group_worker_semaphore)
              .acquire_many_owned(GROUP_MAX_CONCURRENT_WORKERS as u32)
              .await
            {
              self
                .execute_mobile_webview_member_turn(
                  app,
                  group_id,
                  member_key,
                  msg_id,
                  user_msg_id,
                  raw_user_content,
                  stage_instruction,
                  attachment,
                  hop_depth,
                  None,
                )
                .await
            } else {
              None
            }
          }
        }
      }
      ResolvedMemberTransport::OpenAiApi { agent }
      | ResolvedMemberTransport::LocalCli { agent } => {
        self
          .execute_external_member_turn(
            app,
            group_id,
            member_key,
            &agent,
            msg_id,
            user_msg_id,
            raw_user_content,
            stage_instruction,
            hop_depth,
          )
          .await
      }
    };
    drop(member_guard);

    if let Some(ref reply_text) = reply_opt {
      if let Some(followup_prompt) = self
        .process_ai_note_actions_for_group(
          app,
          group_id,
          msg_id,
          reply_text,
          raw_user_content,
          allow_read_followup,
        )
        .await
      {
        if allow_read_followup {
          if let Some(followup_msg_id) = self
            .append_group_note_followup_message(app, group_id, msg_id, member_key, hop_depth)
            .await
          {
            let followup_res = Box::pin(self.run_group_member_turn_inner(
              app,
              group_id,
              member_key,
              &followup_msg_id,
              user_msg_id,
              raw_user_content,
              Some(followup_prompt.as_str()),
              None,
              None,
              hop_depth,
              false,
            ))
            .await;
            if followup_res.is_some() {
              return followup_res;
            }
          }
        }
      }
      {
        if let Some((followup_prompt, followup_atts, aborted)) = self
          .process_desktop_actions_for_group(app, group_id, member_key, msg_id, reply_text)
          .await
        {
          if aborted {
            let combined = format!("{reply_text}\n\n---\n{followup_prompt}");
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Done,
                Some(combined),
                Some(None),
                true,
              )
              .await;
          } else if let Some(followup_msg_id) = self
            .append_group_desktop_followup_message(
              app,
              group_id,
              msg_id,
              member_key,
              hop_depth,
              "已执行桌面操作，等待继续…",
            )
            .await
          {
            crate::desktop_tools::push_group_followup_attachments(
              followup_msg_id.clone(),
              followup_atts,
            );
            let followup_res = Box::pin(self.run_group_member_turn_inner(
              app,
              group_id,
              member_key,
              &followup_msg_id,
              user_msg_id,
              raw_user_content,
              Some(followup_prompt.as_str()),
              None,
              None,
              hop_depth,
              allow_read_followup,
            ))
            .await;
            if followup_res.is_some() {
              return followup_res;
            }
          }
        }
      }
    }

    reply_opt
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn execute_external_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    agent: &ExternalAgentRecord,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    hop_depth: u8,
  ) -> Option<String> {
    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let Some((system_section, user_section, full_prompt, _, _)) = self
      .build_turn_prompt_for_member(
        group_id,
        member_key,
        0,
        msg_id,
        user_msg_id,
        raw_user_content,
        stage_instruction,
        hop_depth,
      )
      .await
    else {
      return None;
    };

    // 工具续跑截图附件：协议路径会 take，external 路径旧逻辑
    // 永不取，截图在 map 里泄漏、API 成员第二轮看不到图。
    let followup_atts = crate::desktop_tools::take_group_followup_attachments(msg_id);
    let should_attach_uploads = self
      .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, false)
      .await;
    let user_uploads_with_paths = if !followup_atts.is_empty() {
      followup_atts.into_iter().map(|att| (att, std::path::PathBuf::new())).collect()
    } else if should_attach_uploads {
      self.load_user_turn_attachments(group_id, user_msg_id).await
    } else {
      Vec::new()
    };

    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Streaming,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mgr_prog = Arc::clone(self);
    let app_prog = app.clone();
    let gid_prog = group_id.to_string();
    let mid_prog = msg_id.to_string();
    let fwd_handle = tauri::async_runtime::spawn(async move {
      while let Some(partial) = prog_rx.recv().await {
        let _ = mgr_prog
          .update_group_message_state(
            &app_prog,
            &gid_prog,
            &mid_prog,
            GroupReplyStatus::Streaming,
            Some(partial),
            None,
            false,
          )
          .await;
      }
    });

    #[cfg_attr(not(desktop), allow(unused_variables))]
    let (cu_settings, mcp_servers) = {
      let guard = self.inner.lock().await;
      (
        guard.store.settings.computer_use.clone(),
        guard.store.settings.mcp_servers.clone(),
      )
    };
    let result = match agent.kind {
      ExternalAgentKind::OpenaiApi => {
        let uploads_only: Vec<crate::protocol_client::DirectUploadAttachment> = user_uploads_with_paths
          .iter()
          .map(|(att, _)| att.clone())
          .collect();
        #[cfg(desktop)]
        if agent.enable_computer_use && cu_settings.enabled {
          let app_prog_ev = app.clone();
          let agent_name_ev = agent.name.clone();
          let prog_tx_loop = prog_tx.clone();
          let mgr_ap = Arc::clone(self);
          let app_ap = app.clone();
          let gid_ap = group_id.to_string();
          let mid_ap = msg_id.to_string();
          let loop_res = group_transport::execute_openai_computer_use_loop(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            &cu_settings,
            &mcp_servers,
            move |step, max_steps, action, partial| {
              let _ = app_prog_ev.emit(
                "desktop-control-progress",
                crate::desktop_tools::DesktopControlProgress {
                  active: true,
                  step,
                  max_steps,
                  action,
                  target_name: agent_name_ev.clone(),
                },
              );
              if !partial.trim().is_empty() {
                let _ = prog_tx_loop.send(partial);
              }
            },
            move |req| {
              let mgr_in = Arc::clone(&mgr_ap);
              let app_in = app_ap.clone();
              let gid_in = gid_ap.clone();
              let mid_in = mid_ap.clone();
              Box::pin(async move {
                let rx =
                  crate::desktop_tools::register_approval_waiter(req.approval_id.clone());
                let _ = mgr_in
                  .update_group_message_approval_state(
                    &app_in,
                    &gid_in,
                    &mid_in,
                    GroupReplyStatus::WaitingApproval,
                    None,
                    Some(None),
                    Some(Some(req)),
                    true,
                  )
                  .await;
                Ok(rx.await.unwrap_or_else(|_| "deny".to_string()))
              })
            },
          )
          .await;
          let _ = app.emit(
            "desktop-control-progress",
            crate::desktop_tools::DesktopControlProgress {
              active: false,
              step: 0,
              max_steps: 0,
              action: String::new(),
              target_name: String::new(),
            },
          );
          loop_res
        } else {
          group_transport::execute_openai_api_turn_with_attachments(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            |partial| {
              let _ = prog_tx.send(partial);
            },
          )
          .await
        }
        #[cfg(not(desktop))]
        {
          let _ = &cu_settings;
          group_transport::execute_openai_api_turn_with_attachments(
            agent,
            &system_section,
            &user_section,
            &uploads_only,
            |partial| {
              let _ = prog_tx.send(partial);
            },
          )
          .await
        }
      }
      ExternalAgentKind::LocalCli => {
        #[cfg(desktop)]
        {
          let cli_prompt = if user_uploads_with_paths.is_empty() {
            full_prompt
          } else {
            let file_notes = user_uploads_with_paths
              .iter()
              .map(|(att, path)| {
                format!(
                  "[用户附加本地文件: {} ({}, {})]",
                  path.display(),
                  att.name,
                  att.mime_type
                )
              })
              .collect::<Vec<_>>()
              .join("\n");
            format!("{full_prompt}\n\n{file_notes}")
          };
          group_transport::execute_local_cli_turn(agent, &cli_prompt, |partial| {
            let _ = prog_tx.send(partial);
          })
          .await
        }
        #[cfg(not(desktop))]
        {
          let _ = (&full_prompt, &user_uploads_with_paths);
          Err("移动端暂不支持本地 CLI 成员".to_string())
        }
      }
    };

    drop(prog_tx);
    let _ = fwd_handle.await;

    match result {
      Ok(final_text) => {
        let dummy_pid = ProviderId::parse("api").unwrap_or_else(ProviderId::muse);
        let (clean_text, ext_media) = self
          .process_reply_text_and_media(final_text, Vec::new(), &dummy_pid, None, "")
          .await;
        let ext_media_count = ext_media.len();
        if !ext_media.is_empty() {
          self
            .update_group_message_media(app, group_id, msg_id, ext_media)
            .await;
        }
        // 空回复统一守卫（API/CLI 同样适用）：清洗后为空转 Error
        // 可重试，不许空 Done。
        if crate::reply_capture::is_empty_reply(&clean_text, ext_media_count) {
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              Some(String::new()),
              Some(Some("这轮没有返回可显示的回复，请重试。".to_string())),
              true,
            )
            .await;
          return None;
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Done,
            Some(clean_text.clone()),
            Some(None),
            true,
          )
          .await;
        Some(clean_text)
      }
      Err(err_msg) => {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            None,
            Some(Some(err_msg)),
            true,
          )
          .await;
        None
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn wake_and_settle_group_webview(wv: &tauri::Webview) {
    let wake_js = r#"(() => {
      try {
        window.dispatchEvent(new Event('focus'));
        document.dispatchEvent(new Event('visibilitychange'));
        window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
        const txt = (document.body && document.body.innerText) || '';
        const connecting = /(?:正在连接|连接中|正在预热|预热中|正在启动|初始化中|Connecting|Reconnecting|Warming up|Starting|离线|重连中)/i.test(txt.slice(0, 900));
        return JSON.stringify({ connecting });
      } catch (_) {
        return JSON.stringify({ connecting: false });
      }
    })()"#;
    let first = Self::eval_json_callback(wv, wake_js).await;
    tokio::time::sleep(std::time::Duration::from_millis(380)).await;
    if first
      .and_then(|v| v.get("connecting").and_then(|b| b.as_bool()))
      .unwrap_or(false)
    {
      for _ in 0..18 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let still = Self::eval_json_callback(wv, wake_js)
          .await
          .and_then(|v| v.get("connecting").and_then(|b| b.as_bool()))
          .unwrap_or(false);
        if !still {
          break;
        }
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn discard_hung_group_webview(&self, app: &AppHandle, group_id: &str, key: &AccountKey) {
    let mut locked = self.inner.lock().await;
    locked
      .group_context_synced
      .remove(&(group_id.to_string(), key.clone()));
    if locked.active_slot.as_ref().map(|s| &s.account_key) != Some(key) {
      if let Some(entry) = locked.warm_pool.remove(key) {
        Self::close_warm_entry(app, entry);
      }
    }
  }

  #[cfg(desktop)]
  pub(super) async fn try_attach_binary_files_in_webview(
    wv: &tauri::Webview,
    adapter: &SiteAdapterConfig,
    uploads: &[crate::protocol_client::DirectUploadAttachment],
  ) -> bool {
    if uploads.is_empty() {
      return true;
    }
    use base64::Engine as _;
    let mut ready_uploads: Vec<crate::protocol_client::DirectUploadAttachment> = Vec::new();
    for att in uploads {
      if !att.data_base64.trim().is_empty() {
        if att.data_base64.len() <= 70_000_000 {
          ready_uploads.push(att.clone());
        }
        continue;
      }
      if let Some(lp) = att.local_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(meta) = std::fs::metadata(lp) {
          if meta.is_file() && meta.len() <= 50 * 1024 * 1024 {
            if let Ok(bytes) = std::fs::read(lp) {
              let mut cloned = att.clone();
              cloned.data_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
              cloned.size = bytes.len();
              ready_uploads.push(cloned);
            }
          }
        }
      }
    }
    if ready_uploads.is_empty() {
      return false;
    }

    let total_b64: usize = ready_uploads.iter().map(|u| u.data_base64.len()).sum();
    if ready_uploads.len() > 1 && total_b64 <= 36_000_000 {
      let batch_js = build_group_attach_binary_files_js(adapter, &ready_uploads);
      let dispatched = Self::eval_json_callback(wv, &batch_js)
        .await
        .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
        .unwrap_or(false);
      if dispatched {
        let last_name = ready_uploads
          .last()
          .map(|u| u.name.as_str())
          .unwrap_or("");
        let check_js = build_group_check_attached_js(adapter, last_name);
        for _ in 0..12 {
          tokio::time::sleep(std::time::Duration::from_millis(450)).await;
          if Self::eval_json_callback(wv, &check_js)
            .await
            .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
            .unwrap_or(false)
          {
            break;
          }
        }
        return true;
      }
    }

    let mut any_ok = false;
    for att in &ready_uploads {
      let attach_js = build_group_attach_binary_file_js(adapter, att);
      let dispatched = Self::eval_json_callback(wv, &attach_js)
        .await
        .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
        .unwrap_or(false);
      if dispatched {
        any_ok = true;
        let check_js = build_group_check_attached_js(adapter, &att.name);
        for _ in 0..8 {
          tokio::time::sleep(std::time::Duration::from_millis(450)).await;
          if Self::eval_json_callback(wv, &check_js)
            .await
            .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
            .unwrap_or(false)
          {
            break;
          }
        }
      }
    }
    any_ok
  }

  #[cfg(desktop)]
  pub(super) async fn try_attach_file_in_webview(
    wv: &tauri::Webview,
    adapter: &SiteAdapterConfig,
    attachment: &GroupAttachment,
  ) -> bool {
    let attach_js = build_group_attach_file_js(adapter, attachment);
    let dispatched = Self::eval_json_callback(wv, &attach_js)
      .await
      .and_then(|v| v.get("dispatched").and_then(|b| b.as_bool()))
      .unwrap_or(false);
    if !dispatched {
      return false;
    }
    let check_js = build_group_check_attached_js(adapter, &attachment.filename);
    for _ in 0..6 {
      tokio::time::sleep(std::time::Duration::from_millis(400)).await;
      if Self::eval_json_callback(wv, &check_js)
        .await
        .and_then(|v| v.get("ready").and_then(|b| b.as_bool()))
        .unwrap_or(false)
      {
        return true;
      }
    }
    false
  }

  #[cfg(desktop)]
  pub(super) async fn extract_hark_expanded_card_if_needed(
    &self,
    wv: &tauri::Webview,
    preview_text: &str,
  ) -> String {
    let click_js = build_hark_click_preview_card_js(preview_text);
    let Some(click_res) = Self::eval_json_callback(wv, &click_js).await else {
      return preview_text.to_string();
    };
    if !click_res
      .get("clicked")
      .and_then(|v| v.as_bool())
      .unwrap_or(false)
    {
      return preview_text.to_string();
    }

    let intro_prefix = click_res
      .get("introPrefix")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let card_preview = click_res
      .get("cardPreview")
      .and_then(|v| v.as_str())
      .unwrap_or(preview_text)
      .trim()
      .to_string();

    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let read_js = build_hark_read_expanded_js(&card_preview);
    let mut best_expanded = String::new();
    let mut stable_hits = 0usize;
    for _ in 0..8 {
      if let Some(res) = Self::eval_json_callback(wv, &read_js).await {
        let cur = res
          .get("text")
          .and_then(|v| v.as_str())
          .map(Self::clean_extracted_reply_text)
          .unwrap_or_default();
        if cur.chars().count() > card_preview.chars().count() + 24 {
          if cur == best_expanded {
            stable_hits += 1;
            if stable_hits >= 1 {
              break;
            }
          } else {
            best_expanded = cur;
            stable_hits = 0;
          }
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    }

    let _ = Self::eval_json_callback(wv, &build_hark_close_expanded_js()).await;
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;

    if best_expanded.chars().count() <= card_preview.chars().count() + 24 {
      return preview_text.to_string();
    }
    if intro_prefix.is_empty() {
      best_expanded
    } else if best_expanded.starts_with(&intro_prefix) {
      best_expanded
    } else {
      format!("{intro_prefix}\n\n{best_expanded}")
    }
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn execute_webview_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    fallback_stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
    // Some((摘要续答 prompt, 旧绑定 URL)) = context 上限后自动新开对话续答（仅一次）
    context_retry: Option<(String, Option<String>)>,
  ) -> Option<String> {
    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let (wv, view_instance_id) =
      match self.ensure_group_member_webview_ready(app, member_key).await {
        Ok(pair) => pair,
        Err(err) => {
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Error,
              Some(String::new()),
              Some(Some(err)),
              true,
            )
            .await;
          return None;
        }
      };

    if let Some((_, old_bound)) = &context_retry {
      // context 续答（桌面）：强制新对话并确认不在旧线程/日常对话，
      // 确认不了人话报错，绝不把摘要写进旧对话。
      let (app_data_dir, entry_fallback) = {
        let locked = self.inner.lock().await;
        let fallback = resolve_provider(&member_key.provider_id)
          .map(|spec| spec.info.entry_url).unwrap_or_default();
        (locked.app_data_dir.clone(), fallback)
      };
      let host = wv.url().ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
      let mut adapter = site_adapters::resolve_adapter_for_host(&app_data_dir, &host);
      if member_key.provider_id.as_str() == "chatgpt" || member_key.provider_id.as_str() == "codex" {
        adapter.new_chat_url = None;
        adapter.new_chat_selectors.clear();
      }
      let fresh_url = fresh_web_entry_url(&member_key.provider_id, &entry_fallback);
      let prepare_js = build_prepare_fresh_thread_js(&adapter, Some(&fresh_url));
      let mut confirmed_fresh = false;
      for _ in 0..14 {
        match Self::eval_json_callback(&wv, &prepare_js).await {
          Some(res) => match res.get("state").and_then(|v| v.as_str()).unwrap_or("") {
            "fresh" => {
              let cur = res.get("url").and_then(|v| v.as_str()).unwrap_or("");
              if old_bound.as_deref().is_some_and(|old| urls_same_thread(cur, old)) {
                tokio::time::sleep(std::time::Duration::from_millis(750)).await;
              } else {
                confirmed_fresh = true;
                break;
              }
            }
            "clicked" | "navigated" => {
              tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            }
            _ => tokio::time::sleep(std::time::Duration::from_millis(750)).await,
          },
          None => tokio::time::sleep(std::time::Duration::from_millis(750)).await,
        }
      }
      if !confirmed_fresh {
        self.update_group_message_state(
          app, group_id, msg_id, GroupReplyStatus::Error, Some(String::new()),
          Some(Some("上下文已达上限，自动新开对话未能确认，为避免写进该账号日常对话已取消续答；请手动新开群聊或换成员继续".to_string())),
          true,
        ).await;
        return None;
      }
    } else {
      self
        .prepare_group_member_thread(group_id, member_key, &wv)
        .await;
    }

    {
      Self::wake_and_settle_group_webview(&wv).await;

      let Some((_, _, prompt_text, mut fingerprint, mut context_ids)) = self
        .build_turn_prompt_for_member(
          group_id,
          member_key,
          view_instance_id,
          msg_id,
          user_msg_id,
          raw_user_content,
          stage_instruction,
          hop_depth,
        )
        .await
      else {
        return None;
      };

      let (adapter, pre_send_norm) = {
        let locked = self.inner.lock().await;
        let app_data_dir = locked.app_data_dir.clone();
        let url_opt = wv.url().ok();
        let host = url_opt
          .as_ref()
          .and_then(|u| u.host_str())
          .unwrap_or("")
          .to_string();
        let pre = url_opt.as_ref().map(Self::normalize_url_for_thread);
        (
          site_adapters::resolve_adapter_for_host(&app_data_dir, &host),
          pre,
        )
      };

      let mut effective_prompt_text = prompt_text;
      if let Some(att) = attachment {
        let attached_ok = Self::try_attach_file_in_webview(&wv, &adapter, att).await;
        if !attached_ok {
          if let Some(fb_stage) = fallback_stage_instruction {
            if let Some((_, _, fb_prompt, fb_fingerprint, fb_context_ids)) = self
              .build_turn_prompt_for_member(
                group_id,
                member_key,
                view_instance_id,
                msg_id,
                user_msg_id,
                raw_user_content,
                Some(fb_stage),
                hop_depth,
              )
              .await
            {
              effective_prompt_text = fb_prompt;
              fingerprint = fb_fingerprint;
              context_ids = fb_context_ids;
            }
          }
        }
      } else if self
        .should_attach_user_uploads_for_msg(group_id, msg_id, hop_depth, false)
        .await
      {
        let uploads: Vec<crate::protocol_client::DirectUploadAttachment> = self
          .load_user_turn_attachments(group_id, user_msg_id)
          .await
          .into_iter()
          .map(|(att, _)| att)
          .collect();
        if !uploads.is_empty() {
          let _ = Self::try_attach_binary_files_in_webview(&wv, &adapter, &uploads).await;
        }
      }

      if let Some((summary_prompt, _)) = &context_retry {
        effective_prompt_text = summary_prompt.clone();
      }
      if let Err(error) = self.store_group_submission(
        group_id, msg_id, None, true, Some(&effective_prompt_text),
      ).await {
        self.update_group_message_state(
          app, group_id, msg_id, GroupReplyStatus::Error, None, Some(Some(error)), true,
        ).await;
        return None;
      }
      let send_js = build_group_send_js(&adapter, msg_id, &effective_prompt_text);
      let mut send_res_opt = None;
      for attempt in 0..24 {
        let Some(send_res) = Self::eval_json_callback(&wv, &send_js).await else {
          break;
        };
        let ok = send_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let status_str = send_res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
        if ok || status_str != "no_composer" || attempt == 23 {
          send_res_opt = Some(send_res);
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
      }
      {
        let should_refocus_manager = {
          let locked = self.inner.lock().await;
          locked.active_slot.is_none() && self.main_window_focused.load(Ordering::Relaxed)
        };
        if should_refocus_manager {
          if let Some(mgr_wv) = app.get_webview("manager") {
            let _ = mgr_wv.set_focus();
          }
        }
      }
      if let Some(send_res) = send_res_opt.filter(|result| result.get("ok").and_then(|v| v.as_bool()) != Some(true)) {
        let status_str = send_res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
        if matches!(status_str, "no_composer" | "logged_out" | "needs_auth" | "page_error" | "usage_limit") {
          let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
        }
        let raw_err = send_res
          .get("error")
          .and_then(|v| v.as_str())
          .filter(|error| !error.trim().is_empty())
          .unwrap_or("向该账号发送消息失败")
          .to_string();
        if status_str == "usage_limit"
          && context_limit_should_retry(
            send_res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"),
            context_retry.is_some(),
          )
        {
          let summary = self.build_context_recovery_prompt(group_id, msg_id, raw_user_content, stage_instruction).await;
          let old_bound = {
            let locked = self.inner.lock().await;
            locked.store.group_chats.iter().find(|g| g.id == group_id)
              .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
              .map(|tb| tb.thread_url.clone())
              .or_else(|| wv.url().ok().map(|u| u.to_string()))
          };
          return Box::pin(self.execute_webview_member_turn(
            app, group_id, member_key, msg_id, user_msg_id, raw_user_content,
            stage_instruction, fallback_stage_instruction, attachment, hop_depth,
            Some((summary, old_bound)),
          )).await;
        }
        let err_msg = if status_str == "usage_limit" {
          let label = {
            let locked = self.inner.lock().await;
            Self::find_group_member_account_locked(&locked, member_key)
              .map(|a| a.alias.clone())
              .filter(|a| !a.trim().is_empty())
              .unwrap_or_else(|| member_key.provider_id.as_str().to_string())
          };
          usage_limit_notice(&label, send_res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"), &raw_err)
        } else { raw_err };
        let final_status = if status_str == "logged_out" || status_str == "needs_auth" {
          self
            .apply_logged_out_state(app, member_key.clone(), view_instance_id)
            .await;
          GroupReplyStatus::NeedsAuth
        } else if status_str == "page_error" {
          self
            .apply_page_error_state(app, member_key.clone(), view_instance_id, err_msg.clone())
            .await;
          GroupReplyStatus::Error
        } else {
          GroupReplyStatus::Error
        };
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            final_status,
            Some(String::new()),
            Some(Some(err_msg)),
            true,
          )
          .await;
        return None;
      }

      if !self
        .update_group_message_state(
          app,
          group_id,
          msg_id,
          GroupReplyStatus::Streaming,
          Some(String::new()),
          Some(None),
          false,
        )
        .await
      {
        return None;
      }

      let poll_js = build_group_poll_js(&adapter, msg_id);
      let mut last_pushed_text = String::new();
      let mut last_pushed_is_transient = false;
      let mut poll_eval_misses = 0usize;
      let mut delivered_context = Some(context_ids);
      // 圈数须覆盖排队延长等待上限（QUEUE_WAIT_CAP_MS=240s）：
      // 620*450ms≈279s。常规超时由 JS 轮询先判，外层只兜底。
      for _ in 0..620 {
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        let res = match Self::eval_json_callback(&wv, &poll_js).await {
          Some(v) => {
            poll_eval_misses = 0;
            v
          }
          None => {
            poll_eval_misses += 1;
            if app.get_webview(wv.label()).is_some() && poll_eval_misses < 6 {
              continue;
            }
            self.discard_hung_group_webview(app, group_id, member_key).await;
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(if last_pushed_is_transient {
                  String::new()
                } else {
                  last_pushed_text
                }),
                Some(Some("页面视图已关闭或刷新，连接中断".to_string())),
                true,
              )
              .await;
            return None;
          }
        };

        let state = res.get("state").and_then(|v| v.as_str()).unwrap_or("streaming");
        let mut is_transient = res.get("transient").and_then(|v| v.as_bool()).unwrap_or(false);
        let raw_text = res
          .get("text")
          .and_then(|v| v.as_str())
          .unwrap_or("")
          .trim()
          .to_string();
        let mut text = if is_transient {
          raw_text
        } else {
          // 剥头部站点警告（额度/模型切换/免责声明横幅），只剥头部。
          crate::site_adapters::strip_leading_site_warning(
            &Self::clean_extracted_reply_text(&raw_text),
          )
        };
        // 排队兜底：JS 没标 transient 时，纯排队提示也不许当回复。
        if !is_transient && crate::site_adapters::is_queue_status_text(&text) {
          is_transient = true;
          text = crate::site_adapters::queue_progress_text(&text);
        }
        let err_opt = res
          .get("error")
          .and_then(|v| v.as_str())
          .map(|s| s.trim().to_string())
          .filter(|s| !s.is_empty());
        if state == "done" || (!is_transient && !text.is_empty() && state == "streaming") {
          if let Some(context_ids) = delivered_context.take() {
            self
              .record_group_context_delivery(group_id, member_key, msg_id, view_instance_id, fingerprint, context_ids)
              .await;
          }
        }

        match state {
          "stalled_retry" => {
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(String::new()),
                Some(Some("发送后页面仍在发送中未发出，请切换至该账号页面检查网络后重试".to_string())),
                true,
              )
              .await;
            return None;
          }
          "done" => {
            let mut final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            if member_key.provider_id.capabilities().weak_context && !final_text.trim().is_empty() {
              final_text = self.extract_hark_expanded_card_if_needed(&wv, &final_text).await;
            }
            let collected_media: Vec<GroupMediaAttachment> = res
              .get("media")
              .and_then(|v| v.as_array())
              .map(|arr| {
                arr
                  .iter()
                  .filter_map(|item| {
                    let url = item.get("url")?.as_str()?.trim();
                    if url.is_empty() {
                      return None;
                    }
                    let mime_type = item
                      .get("mimeType")
                      .and_then(|v| v.as_str())
                      .map(ToString::to_string);
                    let name = item
                      .get("name")
                      .and_then(|v| v.as_str())
                      .map(ToString::to_string);
                    let raw_kind = item
                      .get("kind")
                      .and_then(|v| v.as_str())
                      .unwrap_or("file");
                    let kind = crate::protocol_client::classify_media_kind(
                      url,
                      mime_type.as_deref(),
                      name.as_deref(),
                    );
                    let final_kind = if raw_kind != "file" { raw_kind } else { kind };
                    Some(GroupMediaAttachment {
                      kind: final_kind.to_string(),
                      url: url.to_string(),
                      mime_type,
                      name,
                      local_path: None,
                      text_preview: None,
                      size_bytes: None,
                      sync_blob_sha256: None,
                    })
                  })
                  .collect()
              })
              .unwrap_or_default();
            let base_key = base_account_key(member_key);
            let proxy_url = {
              let locked = self.inner.lock().await;
              Self::find_group_member_account_locked(&locked, member_key)
                .and_then(|acc| Self::resolve_account_effective_proxy(&locked.store, acc).ok().flatten())
            };
            let cookie_header = self
              .read_protocol_cookie_header_for_key(app, &base_key)
              .await
              .unwrap_or_default();
            let (clean_text, cached_media) = self
              .process_reply_text_and_media(
                final_text,
                collected_media,
                &base_key.provider_id,
                proxy_url.as_ref(),
                &cookie_header,
              )
              .await;
            let cached_media_count = cached_media.len();
            if !cached_media.is_empty() {
              self
                .update_group_message_media(app, group_id, msg_id, cached_media)
                .await;
            }
            // 空回复统一守卫（网页成员同样适用）：不许空 Done。
            if crate::reply_capture::is_empty_reply(&clean_text, cached_media_count) {
              self
                .update_group_message_state(
                  app,
                  group_id,
                  msg_id,
                  GroupReplyStatus::Error,
                  Some(String::new()),
                  Some(Some(
                    "这轮没有抓取到可显示的回复。可点「同步回复」从页面拉取，或重试。".to_string(),
                  )),
                  true,
                )
                .await;
              self
                .persist_group_thread_binding(
                  app,
                  group_id,
                  member_key,
                  pre_send_norm.as_deref(),
                  &wv,
                  &adapter,
                )
                .await;
              return None;
            }
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Done,
                Some(clean_text.clone()),
                Some(None),
                true,
              )
              .await;
            let final_text = clean_text;
            if let Some((_, Some(old_bound))) = &context_retry {
              if wv.url().ok().is_some_and(|u| urls_same_thread(u.as_str(), old_bound)) {
                self.update_group_message_state(
                  app, group_id, msg_id, GroupReplyStatus::Error, Some(final_text),
                  Some(Some("上下文已达上限，自动新开对话未能确认（页面仍停在旧对话），已取消绑定新对话；请手动新开群聊或换成员继续".to_string())),
                  true,
                ).await;
                return None;
              }
            }
            self
              .persist_group_thread_binding(
                app,
                group_id,
                member_key,
                pre_send_norm.as_deref(),
                &wv,
                &adapter,
              )
              .await;
            return Some(final_text);
          }
          "waiting_approval" => {
            let ap_val = res.get("approval").cloned().unwrap_or(serde_json::Value::Null);
            let kind = ap_val
              .get("kind")
              .and_then(|v| v.as_str())
              .unwrap_or("webview_click")
              .to_string();
            let input_mode = ap_val
              .get("inputMode")
              .and_then(|v| v.as_str())
              .map(ToString::to_string);
            let input_placeholder = ap_val
              .get("inputPlaceholder")
              .and_then(|v| v.as_str())
              .map(ToString::to_string);
            let summary = ap_val
              .get("summary")
              .and_then(|v| v.as_str())
              .map(|s| s.trim().to_string())
              .filter(|s| !s.is_empty())
              .unwrap_or_else(|| "页面需要授权或输入确认信息以继续".to_string());
            let mut options: Vec<DirectApprovalOption> = ap_val
              .get("options")
              .and_then(|v| v.as_array())
              .map(|arr| {
                arr
                  .iter()
                  .filter_map(|o| {
                    Some(DirectApprovalOption {
                      label: o.get("label")?.as_str()?.to_string(),
                      decision: o.get("decision")?.as_str()?.to_string(),
                      destructive: o.get("destructive").and_then(|v| v.as_bool()).unwrap_or(false),
                    })
                  })
                  .collect()
              })
              .unwrap_or_default();
            if options.is_empty() {
              options.push(DirectApprovalOption {
                label: "继续".to_string(),
                decision: "click:allow".to_string(),
                destructive: false,
              });
            }
            let partial_opt = if !text.is_empty() {
              Some(text.clone())
            } else if !last_pushed_is_transient && !last_pushed_text.is_empty() {
              Some(last_pushed_text.clone())
            } else {
              None
            };
            let req = DirectApprovalRequest {
              provider: kind.clone(),
              approval_id: msg_id.to_string(),
              conversation_id: None,
              dispatch_id: None,
              display_hint: None,
              message_revision: None,
              allow_always_scope: None,
              input_mode,
              input_placeholder,
              summary,
              options,
            };
            self
              .update_group_message_approval_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::WaitingApproval,
                partial_opt,
                Some(None),
                Some(Some(req)),
                true,
              )
              .await;
            let (tx, rx) = tokio::sync::oneshot::channel::<(String, Option<String>)>();
            if let Ok(mut map) = self.group_webview_interactions.lock() {
              map.insert(msg_id.to_string(), tx);
            }
            let wait_res = tokio::time::timeout(std::time::Duration::from_secs(600), rx).await;
            if let Ok(mut map) = self.group_webview_interactions.lock() {
              map.remove(msg_id);
            }
            match wait_res {
              Ok(Ok((decision, input_text))) => {
                if kind == "webview_input" && decision == "deny" {
                  self
                    .update_group_message_state(
                      app,
                      group_id,
                      msg_id,
                      GroupReplyStatus::Error,
                      None,
                      Some(Some("已取消交互输入".to_string())),
                      true,
                    )
                    .await;
                  return None;
                }
                let act_js = build_webview_interaction_js(&kind, &decision, input_text.as_deref());
                let _ = Self::eval_json_callback(&wv, &act_js).await;
                self
                  .update_group_message_state(
                    app,
                    group_id,
                    msg_id,
                    GroupReplyStatus::Streaming,
                    None,
                    Some(None),
                    false,
                  )
                  .await;
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                continue;
              }
              _ => {
                self
                  .update_group_message_state(
                    app,
                    group_id,
                    msg_id,
                    GroupReplyStatus::Error,
                    None,
                    Some(Some("等待交互确认超时，请重试或前往网页端处理".to_string())),
                    true,
                  )
                  .await;
                return None;
              }
            }
          }
          "usage_limit" => {
            if context_limit_should_retry(
              res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"),
              context_retry.is_some(),
            ) {
              let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
              let summary = self.build_context_recovery_prompt(group_id, msg_id, raw_user_content, stage_instruction).await;
              let old_bound = {
                let locked = self.inner.lock().await;
                locked.store.group_chats.iter().find(|g| g.id == group_id)
                  .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
                  .map(|tb| tb.thread_url.clone())
                  .or_else(|| wv.url().ok().map(|u| u.to_string()))
              };
              return Box::pin(self.execute_webview_member_turn(
                app, group_id, member_key, msg_id, user_msg_id, raw_user_content,
                stage_instruction, fallback_stage_instruction, attachment, hop_depth,
                Some((summary, old_bound)),
              )).await;
            }
            let label = {
              let locked = self.inner.lock().await;
              Self::find_group_member_account_locked(&locked, member_key)
                .map(|a| a.alias.clone())
                .filter(|a| !a.trim().is_empty())
                .unwrap_or_else(|| member_key.provider_id.as_str().to_string())
            };
            let notice = usage_limit_notice(&label, res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"), err_opt.as_deref().unwrap_or(""));
            self.update_group_message_state(app, group_id, msg_id, GroupReplyStatus::Error, Some(String::new()), Some(Some(notice)), true).await;
            return None;
          }
          "needs_auth" => {
            let final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::NeedsAuth,
                Some(final_text),
                Some(Some(
                  err_opt.unwrap_or_else(|| "检测到授权确认弹窗，请前往该账号页面点击允许".to_string()),
                )),
                true,
              )
              .await;
            return None;
          }
          "error" => {
            let final_text = if !text.is_empty() {
              text
            } else if !last_pushed_is_transient {
              last_pushed_text
            } else {
              String::new()
            };
            self
              .update_group_message_state(
                app,
                group_id,
                msg_id,
                GroupReplyStatus::Error,
                Some(final_text),
                Some(Some(err_opt.unwrap_or_else(|| "生成回复失败".to_string()))),
                true,
              )
              .await;
            return None;
          }
          _ => {
            // transient 进度（排队等待等）也要推给气泡显示，
            // 否则排队期间只剩「思考中」、看不出在等什么；
            // last_pushed_is_transient 保证它不被当最终回复。
            if !text.is_empty() && text != last_pushed_text {
              last_pushed_text = text.clone();
              last_pushed_is_transient = is_transient;
              if !self
                .update_group_message_state(
                  app,
                  group_id,
                  msg_id,
                  GroupReplyStatus::Streaming,
                  Some(text),
                  None,
                  false,
                )
                .await
              {
                return None;
              }
            }
          }
        }
      }

      if !last_pushed_text.is_empty() && !last_pushed_is_transient {
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            Some(last_pushed_text),
            Some(Some("回复尚未完成，请同步原请求".to_string())),
            true,
          )
          .await;
        return None;
      }
    }

    self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Error,
        Some(String::new()),
        Some(Some("等待回复超时，请切换至该账号页面查看详情".to_string())),
        true,
      )
      .await;
    None
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn select_a2a_relay_targets(
    reply_text: &str,
    speaker: &AccountKey,
    eligible_members: &[(AccountKey, String)],
    visited: &[AccountKey],
    max_per_hop: usize,
  ) -> Vec<AccountKey> {
    let (mention_all, mentioned) = Self::parse_at_mentions(reply_text, eligible_members);
    let candidates: Vec<AccountKey> = if mention_all {
      eligible_members.iter().map(|(k, _)| k.clone()).collect()
    } else {
      mentioned
    };
    candidates
      .into_iter()
      .filter(|k| k != speaker && !visited.contains(k))
      .take(max_per_hop)
      .collect()
  }

  pub(super) fn is_group_review_stage(stage_label: Option<&str>) -> bool {
    matches!(stage_label, Some("方案初稿" | "交叉评审" | "综合定稿"))
  }

  pub(super) fn build_group_review_stage(
    member_key: &AccountKey,
    stage_label: Option<&str>,
    completed: &[(String, String)],
  ) -> (String, Option<String>, Option<GroupAttachment>) {
    let is_hark = member_key.provider_id.capabilities().weak_context;
    if completed.is_empty() {
      let instruction = if is_hark {
        "请针对「当前问题」给出清晰完整的初始方案与关键依据，请直接在回复正文完整输出内容，不要省略。"
      } else {
        "请针对「当前问题」给出清晰完整的初始方案与关键依据。"
      };
      return (instruction.to_string(), None, None);
    }

    let full_prev_summary = completed
      .iter()
      .enumerate()
      .map(|(index, (speaker, text))| {
        let clean_label = if is_hark {
          format!("草稿要点{}", index + 1)
        } else if speaker.contains('@') {
          format!("阶段{}初稿", index + 1)
        } else {
          format!("前稿（{speaker}）")
        };
        format!("### {clean_label}\n{}", text.trim())
      })
      .collect::<Vec<_>>()
      .join("\n\n");
    let is_final = stage_label == Some("综合定稿");
    let format_with_body = |body: &str| match (is_hark, is_final) {
      (true, true) => format!("请结合以下待完善方案与修改建议，为我整理输出最终可直接落地的完整结论，请直接在回复正文完整输出内容，不要省略：\n{body}"),
      (true, false) => format!("以下是一份待完善的方案要点，请直接为我指出其中的漏洞、边界风险与遗漏并给出具体修改建议，请直接在回复正文完整输出内容，不要省略：\n{body}"),
      (false, true) => format!("请结合以下初稿与审阅意见，整合输出最终可直接落地的完整结论：\n{body}"),
      (false, false) => format!("请检查以下初稿中的漏洞、边界风险与遗漏，并给出具体修正建议：\n{body}"),
    };

    let char_count = full_prev_summary.chars().count();
    if member_key.provider_id.is_external() || char_count <= REVIEW_INLINE_CHAR_LIMIT {
      return (format_with_body(&full_prev_summary), None, None);
    }

    let filename = format!("review-stage-{}.md", completed.len());
    let attachment_note = match (is_hark, is_final) {
      (true, true) => format!("请完整阅读我附带的 `{filename}` 文档（内含前期方案与修改建议），为我整理输出最终可直接落地的完整结论，请直接在回复正文完整输出内容，不要省略。"),
      (true, false) => format!("请完整阅读我附带的 `{filename}` 文档（内含待完善的方案要点），直接为我指出其中的漏洞、边界风险与遗漏并给出具体修改建议，请直接在回复正文完整输出内容，不要省略。"),
      (false, true) => format!("请完整阅读附件 `{filename}` 中的初稿与审阅意见，整合输出最终可直接落地的完整结论。"),
      (false, false) => format!("请完整阅读附件 `{filename}` 中的前期方案内容，检查其中的漏洞、边界风险与遗漏，并给出具体修正建议。"),
    };
    let mut fallback_body: String = full_prev_summary.chars().take(REVIEW_FALLBACK_CHAR_LIMIT).collect();
    if char_count > REVIEW_FALLBACK_CHAR_LIMIT {
      fallback_body.push_str("\n...(后续超长内容已略)");
    }
    (
      attachment_note,
      Some(format_with_body(&fallback_body)),
      Some(GroupAttachment {
        filename,
        mime_type: "text/markdown".to_string(),
        content: full_prev_summary,
      }),
    )
  }

  pub(super) async fn run_group_review_pipeline(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    user_msg_id: String,
    raw_user_content: String,
    jobs: Vec<(usize, AccountKey, String, Option<String>, Option<ProviderId>)>,
  ) {
    let mut completed: Vec<(String, String)> = Vec::new();
    for (pos, (_, member_key, msg_id, stage_label, auto_ch)) in jobs.iter().enumerate() {
      let (stage_inst, fallback_stage_inst, attachment) =
        Self::build_group_review_stage(member_key, stage_label.as_deref(), &completed);

      let reply_opt = self
        .run_group_member_turn_with_failover(
          &app,
          &group_id,
          member_key,
          msg_id,
          &user_msg_id,
          &raw_user_content,
          Some(&stage_inst),
          fallback_stage_inst.as_deref(),
          attachment.as_ref(),
          0,
          auto_ch.as_ref(),
        )
        .await;

      if let Some((actual_key, reply_text)) = reply_opt {
        let alias = {
          let locked = self.inner.lock().await;
          Self::resolve_member_alias_locked(&locked, &actual_key)
            .unwrap_or_else(|| actual_key.uuid.chars().take(6).collect())
        };
        completed.push((alias, reply_text));
      } else {
        for (_, _, rem_msg_id, _, _) in &jobs[pos + 1..] {
          self
            .update_group_message_state(
              &app,
              &group_id,
              rem_msg_id,
              GroupReplyStatus::Error,
              None,
              Some(Some("前序评审阶段未完成，已中止后续流程".to_string())),
              true,
            )
            .await;
        }
        break;
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn run_group_a2a_chain(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    member_key: AccountKey,
    msg_id: String,
    user_msg_id: String,
    raw_user_content: String,
    hop_depth: u8,
    recovered_reply: Option<String>,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
    let stage_hint = if hop_depth > 0 {
      Some(format!("A2A 接力第 {hop_depth} 跳"))
    } else {
      None
    };
    let auto_ch = if hop_depth == 0 {
      let locked = self.inner.lock().await;
      locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .and_then(|g| g.messages.iter().find(|m| m.id == msg_id))
        .and_then(|m| m.auto_routed_channel.as_deref())
        .and_then(ProviderId::parse)
    } else {
      None
    };
    let (actual_key, reply_text) = if let Some(reply) = recovered_reply {
      (member_key, reply)
    } else {
      let Some(reply) = self
        .run_group_member_turn_with_failover(
          &app, &group_id, &member_key, &msg_id, &user_msg_id, &raw_user_content,
          stage_hint.as_deref(), None, None, hop_depth, auto_ch.as_ref(),
        )
        .await
      else {
        return;
      };
      reply
    };

    if reply_text.trim().is_empty() {
      return;
    }

    let next_hops = {
      let mut locked = self.inner.lock().await;
      let Some(g_idx) = locked
        .store
        .group_chats
        .iter()
        .position(|g| g.id == group_id)
      else {
        return;
      };
      if locked.store.group_chats[g_idx].workflow_mode != GroupWorkflowMode::A2aRelay
        || hop_depth >= locked.store.group_chats[g_idx].max_relay_hops.clamp(1, 3)
        || !locked.store.group_chats[g_idx].messages.iter().any(|message| message.id == msg_id)
      {
        return;
      }
      let eligible_members = Self::collect_group_eligible_members_locked(&locked, g_idx);
      let mut visited: Vec<AccountKey> = locked.store.group_chats[g_idx].messages.iter()
        .filter(|message| message.task.as_ref().is_some_and(|task| {
          task.kind == GroupTaskKind::A2aRelay && task.user_msg_id == user_msg_id
        }))
        .filter_map(|message| message.sender.clone())
        .collect();
      visited.push(actual_key.clone());
      let next_targets = Self::select_a2a_relay_targets(
        &reply_text,
        &actual_key,
        &eligible_members,
        &visited,
        2,
      );
      if next_targets.is_empty() {
        return;
      }

      let speaker_raw_alias = Self::resolve_member_alias_locked(&locked, &actual_key)
        .unwrap_or_else(|| actual_key.uuid.chars().take(6).collect());
      let speaker_alias = Self::format_disambiguated_member_mention_token(
        &actual_key,
        &speaker_raw_alias,
        &eligible_members,
      );
      let next_hop = hop_depth + 1;
      let stage_label = format!("A2A 接力 #{next_hop}");

      let ts = now_ms();
      let snippet: String = reply_text.trim().chars().take(2000).collect();
      let relay_prompt = format!(
        "请接力回应上一跳「{speaker_alias}」的协作结果：\n{snippet}"
      );
      let mut spawned = Vec::with_capacity(next_targets.len());
      let previous_len = locked.store.group_chats[g_idx].messages.len();
      for (offset, target_key) in next_targets.into_iter().enumerate() {
        let alias = Self::resolve_member_alias_locked(&locked, &target_key)
          .unwrap_or_else(|| target_key.uuid.chars().take(6).collect());
        let reply_msg_id = Uuid::new_v4().hyphenated().to_string();
        locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
          id: reply_msg_id.clone(),
          role: "assistant".to_string(),
          sender: Some(target_key.clone()),
          sender_name: alias,
          content: String::new(),
          created_at_ms: ts + (offset as u64) + 1,
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: Some(stage_label.clone()),
          hop_depth: next_hop,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: Some(Box::new(GroupReplyTask::new(&user_msg_id, &relay_prompt, GroupTaskKind::A2aRelay))),
        });
        spawned.push((target_key, reply_msg_id, relay_prompt.clone()));
      }
      if locked.persist_metadata().is_err() {
        locked.store.group_chats[g_idx].messages.truncate(previous_len);
        return;
      }
      let snap = Self::snapshot_from_locked(&locked);
      Some((snap, spawned, next_hop))
    };

    if let Some((snap, spawned, next_hop)) = next_hops {
      self.emit_snapshot(&app, &snap);
      for (target_key, new_msg_id, relay_prompt) in spawned {
        let mgr = Arc::clone(&self);
        let app_h = app.clone();
        let gid = group_id.clone();
        let uid = user_msg_id.clone();
        tauri::async_runtime::spawn(mgr.run_group_a2a_chain(
          app_h,
          gid,
          target_key,
          new_msg_id,
          uid,
          relay_prompt,
          next_hop,
          None,
        ));
      }
    }
    })
  }

  pub(super) fn commander_workers(
    locked: &InnerState,
    group_index: usize,
    commander_key: &AccountKey,
  ) -> Vec<crate::group_orchestrator::CommanderWorker> {
      let group = &locked.store.group_chats[group_index];
      let eligible = Self::collect_group_eligible_members_locked(locked, group_index);
      let mut workers = Vec::new();
      for (wk, walias) in &eligible {
        if wk == commander_key {
          continue;
        }
        let slot = crate::group_orchestrator::slot_label(workers.len());
        let provider_short = Self::channel_display_label_locked(locked, &wk.provider_id);
        let display_tag =
          Self::format_disambiguated_member_mention_token(wk, walias, &eligible);
        let role_desc = group
          .member_roles
          .iter()
          .find(|mr| mr.member == *wk)
          .map(|mr| mr.role.trim().to_string())
          .filter(|r| !r.is_empty());
        workers.push(crate::group_orchestrator::CommanderWorker {
          key: wk.clone(),
          slot,
          alias: walias.clone(),
          provider_short,
          display_tag,
          role: role_desc,
        });
      }
      workers
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn run_group_commander_pipeline(
    self: Arc<Self>,
    app: AppHandle,
    group_id: String,
    user_msg_id: String,
    raw_user_content: String,
    commander_key: AccountKey,
    initial_cmd_msg_id: String,
    initial_auto_ch: Option<ProviderId>,
    recovered_reply: Option<(String, u8)>,
  ) {
    let run_lock = {
      let mut locked = self.inner.lock().await;
      locked.group_commander_locks.retain(|_, lock| lock.strong_count() > 0);
      let entry = locked.group_commander_locks.entry((group_id.clone(), user_msg_id.clone())).or_default();
      entry.upgrade().unwrap_or_else(|| {
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        *entry = Arc::downgrade(&lock);
        lock
      })
    };
    let Ok(_run_guard) = run_lock.try_lock() else { return };
    let (max_rounds, commander_alias, workers, saved_instruction) = {
      let mut locked = self.inner.lock().await;
      let Some(group_index) = locked.store.group_chats.iter().position(|group| group.id == group_id)
      else {
        return;
      };
      let max_rounds = locked.store.group_chats[group_index].max_relay_hops.clamp(1, 3);
      let commander_alias = Self::resolve_member_alias_locked(&locked, &commander_key)
        .unwrap_or_else(|| "指挥官".to_string());
      let workers = Self::commander_workers(&locked, group_index, &commander_key);
      let Some(task) = locked.store.group_chats[group_index].messages.iter_mut()
        .find(|message| message.id == initial_cmd_msg_id)
        .and_then(|message| message.task.as_mut())
      else {
        return;
      };
      let max_rounds = *task.commander_round_limit.get_or_insert(max_rounds);
      if task.kind == GroupTaskKind::CommanderPlan && task.instruction.is_none() {
        task.await_dispatch = commander_key.provider_id.capabilities().async_dispatch && !workers.is_empty();
      }
      (max_rounds, commander_alias, workers, task.instruction.clone())
    };

    let init_stage = saved_instruction.unwrap_or_else(|| crate::group_orchestrator::build_commander_system_instruction(
      1,
      max_rounds,
      &raw_user_content,
      &workers,
      commander_key.provider_id.capabilities().weak_context,
    ));
    let (actual_cmd_key, first_reply, start_round) = if let Some((reply, completed_round)) = recovered_reply {
      (commander_key, reply, completed_round + 1)
    } else {
      let Some((actual_key, reply)) = self
        .run_group_member_turn_with_failover(
          &app, &group_id, &commander_key, &initial_cmd_msg_id, &user_msg_id, &raw_user_content,
          Some(&init_stage), None, None, 0, initial_auto_ch.as_ref(),
        ).await
      else {
        return;
      };
      (actual_key, reply, 1)
    };

    if actual_cmd_key.provider_id.capabilities().weak_context {
      let display_first =
        crate::group_orchestrator::replace_slot_mentions_for_display(&first_reply, &workers);
      if display_first != first_reply {
        self
          .update_group_message_state(
            &app,
            &group_id,
            &initial_cmd_msg_id,
            GroupReplyStatus::Done,
            Some(display_first),
            Some(None),
            true,
          )
          .await;
      }
    }

    let mut pending_plan =
      crate::group_orchestrator::parse_commander_plan(&first_reply, &workers, &actual_cmd_key);
    if matches!(pending_plan, crate::group_orchestrator::CommanderPlan::FinalAnswer(_)) {
      // 指挥官直接给出最终答复（无派单）：结论摘要同步回单聊本地记录。
      self.inject_group_summary_to_direct(
        &app, &group_id, &actual_cmd_key, &user_msg_id, 0, &first_reply,
      ).await;
    }

    for round in start_round..=max_rounds {
      let tasks = match pending_plan {
        crate::group_orchestrator::CommanderPlan::Dispatch { tasks, .. } => tasks,
        crate::group_orchestrator::CommanderPlan::FinalAnswer(_) => Vec::new(),
      };

      let worker_jobs = {
        let mut locked = self.inner.lock().await;
        let Some(g_idx) = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
        else {
          return;
        };
        let messages = &locked.store.group_chats[g_idx].messages;
        if !messages.iter().any(|message| message.id == initial_cmd_msg_id) {
          return;
        }
        let same_round = |message: &GroupChatMessage, kind| {
          message.hop_depth == round && message.task.as_ref().is_some_and(|task| {
            task.kind == kind && task.user_msg_id == user_msg_id
          })
        };
        if messages.iter().any(|message| same_round(message, GroupTaskKind::CommanderSummary)) {
          return;
        }
        let already_dispatched = messages.iter().any(|message| same_round(message, GroupTaskKind::CommanderWorker));
        if already_dispatched && messages.iter().any(|message|
          same_round(message, GroupTaskKind::CommanderWorker) &&
            matches!(message.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming)
        ) {
          return;
        }
        if already_dispatched {
          None
        } else {
        if tasks.is_empty() {
          break;
        }
        let previous_len = messages.len();
        let ts = now_ms();
        let stage_label = format!("指挥派单 · R{round}");
        let mut created = Vec::with_capacity(tasks.len());
        for (offset, task) in tasks.into_iter().enumerate() {
          let w_msg_id = Uuid::new_v4().hyphenated().to_string();
          let inst = crate::group_orchestrator::build_worker_task_instruction(
            &commander_alias,
            &raw_user_content,
            &task.instruction,
            task.target_member.provider_id.capabilities().weak_context,
          );
          let mut reply_task = GroupReplyTask::new(&user_msg_id, &raw_user_content, GroupTaskKind::CommanderWorker);
          reply_task.instruction = Some(inst.clone());
          reply_task.worker_label = Some((task.target_slot, task.target_display_tag));
          locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
            id: w_msg_id.clone(),
            role: "assistant".to_string(),
            sender: Some(task.target_member.clone()),
            sender_name: task.target_alias.clone(),
            content: String::new(),
            created_at_ms: ts + (offset as u64) + 1,
            status: GroupReplyStatus::Queued,
            targets: Vec::new(),
            error: None,
            stage_label: Some(stage_label.clone()),
            hop_depth: round,
            auto_routed_channel: None,
            media: Vec::new(),
            pending_approval: None,
            remote_id: None,
            note_actions: Vec::new(),
            reply_to_id: None,
            task: Some(Box::new(reply_task)),
          });
          created.push((task.target_member, w_msg_id, inst));
        }
        if locked.persist_metadata().is_err() {
          locked.store.group_chats[g_idx].messages.truncate(previous_len);
          return;
        }
        Some((Self::snapshot_from_locked(&locked), created))
        }
      };

      if let Some((snapshot, jobs)) = worker_jobs {
        self.emit_snapshot(&app, &snapshot);
        self.spawn_group_stage_watcher(
          &app,
          group_id.clone(),
          user_msg_id.clone(),
          round,
          jobs.iter().map(|(_, msg_id, _)| msg_id.clone()).collect(),
        );
        // 工人改 JoinHandle 并行 + 30s 软截止先汇总：timeout 只
        // 结束等待，JoinHandle drop 即 detach，工人 future 本体
        // 不取消、继续候场，迟到回复填回原气泡并由阶段 watcher
        // 补报；本轮汇总只跑一次（summary 消息已建即防二次汇总）。
        let handles: Vec<_> = jobs
          .into_iter()
          .map(|(member, msg_id, instruction)| {
            let manager = Arc::clone(&self);
            let app = app.clone();
            let group_id = group_id.clone();
            let user_msg_id = user_msg_id.clone();
            let prompt = raw_user_content.clone();
            tauri::async_runtime::spawn(async move {
              manager
                .run_group_member_turn_with_failover(
                  &app,
                  &group_id,
                  &member,
                  &msg_id,
                  &user_msg_id,
                  &prompt,
                  Some(&instruction),
                  None,
                  None,
                  round,
                  None,
                )
                .await
            })
          })
          .collect();
        let _ = tokio::time::timeout(
          std::time::Duration::from_secs(30),
          futures_util::future::join_all(handles),
        )
        .await;
      }

      let (synth_msg_id, synth_inst) = {
        let mut locked = self.inner.lock().await;
        let Some(g_idx) = locked
          .store
          .group_chats
          .iter()
          .position(|g| g.id == group_id)
        else {
          return;
        };
        let group = &locked.store.group_chats[g_idx];
        let Ok(worker_outcomes) = Self::commander_worker_results(group, &user_msg_id, round, true)
        else {
          return;
        };
        let synth_inst = crate::group_orchestrator::build_commander_synthesis_instruction(
          round, max_rounds, &raw_user_content, &worker_outcomes, actual_cmd_key.provider_id.capabilities().weak_context,
        );
        let sid = Uuid::new_v4().hyphenated().to_string();
        let stage_label = format!("指挥汇总 · R{round}");
        let mut task = GroupReplyTask::new(&user_msg_id, &raw_user_content, GroupTaskKind::CommanderSummary);
        task.instruction = Some(synth_inst.clone());
        task.await_dispatch = actual_cmd_key.provider_id.capabilities().async_dispatch && round < max_rounds;
        task.commander_round_limit = Some(max_rounds);
        locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
          id: sid.clone(),
          role: "assistant".to_string(),
          sender: Some(actual_cmd_key.clone()),
          sender_name: commander_alias.clone(),
          content: String::new(),
          created_at_ms: now_ms(),
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: Some(stage_label),
          hop_depth: round,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
          reply_to_id: None,
          task: Some(Box::new(task)),
        });
        if locked.persist_metadata().is_err() {
          locked.store.group_chats[g_idx].messages.pop();
          return;
        }
        self.emit_snapshot(&app, &Self::snapshot_from_locked(&locked));
        (sid, synth_inst)
      };

      let Some((_, synth_reply)) = self
        .run_group_member_turn_with_failover(
          &app,
          &group_id,
          &actual_cmd_key,
          &synth_msg_id,
          &user_msg_id,
          &raw_user_content,
          Some(&synth_inst),
          None,
          None,
          round,
          None,
        )
        .await
      else {
        break;
      };

      if actual_cmd_key.provider_id.capabilities().weak_context {
        let display_synth =
          crate::group_orchestrator::replace_slot_mentions_for_display(&synth_reply, &workers);
        if display_synth != synth_reply {
          self
            .update_group_message_state(
              &app,
              &group_id,
              &synth_msg_id,
              GroupReplyStatus::Done,
              Some(display_synth),
              Some(None),
              true,
            )
            .await;
        }
      }

      self.inject_group_summary_to_direct(
        &app, &group_id, &actual_cmd_key, &user_msg_id, round, &synth_reply,
      ).await;
      if round >= max_rounds {
        break;
      }
      pending_plan =
        crate::group_orchestrator::parse_commander_plan(&synth_reply, &workers, &actual_cmd_key);
    }
  }

  #[cfg(not(desktop))]
  async fn eval_hidden_json(
    app: &AppHandle,
    uuid: &str,
    js: &str,
  ) -> Option<(serde_json::Value, Option<String>)> {
    let resp = crate::platform::mobile::eval_hidden_session_js(app, uuid, js)
      .await
      .ok()?;
    let raw = resp.result?;
    let val = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    Some((val, resp.url))
  }

  /// Mobile group-chat turn for web members via a hidden account
  /// WebView. Mirrors the desktop flow (prompt build, send JS, poll JS,
  /// streaming updates, thread binding) minus attachments/media.
  #[cfg(not(desktop))]
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn execute_mobile_webview_member_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    msg_id: &str,
    user_msg_id: &str,
    raw_user_content: &str,
    stage_instruction: Option<&str>,
    attachment: Option<&GroupAttachment>,
    hop_depth: u8,
    context_retry: Option<(String, Option<String>)>,
  ) -> Option<String> {
    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Sending,
        None,
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let fail = |mgr: Arc<Self>, app: AppHandle, group_id: String, msg_id: String, status: GroupReplyStatus, err: String| async move {
      mgr
        .update_group_message_state(&app, &group_id, &msg_id, status, Some(String::new()), Some(Some(err)), true)
        .await;
    };

    let (account, spec, bound_url, app_data_dir, proxy_url) = {
      let locked = self.inner.lock().await;
      let Some(account) = Self::find_group_member_account_locked(&locked, member_key).cloned() else {
        drop(locked);
        fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, "账号不存在或已被移除".to_string()).await;
        return None;
      };
      if account.auth_state == AuthState::LoggedOut {
        drop(locked);
        fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::NeedsAuth, "该账号当前处于未登录状态，请先前往单聊登录".to_string()).await;
        return None;
      }
      let Some(spec) = resolve_provider(&member_key.provider_id) else {
        return None;
      };
      let bound = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
        .map(|tb| tb.thread_url.clone());
      let proxy = Self::resolve_account_effective_proxy(&locked.store, &account)
        .ok()
        .flatten()
        .and_then(|u| crate::proxy_bridge::resolve_local_http_proxy(&u).ok())
        .map(|u| platform::format_account_proxy(&u));
      (account, spec, bound, locked.app_data_dir.clone(), proxy)
    };

    let uuid = account.uuid.clone();
    let context_old_url = context_retry.as_ref().and_then(|(_, old)| old.clone());
    let bound_url = if context_retry.is_some() {
      None // context 续答：强制新对话，不回旧线程
    } else {
      bound_url.filter(|u| Url::parse(u).is_ok_and(|parsed| parsed.scheme() == "https"))
    };
    let has_bound_thread = bound_url.is_some();
    // No bound group thread yet: open the provider's new-chat page, not
    // whatever conversation the site would restore into the entry URL.
    let fresh_entry_url =
      fresh_web_entry_url(&member_key.provider_id, &spec.info.entry_url);
    let entry_url = bound_url.clone().unwrap_or_else(|| fresh_entry_url.clone());
    let init_script = {
      let tz = account
        .timezone
        .as_deref()
        .map(platform::build_timezone_override_init_js)
        .unwrap_or_default();
      format!("{tz}\n{}", BACKGROUND_RAF_INIT_JS)
    };
    let payload = crate::platform::mobile::OpenHiddenSessionPayload {
      uuid: uuid.clone(),
      entry_url: entry_url.clone(),
      allowed_hosts: spec.allowed_hosts.clone(),
      proxy_url,
      init_script: Some(init_script),
    };
    if let Err(err) = crate::platform::mobile::open_hidden_session(app, payload).await {
      fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, format!("启动网页成员页面失败：{err}")).await;
      return None;
    }

    // Bound group thread: stable view id so context delivery bookkeeping
    // survives across turns and the commander/member only receives
    // incremental context (the dedicated conversation already holds the
    // rest). Unbound (fresh conversation): unique view forces full sync.
    let view_instance_id = if has_bound_thread {
      0
    } else {
      self.view_counter.fetch_add(1, Ordering::SeqCst)
    };
    let Some((_, _, prompt_text, fingerprint, context_ids)) = self
      .build_turn_prompt_for_member(
        group_id,
        member_key,
        view_instance_id,
        msg_id,
        user_msg_id,
        raw_user_content,
        stage_instruction,
        hop_depth,
      )
      .await
    else {
      return None;
    };
    let prompt_text = match &context_retry {
      Some((summary_prompt, _)) => summary_prompt.clone(),
      None => prompt_text,
    };
    let _ = attachment;

    let host = Url::parse(&entry_url)
      .ok()
      .and_then(|u| u.host_str().map(str::to_string))
      .unwrap_or_default();
    let mut adapter = site_adapters::resolve_adapter_for_host(&app_data_dir, &host);
    if member_key.provider_id.as_str() == "chatgpt" || member_key.provider_id.as_str() == "codex" {
      // chatgpt.com resolves to the Dot adapter; never navigate a plain
      // ChatGPT member into /dots.
      adapter.new_chat_url = None;
      adapter.new_chat_selectors.clear();
    }

    if !has_bound_thread {
      // First group turn for this member: force a brand-new conversation
      // and bind it as the group-dedicated thread. If we cannot confirm
      // a fresh thread, fail instead of writing into the user's daily
      // conversation (other users may run this AI as their main chat).
      let prepare_js = build_prepare_fresh_thread_js(&adapter, Some(&fresh_entry_url));
      let mut confirmed_fresh = false;
      for _ in 0..14 {
        match Self::eval_hidden_json(app, &uuid, &prepare_js).await {
          Some((res, _)) => {
            match res.get("state").and_then(|v| v.as_str()).unwrap_or("") {
              "fresh" => {
                let cur = res.get("url").and_then(|v| v.as_str()).unwrap_or("");
                if context_old_url.as_deref().is_some_and(|old| urls_same_thread(cur, old)) {
                  tokio::time::sleep(std::time::Duration::from_millis(750)).await;
                } else {
                  confirmed_fresh = true;
                  break;
                }
              }
              "clicked" | "navigated" => {
                tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
              }
              _ => {
                tokio::time::sleep(std::time::Duration::from_millis(750)).await;
              }
            }
          }
          None => {
            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
          }
        }
      }
      if !confirmed_fresh {
        fail(
          Arc::clone(self),
          app.clone(),
          group_id.to_string(),
          msg_id.to_string(),
          GroupReplyStatus::Error,
          "未能确认已开启新对话，为避免写进该账号日常对话已取消发送，请前往该账号页面手动新开对话后重试".to_string(),
        )
        .await;
        return None;
      }
    }

    if let Err(error) = self
      .store_group_submission(group_id, msg_id, None, true, Some(&prompt_text))
      .await
    {
      fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, error).await;
      return None;
    }

    // Wait for the composer (page may still be loading / hydrating).
    let send_js = build_group_send_js(&adapter, msg_id, &prompt_text);
    let mut send_res_opt = None;
    for attempt in 0..40 {
      match Self::eval_hidden_json(app, &uuid, &send_js).await {
        Some((res, _)) => {
          let ok = res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
          let status_str = res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
          if ok || status_str != "no_composer" || attempt == 39 {
            send_res_opt = Some(res);
            break;
          }
        }
        None => {
          if attempt == 39 {
            break;
          }
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(750)).await;
    }
    let Some(send_res) = send_res_opt else {
      let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
      fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, "网页成员页面无响应，请前往单聊确认登录状态后重试".to_string()).await;
      return None;
    };
    if send_res.get("ok").and_then(|v| v.as_bool()) != Some(true) {
      let status_str = send_res.get("status").and_then(|v| v.as_str()).unwrap_or("error");
      if matches!(status_str, "no_composer" | "logged_out" | "needs_auth" | "page_error" | "usage_limit") {
        let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
      }
      let raw_err = send_res
        .get("error")
        .and_then(|v| v.as_str())
        .filter(|e| !e.trim().is_empty())
        .unwrap_or("向该账号发送消息失败，请前往单聊确认状态")
        .to_string();
      if status_str == "usage_limit"
        && context_limit_should_retry(
          send_res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"),
          context_retry.is_some(),
        )
      {
        let summary = self.build_context_recovery_prompt(group_id, msg_id, raw_user_content, stage_instruction).await;
        let old_bound = {
          let locked = self.inner.lock().await;
          locked.store.group_chats.iter().find(|g| g.id == group_id)
            .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
            .map(|tb| tb.thread_url.clone())
        };
        return Box::pin(self.execute_mobile_webview_member_turn(
          app, group_id, member_key, msg_id, user_msg_id, raw_user_content,
          stage_instruction, attachment, hop_depth, Some((summary, old_bound)),
        )).await;
      }
      let err_msg = if status_str == "usage_limit" {
        let label = if account.alias.trim().is_empty() { member_key.provider_id.as_str() } else { account.alias.as_str() };
        usage_limit_notice(label, send_res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"), &raw_err)
      } else { raw_err };
      let status = if status_str == "logged_out" || status_str == "needs_auth" {
        GroupReplyStatus::NeedsAuth
      } else {
        GroupReplyStatus::Error
      };
      fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), status, err_msg).await;
      return None;
    }

    if !self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Streaming,
        Some(String::new()),
        Some(None),
        false,
      )
      .await
    {
      return None;
    }

    let poll_js = build_group_poll_js(&adapter, msg_id);
    let mut last_text = String::new();
    let mut last_transient = false;
    let mut eval_misses = 0usize;
    let mut delivered_context = Some(context_ids);
    for _ in 0..560 {
      tokio::time::sleep(std::time::Duration::from_millis(500)).await;
      let Some((res, cur_url)) = Self::eval_hidden_json(app, &uuid, &poll_js).await else {
        eval_misses += 1;
        if eval_misses < 8 {
          continue;
        }
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Error,
            Some(if last_transient { String::new() } else { last_text }),
            Some(Some("网页成员页面连接中断，请重试".to_string())),
            true,
          )
          .await;
        return None;
      };
      eval_misses = 0;
      let state = res.get("state").and_then(|v| v.as_str()).unwrap_or("streaming");
      let mut is_transient = res.get("transient").and_then(|v| v.as_bool()).unwrap_or(false);
      let raw_text = res
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
      let mut text = if is_transient {
        raw_text
      } else {
        // 剥头部站点警告（额度/模型切换/免责声明横幅），只剥头部。
        crate::site_adapters::strip_leading_site_warning(
          &Self::clean_extracted_reply_text(&raw_text),
        )
      };
      // 排队兜底：JS 没标 transient 时，纯排队提示也不许当回复。
      if !is_transient && crate::site_adapters::is_queue_status_text(&text) {
        is_transient = true;
        text = crate::site_adapters::queue_progress_text(&text);
      }
      let err_opt = res
        .get("error")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

      if !text.is_empty() && text != last_text {
        last_text = text.clone();
        last_transient = is_transient;
        self
          .update_group_message_state(
            app,
            group_id,
            msg_id,
            GroupReplyStatus::Streaming,
            Some(text.clone()),
            Some(None),
            false,
          )
          .await;
      }
      if state == "done" || (!is_transient && !text.is_empty() && state == "streaming") {
        if let Some(ids) = delivered_context.take() {
          self
            .record_group_context_delivery(group_id, member_key, msg_id, view_instance_id, fingerprint, ids)
            .await;
        }
      }

      match state {
        "done" => {
          // transient（生成中状态词）不许当最终回复（与桌面口径统一）。
          let final_text = if !text.is_empty() && !is_transient {
            text
          } else if !last_transient {
            last_text
          } else {
            String::new()
          };
          if context_retry.is_some()
            && cur_url.as_deref().is_some_and(|u| {
              context_old_url.as_deref().is_some_and(|old| urls_same_thread(u, old))
            })
          {
            fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error,
              "上下文已达上限，自动新开对话未能确认（页面仍停在旧对话），已取消续答以免写进日常对话；请手动新开群聊或换成员继续".to_string()).await;
            return None;
          }
          if let Some(url) = cur_url.filter(|u| {
            adapter
              .thread_url_patterns
              .iter()
              .any(|pat| !pat.is_empty() && u.contains(pat))
          }) {
            self
              .save_group_thread_url_binding(app, group_id, member_key, url)
              .await;
          }
          if crate::reply_capture::is_empty_reply(&final_text, 0) {
            fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error,
              "这轮没有抓取到可显示的回复，请重试。".to_string()).await;
            return None;
          }
          self
            .update_group_message_state(
              app,
              group_id,
              msg_id,
              GroupReplyStatus::Done,
              Some(final_text.clone()),
              Some(None),
              true,
            )
            .await;
          return Some(final_text);
        }
        "usage_limit" => {
          if context_limit_should_retry(
            res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"),
            context_retry.is_some(),
          ) {
            let _ = self.store_group_submission(group_id, msg_id, None, false, None).await;
            let summary = self.build_context_recovery_prompt(group_id, msg_id, raw_user_content, stage_instruction).await;
            let old_bound = {
              let locked = self.inner.lock().await;
              locked.store.group_chats.iter().find(|g| g.id == group_id)
                .and_then(|g| g.thread_bindings.iter().find(|tb| &tb.member == member_key))
                .map(|tb| tb.thread_url.clone())
            };
            return Box::pin(self.execute_mobile_webview_member_turn(
              app, group_id, member_key, msg_id, user_msg_id, raw_user_content,
              stage_instruction, attachment, hop_depth, Some((summary, old_bound)),
            )).await;
          }
          let label = if account.alias.trim().is_empty() { member_key.provider_id.as_str() } else { account.alias.as_str() };
          let notice = usage_limit_notice(label, res.get("limitKind").and_then(|v| v.as_str()).unwrap_or("message"), err_opt.as_deref().unwrap_or(""));
          fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, notice).await;
          return None;
        }
        "needs_auth" => {
          fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::NeedsAuth, err_opt.unwrap_or_else(|| "检测到授权确认弹窗，请前往该账号单聊点击允许".to_string())).await;
          return None;
        }
        "stalled_retry" => {
          fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, "发送后页面未发出，请前往单聊检查网络后重试".to_string()).await;
          return None;
        }
        "error" => {
          fail(Arc::clone(self), app.clone(), group_id.to_string(), msg_id.to_string(), GroupReplyStatus::Error, err_opt.unwrap_or_else(|| "生成回复失败".to_string())).await;
          return None;
        }
        _ => {}
      }
    }
    self
      .update_group_message_state(
        app,
        group_id,
        msg_id,
        GroupReplyStatus::Error,
        Some(if last_transient { String::new() } else { last_text }),
        Some(Some("等待网页成员回复超时，请重试".to_string())),
        true,
      )
      .await;
    None
  }

}

#[cfg(test)]
mod protocol_followup_tests {
  use super::*;

  #[test]
  fn followup_bubbles_keep_pure_link_second_bubble_and_dedupe_id_text() {
    let existing = vec!["链接是 https://example.com/x 单独发你".to_string()];
    let bubbles = vec![
      (Some("m1".to_string()), "链接是 https://example.com/x 单独发你".to_string()),
      (Some("m2".to_string()), "https://example.com/x".to_string()),
      (Some("m2".to_string()), "https://example.com/x".to_string()),
      (Some("m3".to_string()), "https://example.com/x".to_string()),
    ];
    let fresh = protocol_followup_new_bubbles(&existing, &bubbles);
    // m2 纯链接保留；同 id+文本重复去掉；不同 id 的同链接气泡保留。
    assert_eq!(fresh.len(), 2);
    assert_eq!(fresh[0].1, "https://example.com/x");
  }

  #[test]
  fn followup_bubbles_only_append_uncovered_paragraphs() {
    let existing = vec!["第一条".to_string()];
    let bubbles = vec![(None, "第一条\n\n第二条".to_string())];
    let fresh = protocol_followup_new_bubbles(&existing, &bubbles);
    assert_eq!(fresh, vec![(None, "第二条".to_string())]);
  }

  #[test]
  fn split_trailing_pure_link_bubble_for_display() {
    // 两气泡在 Done 前合并成一段时，非指挥官一行折叠只露第一条；
    // 尾部纯链接段必须拆成独立 reply_to 气泡显示。
    assert_eq!(
      split_trailing_pure_link_bubble("在\n\nhttps://www.baidu.com"),
      Some(("在".to_string(), "https://www.baidu.com".to_string()))
    );
    assert_eq!(split_trailing_pure_link_bubble("只有一条 https://www.baidu.com"), None);
    assert_eq!(split_trailing_pure_link_bubble("第一段\n\n第二段说明"), None);
    assert_eq!(split_trailing_pure_link_bubble("https://www.baidu.com"), None);
  }

  #[test]
  fn stage_watcher_deadlines_labels_and_content() {
    assert_eq!(SessionManager::stage_deadline_secs(StageMemberKind::Api), 10);
    assert_eq!(SessionManager::stage_deadline_secs(StageMemberKind::Protocol), 15);
    assert_eq!(SessionManager::stage_deadline_secs(StageMemberKind::Web), 30);
    assert_eq!(
      SessionManager::stage_pending_label(GroupReplyStatus::Queued, false),
      "候场未发送"
    );
    assert_eq!(
      SessionManager::stage_pending_label(GroupReplyStatus::Streaming, false),
      "已发送排队"
    );
    assert_eq!(
      SessionManager::stage_pending_label(GroupReplyStatus::Streaming, true),
      "待确认"
    );
    assert_eq!(
      SessionManager::stage_pending_label(GroupReplyStatus::WaitingApproval, false),
      "待确认"
    );
    let stage = SessionManager::build_stage_conclusion_content(
      &["甲".to_string()],
      &[],
      &[("乙".to_string(), "候场未发送".to_string())],
      2,
      &[],
      false,
    );
    assert!(stage.contains("【阶段结论】已回复 1/2（甲）"), "{stage}");
    assert!(stage.contains("乙（候场未发送）"), "{stage}");
    assert!(stage.contains("软截止不取消等待"), "{stage}");
    let late = SessionManager::build_stage_conclusion_content(
      &["甲".to_string(), "乙".to_string()],
      &[],
      &[("丙".to_string(), "已发送排队".to_string())],
      3,
      &["乙".to_string()],
      true,
    );
    assert!(late.starts_with("补报：乙 已回复。"), "{late}");
    assert!(late.contains("第二阶"), "{late}");
    let all = SessionManager::build_stage_conclusion_content(
      &["甲".to_string(), "乙".to_string()],
      &["丙".to_string()],
      &[],
      3,
      &[],
      false,
    );
    assert!(all.contains("【全部回复】2/3"), "{all}");
    assert!(all.contains("未成功：丙"), "{all}");
  }

  #[test]
  fn context_retry_only_for_context_kind_once() {
    assert!(context_limit_should_retry("context", false));
    assert!(!context_limit_should_retry("context", true));
    for kind in ["message", "daily", "rate", "image"] {
      assert!(!context_limit_should_retry(kind, false));
    }
    let prompt = format_context_recovery_prompt(
      &[("用户".to_string(), "旧问题".to_string())],
      "新问题",
      Some("只答结论"),
    );
    assert!(prompt.contains("旧问题") && prompt.contains("新问题") && prompt.contains("只答结论"));
    assert!(urls_same_thread("https://chatgpt.com/c/abc/", "https://chatgpt.com/c/abc"));
    assert!(!urls_same_thread("https://chatgpt.com/c/abc", "https://chatgpt.com/c/def"));
  }
}
