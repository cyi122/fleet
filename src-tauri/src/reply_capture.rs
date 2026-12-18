//! 通用回复抓取核：所有成员类型（原生协议 / 网页 / API / CLI）共用的
//! 气泡合并、去重、拆分、空回复判定与同步重试节奏。
//!
//! 设计原则（2026-12-18 老大要求）：修复要彻底解决、不是为了某个特定
//! 组员。新成员接入时只在 `providers::ProviderId::capabilities()` 注册
//! 能力标志，抓取/合并/拆分/回拉兜底/同步重试自动套用本模块，
//! 不再在执行层写 `if is_xxx()` 特判。各协议文件只保留真协议差异
//! （帧格式、鉴权、会话 id 语义、媒体解析）。

use std::collections::HashSet;

/// 整段是否为纯链接（http/https 且无空白）。
pub fn is_pure_link(text: &str) -> bool {
  let t = text.trim();
  (t.starts_with("https://") || t.starts_with("http://")) && !t.chars().any(char::is_whitespace)
}

/// `needle` 是否已被本地已有文本覆盖。
/// 纯链接只认整段相等去重：第一气泡提到链接、第二气泡单独发同一
/// 链接时保留第二条；普通文本认子串覆盖（累计型气泡）。
pub fn text_covered_by(existing: &[String], needle: &str) -> bool {
  let n = needle.trim();
  if n.is_empty() {
    return true;
  }
  if existing
    .iter()
    .any(|e| e.split("\n\n").any(|para| para.trim() == n))
  {
    return true;
  }
  // 短段落（≤2 字，如被切成独立段的首字「截」）不认子串覆盖：
  // 正文里有「截图」就会把首字段吞掉、首字干净丢失。短段只认
  // 上面的整段相等。
  if n.chars().count() <= 2 {
    // 例外：短段是某段的开头且该段只多 ≤2 字（流式残影
    // 「收到」vs 完整「收到！」）仍算覆盖；埋在长句中间的
    // 子串（「截」在「截图工具」里）不算。
    return existing.iter().any(|e| {
      e.split("\n\n").any(|para| {
        let para = para.trim();
        para.starts_with(n) && para.chars().count() <= n.chars().count() + 2
      })
    });
  }
  !is_pure_link(n) && existing.iter().any(|e| e.contains(n))
}

/// 归一化核心文本：去空白、去代码围栏行。同一回复的不同表示
/// （纯文本版 / 带 ```fleet-phone 围栏版 / 分段版）靠它对齐，
/// 原始长度不能当完整度——缺首字但带围栏的版本更长，旧逻辑
/// 按长度选它，首字就丢了（真机小豆「截：先调用…」变「：…」）。
pub fn compact_reply_text(text: &str) -> String {
  text
    .lines()
    .filter(|line| !line.trim_start().starts_with("```"))
    .flat_map(|line| line.chars())
    .filter(|c| !c.is_whitespace())
    .collect()
}

/// `missing` 是否是 `complete` 缺了短首字/首段的版本：归一化后
/// missing 是 complete 的后缀、且缺的头 ≤16 字。返回补回首字
/// 后的 missing（保留 missing 自己的分段/围栏）。
pub fn restore_head_prefix(complete: &str, missing: &str) -> Option<String> {
  let c = compact_reply_text(complete);
  let m = compact_reply_text(missing);
  if m.is_empty() || c.is_empty() || m.starts_with(&c) {
    return None;
  }
  // missing = core + 额外内容（代码块/后续段落），complete =
  // 短首字 + core：core 是 missing 的前缀即判定缺首字。
  // 也覆盖 missing 恰为 complete 后缀（无额外内容）的形态。
  let c_chars: Vec<(usize, char)> = c.char_indices().collect();
  for head_chars in 1..=16usize.min(c_chars.len().saturating_sub(1)) {
    let byte_pos = c_chars[head_chars].0;
    let (head, core) = c.split_at(byte_pos);
    if !core.is_empty() && m.starts_with(core) {
      return Some(format!("{head}{}", missing.trim_start()));
    }
  }
  None
}

/// 在同一回复的多个表示里选最完整的一份：归一化互含取包含者，
/// 差首字取带首字者（哪怕缺字版带围栏更长），其余取归一化更长者。
/// 所有成员/所有表示共用，合并永不缩水、首字永不被选输。
pub fn pick_complete_reply<'a>(candidates: &[&'a str]) -> &'a str {
  let mut best: &str = "";
  for cand in candidates {
    if cand.trim().is_empty() {
      continue;
    }
    if best.trim().is_empty() {
      best = cand;
      continue;
    }
    let cb = compact_reply_text(best);
    let cc = compact_reply_text(cand);
    if cb == cc {
      if cand.len() > best.len() {
        best = cand;
      }
    } else if cc.contains(&cb) {
      best = cand;
    } else if cb.contains(&cc) {
      // best 已包含 cand，保持
    } else if restore_head_prefix(cand, best).is_some() {
      best = cand;
    } else if restore_head_prefix(best, cand).is_some() {
      // best 带首字、cand 缺首字，保持（哪怕 cand 原始更长）
    } else if cc.chars().count() > cb.chars().count() {
      best = cand;
    }
  }
  best
}

/// 从历史回拉气泡里挑出本地还没有的新气泡：id+文本去重，
/// 累计型气泡只补未覆盖段落，纯链接放宽（见上）。
/// 有 id 的气泡只与本地原有文本比对：不同 id 的同文本气泡是两条
/// 真气泡，不能被先补入的那条吞掉；无 id 时才与已补入文本去重。
pub fn followup_new_bubbles(
  existing: &[String],
  bubbles: &[(Option<String>, String)],
) -> Vec<(Option<String>, String)> {
  let mut seen_id_text: HashSet<String> = HashSet::new();
  let mut known: Vec<String> = existing.to_vec();
  let mut out = Vec::new();
  for (id, raw) in bubbles {
    let text = raw.trim().to_string();
    if text.is_empty() {
      continue;
    }
    if let Some(mid) = id {
      if !seen_id_text.insert(format!("{mid}\u{1}{text}")) {
        continue;
      }
    }
    let covered_base: &[String] = if id.is_some() { existing } else { &known };
    if text_covered_by(covered_base, &text) {
      continue;
    }
    let paras: Vec<&str> = text
      .split("\n\n")
      .map(str::trim)
      .filter(|p| !p.is_empty())
      .collect();
    let fresh: Vec<&str> = paras
      .iter()
      .copied()
      .filter(|para| !text_covered_by(covered_base, para))
      .collect();
    if fresh.is_empty() {
      continue;
    }
    let emit = if fresh.len() == paras.len() {
      text.clone()
    } else {
      fresh.join("\n\n")
    };
    known.push(emit.clone());
    out.push((id.clone(), emit));
  }
  out
}

/// 两气泡在完成前被合并成一段（「在\n\nhttps://…」）时，非指挥官
/// 一行折叠只露第一条、链接像丢了一样。尾部纯链接段拆出来作为
/// 独立气泡显示；返回 (首段, 链接段)。所有成员类型通用。
pub fn split_trailing_pure_link_bubble(text: &str) -> Option<(String, String)> {
  let paras: Vec<&str> = text
    .split("\n\n")
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .collect();
  if paras.len() < 2 {
    return None;
  }
  let last = paras[paras.len() - 1];
  if !is_pure_link(last) {
    return None;
  }
  Some((paras[..paras.len() - 1].join("\n\n"), last.to_string()))
}

/// 把回拉到的完整文本与流式已抓文本合并：互含取长者，否则把缺失
/// 的段落追加。纯链接段落只认整段相等去重，第一条提到链接不吞
/// 第二条单独链接。流式把多气泡粘成一段（分隔符丢失）时，回拉的
/// 分段版本更干净，优先取回拉版。
pub fn merge_reply_texts(streamed: &str, pulled: &str) -> String {
  let streamed = streamed.trim();
  let pulled = pulled.trim();
  if pulled.is_empty() {
    return streamed.to_string();
  }
  if streamed.is_empty() || pulled.contains(streamed) {
    return pulled.to_string();
  }
  // 差首字关系先对齐：回拉版缺首字但带代码块/分段更长时，
  // 把首字补回回拉版；流式版缺首字时同理补回流式版。
  // 旧逻辑靠长度选边，分段/围栏能把缺字版撑得更长。
  if let Some(restored) = restore_head_prefix(streamed, pulled) {
    return restored;
  }
  if let Some(restored) = restore_head_prefix(pulled, streamed) {
    // 流式版补齐首字后若回拉版还有更多段落，继续走下面合并；
    // 归一化相等说明只是分段差异，直接用补齐版。
    if compact_reply_text(&restored) == compact_reply_text(pulled) {
      return restored;
    }
  }
  let pulled_paras: Vec<&str> = pulled
    .split("\n\n")
    .map(str::trim)
    .filter(|para| !para.is_empty())
    .collect();
  if pulled_paras.iter().all(|para| streamed.contains(para)) {
    // 回拉版段落全在流式版里时，只在「仅差分段空白」或回拉版不更短
    // 时才优先回拉版（粘连流式靠它恢复分段）。回拉版更短意味着它
    // 缺了流式版的头/尾（真机：回拉文本少首字「的，我截取…」，
    // 流式版是完整的「好的，我截取…」），此时选回拉版等于把首字
    // 删掉，必须保留流式版，合并永不缩水。
    // 只在仅差分段/围栏（归一化相等）时用回拉版恢复分段；
    // 长度条件已删——分段分隔符能把缺首字版撑得比完整版长。
    if compact_reply_text(streamed) == compact_reply_text(pulled) {
      return pulled.to_string();
    }
    return streamed.to_string();
  }
  if streamed.contains(pulled) {
    return streamed.to_string();
  }
  let existing = vec![streamed.to_string()];
  let mut out = streamed.to_string();
  for part in pulled_paras {
    if !text_covered_by(&existing, part) && !text_covered_by(&[out.clone()], part) {
      out.push_str("\n\n");
      out.push_str(part);
    }
  }
  out
}


/// 单聊历史同步挑新气泡：主动推送/官方端回复不在本地记录里，
/// 打开单聊回拉远程历史时靠它补入。判定（所有可回拉成员通用）：
/// - remote_id 已在本地 -> 已同步过，跳过；
/// - 时间戳晚于本地最后一条且 id 未知 -> 真新消息，哪怕文本与
///   旧回复相同（「在」这类短回复不能被文本去重吞掉）；
/// - 时间戳不晚于本地最后一条（迟到第二气泡、推送后又聊过）或
///   无时间戳（Muse 历史）-> 文本未被本地覆盖才补，防旧历史重灌。
pub fn direct_sync_new_bubbles(
  existing_texts: &[String],
  existing_remote_ids: &HashSet<String>,
  last_local_ms: u64,
  bubbles: &[(Option<String>, String, u64)],
) -> Vec<(Option<String>, String, u64)> {
  let mut seen: HashSet<String> = HashSet::new();
  let mut out = Vec::new();
  for (id, raw, ms) in bubbles {
    let text = raw.trim().to_string();
    if text.is_empty() {
      continue;
    }
    if let Some(mid) = id {
      if existing_remote_ids.contains(mid) {
        continue;
      }
      if !seen.insert(format!("{mid}\u{1}{text}")) {
        continue;
      }
    }
    let is_newer = *ms > 0 && *ms > last_local_ms;
    if !is_newer && text_covered_by(existing_texts, &text) {
      continue;
    }
    if id.is_none()
      && out.iter().any(|(_, t, _): &(Option<String>, String, u64)| t == &text)
    {
      continue;
    }
    out.push((id.clone(), text, *ms));
  }
  out
}

/// 空回复统一判定：清洗后文本与媒体都为空 = 没有可显示回复。
/// 所有路径（协议/网页/API/CLI）都必须走这里，不许空 Done：
/// 空 Done 既不可重试也不可同步，是回复丢失后无补救的根源之一。
pub fn is_empty_reply(clean_text: &str, media_count: usize) -> bool {
  clean_text.trim().is_empty() && media_count == 0
}

/// 「同步回复」手动回拉的重试节奏（毫秒，含首次立即拉取后的等待）。
/// 单次拉取撞上「回复还没落进历史 / 被挤出最近窗口」就报暂未同步，
/// 是小豆时好时坏的一环；所有可回拉成员统一多试几次再报错。
pub const SYNC_RETRY_DELAYS_MS: &[u64] = &[0, 1500, 3000, 5000];

/// follow-up watcher 轮询节奏：首查 2s（第二气泡常已落历史，太晚
/// 会被同成员下一轮发送 cancel），之后 8s；空闲 180s / 硬上限 600s。
pub const WATCHER_FIRST_POLL_SECS: u64 = 2;
pub const WATCHER_POLL_SECS: u64 = 8;
pub const WATCHER_IDLE_SECS: u64 = 180;
pub const WATCHER_HARD_SECS: u64 = 600;

#[cfg(test)]
mod tests {
  use super::*;

  fn bubbles(items: &[(Option<&str>, &str)]) -> Vec<(Option<String>, String)> {
    items
      .iter()
      .map(|(id, t)| (id.map(str::to_string), t.to_string()))
      .collect()
  }

  #[test]
  fn two_bubbles_second_pure_link_kept_for_any_member() {
    // 三类成员（协议/网页/API）同一形态：正文 + 单独链接气泡。
    let existing = vec!["在 https://www.baidu.com".to_string()];
    let pulled = bubbles(&[
      (Some("a1"), "在 https://www.baidu.com"),
      (Some("a2"), "https://www.baidu.com"),
    ]);
    let fresh = followup_new_bubbles(&existing, &pulled);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].1, "https://www.baidu.com");
  }


  #[test]
  fn direct_sync_keeps_proactive_and_dedupes_old() {
    let existing = vec!["在".to_string(), "旧回复".to_string()];
    let ids: HashSet<String> = ["r1".to_string()].into_iter().collect();
    let bubbles = vec![
      (Some("r1".to_string()), "旧回复".to_string(), 5000),
      // 主动推送：晚于本地最后一条，文本与旧回复相同也保留。
      (Some("r2".to_string()), "在".to_string(), 9000),
      // 迟到第二气泡：时间不晚于本地，文本未覆盖则补。
      (Some("r3".to_string()), "https://www.baidu.com".to_string(), 4000),
      // 旧历史重灌：文本已覆盖跳过。
      (None, "旧回复".to_string(), 3000),
      // 无时间戳新气泡（Muse 主动消息形态）。
      (None, "主动提醒：该喝水了".to_string(), 0),
    ];
    let fresh = direct_sync_new_bubbles(&existing, &ids, 6000, &bubbles);
    let texts: Vec<&str> = fresh.iter().map(|(_, t, _)| t.as_str()).collect();
    assert_eq!(texts, vec!["在", "https://www.baidu.com", "主动提醒：该喝水了"]);
  }

  #[test]
  fn cumulative_bubble_only_fresh_paragraphs() {
    let existing = vec!["第一段".to_string()];
    let pulled = bubbles(&[(None, "第一段\n\n第二段")]);
    let fresh = followup_new_bubbles(&existing, &pulled);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].1, "第二段");
  }

  #[test]
  fn same_text_different_ids_are_two_bubbles() {
    let existing: Vec<String> = vec![];
    let pulled = bubbles(&[(Some("x1"), "好的"), (Some("x2"), "好的")]);
    assert_eq!(followup_new_bubbles(&existing, &pulled).len(), 2);
    // 无 id 同文本只算一条。
    let pulled = bubbles(&[(None, "好的"), (None, "好的")]);
    assert_eq!(followup_new_bubbles(&existing, &pulled).len(), 1);
  }

  #[test]
  fn long_reply_merge_appends_missing_tail() {
    let head = "长".repeat(2000);
    let streamed = head.clone();
    let pulled = format!("{head}\n\n结尾段落");
    let merged = merge_reply_texts(&streamed, &pulled);
    assert!(merged.ends_with("结尾段落"));
    assert_eq!(merged.matches("结尾段落").count(), 1);
    // 已完整时不重复追加。
    assert_eq!(merge_reply_texts(&merged, &pulled), merged);
  }

  #[test]
  fn merge_glued_stream_prefers_segmented_pull() {
    // 流式粘连「在https://…」，回拉分段版更干净。
    let merged = merge_reply_texts("在https://www.baidu.com", "在\n\nhttps://www.baidu.com");
    assert_eq!(merged, "在\n\nhttps://www.baidu.com");
  }

  #[test]
  fn merge_never_shrinks_streamed_when_pullback_missing_first_char() {
    // 真机 2026-12-18：小豆回复显示「的，我截取当前手机屏幕。」，
    // 首字「好」丢失。流式版完整、回拉版少首字时旧逻辑因
    // 「段落全含 + 长度差 ≤8」选了更短的回拉版，把首字删掉。
    assert_eq!(
      merge_reply_texts("好的，我截取当前手机屏幕。", "的，我截取当前手机屏幕。"),
      "好的，我截取当前手机屏幕。"
    );
    assert_eq!(
      merge_reply_texts("我这边没法直接截取屏幕。", "这边没法直接截取屏幕。"),
      "我这边没法直接截取屏幕。"
    );
    // 反过来流式缺字、回拉完整时仍取回拉版补齐。
    assert_eq!(
      merge_reply_texts("的，我截取当前手机屏幕。", "好的，我截取当前手机屏幕。"),
      "好的，我截取当前手机屏幕。"
    );
  }

  #[test]
  fn pick_complete_never_loses_first_char_to_fenced_missing_head() {
    // 真机小豆：缺首字版带 fleet-phone 围栏、原始更长，
    // 完整版只有正文。按长度选会丢首字「截」。
    let missing = "：先调用截图工具。\n```fleet-phone\n{\"tool\":\"phone_screenshot\"}\n```";
    let complete = "截：先调用截图工具。";
    assert_eq!(pick_complete_reply(&[missing, complete]), complete);
    assert_eq!(pick_complete_reply(&[complete, missing]), complete);
    // 补首字保留缺字版自己的围栏。
    assert_eq!(
      restore_head_prefix(complete, missing).unwrap(),
      format!("截{missing}")
    );
    // merge：回拉缺首字+分段更长也不缩水。
    assert_eq!(
      merge_reply_texts("截：先调用phone_screenshot工具。", "：先调用\n\nphone_screenshot\n\n工具。"),
      "截：先调用\n\nphone_screenshot\n\n工具。"
    );
    // 短首字段不被正文子串覆盖吞掉。
    assert!(!text_covered_by(
      &[":先调用截图工具。".to_string()],
      "截"
    ));
    let fresh = followup_new_bubbles(
      &[":先调用截图工具。".to_string()],
      &bubbles(&[(Some("a1"), "截\n\n:先调用截图工具。")]),
    );
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].1, "截");
  }

  #[test]
  fn split_trailing_link_only_when_pure() {
    assert_eq!(
      split_trailing_pure_link_bubble("在\n\nhttps://www.baidu.com"),
      Some(("在".to_string(), "https://www.baidu.com".to_string()))
    );
    assert_eq!(split_trailing_pure_link_bubble("只有一条 https://www.baidu.com"), None);
    assert_eq!(split_trailing_pure_link_bubble("第一段\n\n第二段说明"), None);
    assert_eq!(split_trailing_pure_link_bubble("https://www.baidu.com"), None);
    assert_eq!(split_trailing_pure_link_bubble(""), None);
  }

  #[test]
  fn empty_reply_verdict() {
    assert!(is_empty_reply("", 0));
    assert!(is_empty_reply("  \n ", 0));
    assert!(!is_empty_reply("", 1)); // 纯媒体气泡不算空
    assert!(!is_empty_reply("在", 0));
  }

  #[test]
  fn sync_retry_schedule_is_multi_attempt() {
    assert!(SYNC_RETRY_DELAYS_MS.len() >= 3);
    assert_eq!(SYNC_RETRY_DELAYS_MS[0], 0);
  }
}
