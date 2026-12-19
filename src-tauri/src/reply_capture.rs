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
  if is_pure_link(n) {
    return false;
  }
  // 缺首字版（分段/围栏/标点表示不同）已被完整版覆盖：子串比对
  // 对分段版失效（「：先调用\n\nphone…」不在完整版原文里），
  // 靠归一化对齐判定，缺字气泡不再作为新气泡重复补入。
  let compact_n = compact_reply_text(n);
  existing.iter().any(|e| {
    e.contains(n)
      || e.split("\n\n").any(|para| {
        let para = para.trim();
        !para.is_empty()
          && (restore_head_prefix(para, n).is_some()
            || (compact_n.chars().count() >= 4
              && compact_reply_text(para).contains(&compact_n)))
      })
  })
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

/// 对齐用归一化字符表：(归一化字符, 原文 byte 位置)。去空白、
/// 代码围栏行、零宽/BOM、markdown 强调标记，全半角标点统一。
/// 同一回复的不同表示（分段版/围栏版/标点版）靠它对齐找首字，
/// 原始长度/原文子串都不可靠——缺首字版带围栏时更长、分段时
/// 不是完整版的子串，旧逻辑两头都选错。
fn align_chars(text: &str) -> Vec<(char, usize)> {
  let mut out = Vec::new();
  let mut line_start = 0usize;
  for line in text.split_inclusive('\n') {
    let is_fence = line.trim_start().starts_with("```");
    if !is_fence {
      for (off, ch) in line.char_indices() {
        let norm = match ch {
          '，' | '、' => ',',
          '。' => '.',
          '：' => ':',
          '；' => ';',
          '？' => '?',
          '！' => '!',
          '（' => '(',
          '）' => ')',
          '【' => '[',
          '】' => ']',
          '“' | '”' => '"',
          '‘' | '’' => '\'',
          '—' => '-',
          '…' => '.',
          _ => ch,
        };
        if norm.is_whitespace()
          || matches!(norm, '\u{200b}' | '\u{feff}' | '*' | '`' | '~')
        {
          continue;
        }
        out.push((norm, line_start + off));
      }
    }
    line_start += line.len();
  }
  out
}

fn align_text(chars: &[(char, usize)]) -> String {
  chars.iter().map(|(c, _)| *c).collect()
}

/// `missing` 是否是 `complete` 缺了首字/首段的版本：complete 去掉
/// 一小段头（≤128 字，覆盖首字到首段）后，剩余 core 与 missing
/// 有足够长的共同前缀对齐（尾部可以不同——流式截断/回拉多段/
/// 代码块在前都不再让对齐失效，旧逻辑要求 missing 以完整 core
/// 开头，尾部一不同就放弃补首字）。返回把头插回 missing 对齐
/// 位置后的文本（保留 missing 自己的分段/围栏/尾部）。
pub fn restore_head_prefix(complete: &str, missing: &str) -> Option<String> {
  // 纯链接气泡不是缺首字正文（链接被正文提到时对齐会误判）。
  if is_pure_link(complete.trim()) || is_pure_link(missing.trim()) {
    return None;
  }
  let c = align_chars(complete);
  let m = align_chars(missing);
  if c.len() < 2 || m.is_empty() {
    return None;
  }
  let c_text = align_text(&c);
  let m_text = align_text(&m);
  // missing 已带完整头（以 complete 全文或其头段开头）不是缺首字。
  if m_text.starts_with(&c_text) {
    return None;
  }
  // 两版共同前缀（第一气泡相同、第二气泡缺首字等）：头里已被
  // missing 包含的部分不重复插，只插共同前缀之后缺的那截。
  let common_prefix = c
    .iter()
    .zip(m.iter())
    .take_while(|(a, b)| a.0 == b.0)
    .count();
  // (overlap, head_chars, pos_in_missing) 取 overlap 最大、头最短者。
  let mut best: Option<(usize, usize, usize)> = None;
  let max_head = 128usize.min(c.len() - 1);
  for head in 1..=max_head {
    let core: Vec<char> = c[head..].iter().map(|(ch, _)| *ch).collect();
    // core 前缀在 missing 中的出现位置（missing 头部可能先有
    // 代码块/工具 JSON，core 不在最前面）。
    for pos in 0..m.len().min(257) {
      if head <= common_prefix {
        continue;
      }
      let mut overlap = 0usize;
      while overlap < core.len()
        && pos + overlap < m.len()
        && core[overlap] == m[pos + overlap].0
      {
        overlap += 1;
      }
      if overlap == 0 {
        continue;
      }
      // core 前一位已是 head 的末字：头其实已在 missing 里
      // （完整版被反着当 missing 时的形态），再插一遍会重复。
      if pos > 0 && m[pos - 1].0 == c[head - 1].0 {
        continue;
      }
      let core_full = overlap == core.len();
      let missing_full = pos + overlap == m.len();
      // 短 core + 长 head 是巧合共享词（「第一段/第二段」、
      // 「已完成图片生成/生成中」），不是缺首字：core 全对齐
      // 也要求 overlap>=3 或 head 不长于 overlap。missing_full
      // 单独不够：短重复文本（「好的」两条）也会凑出它。
      // 共同前缀后中间差字（「第一段/第二段」）不是缺首字：
      // 有共同前缀时要求更长对齐。
      let enough = if common_prefix > 0 {
        overlap >= 6 || (core_full && overlap >= 3)
      } else {
        overlap >= 6
          || (core_full && (overlap >= 3 || head <= overlap))
          || (missing_full && overlap >= 3)
          || (pos == 0 && overlap >= 3 && head <= 16)
      };
      if !enough {
        continue;
      }
      let cand = (overlap, head, pos);
      let better = match best {
        None => true,
        Some((bo, bh, bp)) => {
          overlap > bo || (overlap == bo && (head < bh || (head == bh && pos < bp)))
        }
      };
      if better {
        best = Some(cand);
      }
    }
  }
  let (_, head, pos) = best?;
  let head_start = c[common_prefix.min(head)].1;
  let core_start = c[head].1;
  let head_raw = complete[head_start..core_start].trim_start();
  // 首字独立成段（「截\n\n:先调用…」）插回时不带段落分隔；
  // 首段丢失且以句末标点收尾时保留段落分隔。
  let head_text = if head_raw.contains('\n')
    && !head_raw.trim_end().ends_with(['。', '.', '！', '!', '？', '?'])
  {
    head_raw.trim_end()
  } else {
    head_raw
  };
  if head_text.trim().is_empty() {
    return None;
  }
  let insert_at = m[pos].1;
  let mut out = String::with_capacity(missing.len() + head_text.len());
  out.push_str(&missing[..insert_at]);
  out.push_str(head_text);
  out.push_str(&missing[insert_at..]);
  Some(out)
}

/// 在同一回复的多个表示里选最完整的一份。淘汰赛逐对选边会把
/// 完整版先淘汰（缺字版带围栏/长尾时按长度胜出，之后再无从
/// 补头）；改为全局评分：能被其他表示补首字者是缺字版、罚分，
/// 其余取归一化更长者。所有成员/所有表示共用。
pub fn pick_complete_reply<'a>(candidates: &[&'a str]) -> &'a str {
  let mut best: &str = "";
  let mut best_key: Option<(usize, usize, usize)> = None;
  for cand in candidates {
    if cand.trim().is_empty() {
      continue;
    }
    let missing_penalty = candidates
      .iter()
      .filter(|other| {
        !std::ptr::eq(*other, cand)
          && !other.trim().is_empty()
          && restore_head_prefix(other, cand).is_some()
      })
      .count();
    // 罚分越少越完整；同罚分取归一化更长、原文更长者。
    let key = (
      usize::MAX - missing_penalty,
      compact_reply_text(cand).chars().count(),
      cand.len(),
    );
    if best_key.is_none_or(|bk| key > bk) {
      best = cand;
      best_key = Some(key);
    }
  }
  best
}

/// 多个表示合并成一份完整回复（不只是选一份）：逐份 merge，
/// 完整版的首字、缺字版的代码块/长尾都保留，顺序无关。
/// 候选池形成处（content/content_v2/display/content 等）统一走
/// 这里，不许先到先得或按长度选边把首字选丢。
pub fn merge_complete_reply(candidates: &[&str]) -> String {
  let mut out = String::new();
  for cand in candidates {
    if cand.trim().is_empty() {
      continue;
    }
    out = if out.is_empty() {
      cand.trim().to_string()
    } else {
      merge_reply_texts(&out, cand)
    };
  }
  out
}

/// 快照型表示（FULL/chat/content 字段/历史条目）套到已累积文本：
/// 快照缺首字不许覆盖 delta 累积的完整版，快照完整而累积缺字
/// 时补回累积的头且保留累积多出的尾（代码块等）；与累积毫无
/// 对齐关系的快照是权威修订版，整段替换。所有成员共用——
/// 「快照无条件覆盖」是各协议各自埋的首字丢失点。
pub fn apply_snapshot(existing: &str, snapshot: &str) -> String {
  let existing = existing.trim();
  let snapshot = snapshot.trim();
  if snapshot.is_empty() {
    return existing.to_string();
  }
  if existing.is_empty() {
    return snapshot.to_string();
  }
  if restore_head_prefix(existing, snapshot).is_some()
    || restore_head_prefix(snapshot, existing).is_some()
  {
    return merge_reply_texts(existing, snapshot);
  }
  let ce = compact_reply_text(existing);
  let cs = compact_reply_text(snapshot);
  if ce == cs || cs.contains(&ce) || ce.contains(&cs) {
    return merge_reply_texts(existing, snapshot);
  }
  let related = snapshot
    .split("\n\n")
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .any(|para| text_covered_by(&[existing.to_string()], para))
    || existing
      .split("\n\n")
      .map(str::trim)
      .filter(|p| !p.is_empty())
      .any(|para| text_covered_by(&[snapshot.to_string()], para));
  if related {
    merge_reply_texts(existing, snapshot)
  } else {
    snapshot.to_string()
  }
}

/// 真 delta 分片追加，带累计快照误入防护：分片以已累积全文为
/// 前缀且更长时它是累计快照不是 delta（部分厂商 delta.content
/// 发累计文本），整段套快照合并，不追加成重复；与累积全文相同
/// 的分片是重放帧，忽略。其余按 delta 原样追加（不 trim、
/// 不去重，首帧单字也照常进）。
pub fn apply_delta_chunk(existing: &str, chunk: &str) -> String {
  if chunk.is_empty() {
    return existing.to_string();
  }
  if existing.is_empty() {
    return chunk.to_string();
  }
  if chunk == existing {
    return existing.to_string();
  }
  let ce = compact_reply_text(existing);
  let cc = compact_reply_text(chunk);
  if ce.chars().count() >= 4 && cc.len() > ce.len() && cc.starts_with(&ce) {
    return apply_snapshot(existing, chunk);
  }
  format!("{existing}{chunk}")
}

/// delta/快照不分型的分片（小豆 patch block 等）：在真 delta
/// 追加之外再堵三种形态——累计快照（以累积为前缀）整段替换、
/// 缺首字快照（与累积差首字对齐）补头合并、快照与累积首尾
/// 重叠（累积「正在截」+ 快照「在截取…」）按重叠拼装不重复
/// 不丢头。旧启发式只认「以累积为前缀」，缺首字快照被当 delta
/// 追加拼出垃圾、或覆盖时把首字带走。
pub fn apply_ambiguous_chunk(existing: &str, chunk: &str) -> String {
  if chunk.is_empty() {
    return existing.to_string();
  }
  if existing.is_empty() {
    return chunk.to_string();
  }
  if chunk == existing {
    return existing.to_string();
  }
  if chunk.starts_with(existing) {
    return chunk.to_string();
  }
  if existing.starts_with(chunk) && compact_reply_text(chunk).chars().count() >= 3 {
    // 更短的累计快照/重放：已有文本更完整，不回退。
    return existing.to_string();
  }
  if restore_head_prefix(existing, chunk).is_some()
    || restore_head_prefix(chunk, existing).is_some()
  {
    return merge_reply_texts(existing, chunk);
  }
  // 首尾重叠拼装：累积后缀 == 分片前缀（≥2 字且两边都有余量）。
  let e = align_chars(existing);
  let c = align_chars(chunk);
  let max_overlap = e.len().min(c.len().saturating_sub(1));
  for overlap in (2..=max_overlap).rev() {
    if overlap >= e.len() {
      continue;
    }
    let suffix: Vec<char> = e[e.len() - overlap..].iter().map(|(ch, _)| *ch).collect();
    let prefix: Vec<char> = c[..overlap].iter().map(|(ch, _)| *ch).collect();
    if suffix == prefix {
      let last = c[overlap - 1];
      let rest_start = last.1 + chunk[last.1..].chars().next().map_or(0, char::len_utf8);
      return format!("{existing}{}", &chunk[rest_start..]);
    }
  }
  format!("{existing}{chunk}")
}

/// 回拉气泡是本地某条已有气泡的完整版（本地那条缺首字）时，
/// 返回 (已有下标, 合并后文本)：调用方应更新已有气泡而不是
/// 把完整版作为新气泡追加（追加后缺字版仍挂在上面）。
pub fn head_restore_target(
  existing: &[String],
  bubble: &str,
) -> Option<(usize, String)> {
  for (idx, text) in existing.iter().enumerate() {
    if restore_head_prefix(bubble, text).is_some() {
      return Some((idx, merge_reply_texts(text, bubble)));
    }
    // 缺首字在已有文本的非首段时逐段对齐替换。
    let paras: Vec<&str> = text.split("\n\n").collect();
    if paras.len() > 1 {
      for (pi, para) in paras.iter().enumerate() {
        if restore_head_prefix(bubble, para.trim()).is_some() {
          let mut next: Vec<String> =
            paras.iter().map(|p| p.trim().to_string()).collect();
          next[pi] = merge_reply_texts(para.trim(), bubble);
          return Some((idx, next.join("\n\n")));
        }
      }
    }
  }
  None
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

/// 把回拉到的完整文本与流式已抓文本合并：差首字先补头（两个
/// 方向都算，补完再补对方独有的段落，不许补完又丢弃），互含
/// 取完整者，否则把缺失段落追加；段落级同样认差首字（第二
/// 气泡缺首字也补）。纯链接段落只认整段相等去重。合并永不
/// 缩水、首字永不被选输——所有成员共用。
pub fn merge_reply_texts(streamed: &str, pulled: &str) -> String {
  let streamed = streamed.trim();
  let pulled = pulled.trim();
  if pulled.is_empty() {
    return streamed.to_string();
  }
  if streamed.is_empty() {
    return pulled.to_string();
  }
  if streamed == pulled {
    return streamed.to_string();
  }
  // 差首字对齐：回拉版缺首字但带代码块/分段时把首字补回回拉版，
  // 流式版缺首字时同理；补完后对方独有的段落继续追加。
  if let Some(restored) = restore_head_prefix(streamed, pulled) {
    return append_missing_paras(&restored, streamed);
  }
  if let Some(restored) = restore_head_prefix(pulled, streamed) {
    return append_missing_paras(&restored, pulled);
  }
  let cs = compact_reply_text(streamed);
  let cp = compact_reply_text(pulled);
  if cs == cp {
    // 仅差分段/围栏：回拉分段版更干净（流式粘连靠它恢复分段）。
    return pulled.to_string();
  }
  if cp.contains(&cs) {
    return pulled.to_string();
  }
  if cs.contains(&cp) {
    return streamed.to_string();
  }
  append_missing_paras(streamed, pulled)
}

/// 把 `other` 里 `base` 没有的段落追加到 base；段落差首字时
/// 补 base 对应段的头而不是追加缺字/完整重复段。
fn append_missing_paras(base: &str, other: &str) -> String {
  let mut paras: Vec<String> = base
    .split("\n\n")
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .map(ToString::to_string)
    .collect();
  if paras.is_empty() {
    return other.trim().to_string();
  }
  for para in other.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
    // 整段表示与 base 分段表示互含（compact 口径）：已被覆盖
    // 跳过；para 是 base 的超集表示（带代码块的整段版）时
    // 用 para 替换，不追加重复正文。
    let base_compact = compact_reply_text(&paras.join("\n\n"));
    let para_compact = compact_reply_text(para);
    if para_compact.chars().count() >= 4 && base_compact.contains(&para_compact) {
      continue;
    }
    if base_compact.chars().count() >= 4
      && para_compact.len() > base_compact.len()
      && para_compact.contains(&base_compact)
    {
      paras = vec![para.to_string()];
      continue;
    }
    if text_covered_by(&paras, para) {
      continue;
    }
    // para 是 base 某段的完整版：补那段的头，不追加重复段。
    let mut restored_para = false;
    for existing in paras.iter_mut() {
      if let Some(restored) = restore_head_prefix(para, existing) {
        *existing = restored;
        restored_para = true;
        break;
      }
    }
    if !restored_para {
      paras.push(para.to_string());
    }
  }
  paras.join("\n\n")
}


/// 帧级日志指纹：只记字符数与首字，永不记全文/凭证。
/// 各协议帧门控共用，日志里靠它定案首字在哪一帧丢的。
pub fn text_len_first_char(text: &str) -> (usize, Option<char>) {
  let trimmed = text.trim();
  (trimmed.chars().count(), trimmed.chars().next())
}

/// 单聊历史同步计划：`updates` 是回拉完整版对本地已有气泡的
/// 补头/补全（下标对应 `existing_texts`，附远程 id 与气泡原文，
/// 调用方清洗后与当前内容再合并）；`fresh` 是真新气泡。
#[derive(Debug, Default, PartialEq)]
pub struct DirectSyncPlan {
  pub updates: Vec<(usize, Option<String>, String)>,
  pub fresh: Vec<(Option<String>, String, u64)>,
}

/// 未知 id 的完整版与本地缺字气泡时间接近到什么程度才认同一条：
/// 流式落库时间与远程 create_time 差秒级到分钟级；太远的是
/// 后来真发的一条相似回复，不能吞进旧气泡。
pub const DIRECT_SYNC_HEAD_RESTORE_WINDOW_MS: u64 = 10 * 60 * 1000;

/// 单聊历史同步：主动推送/官方端回复不在本地记录里，打开单聊
/// 回拉远程历史时靠它补入；本地已有气泡缺首字时靠它补头
/// （群聊 watcher/同步早有 head_restore，单聊此前没有——完整版
/// 要么因 id 已知被跳过、要么作为新气泡追加在缺字版下面）。
/// 判定（所有可回拉成员通用）：
/// - remote_id 命中本地气泡 -> 同一条的完整版，合并更新它；
/// - id 未知但完整版能给时间接近的本地气泡补首字 -> 更新它；
/// - 时间戳晚于本地最后一条且 id 未知 -> 真新消息，哪怕文本与
///   旧回复相同（「在」这类短回复不能被文本去重吞掉）；
/// - 时间戳不晚于本地最后一条（迟到第二气泡、推送后又聊过）或
///   无时间戳（Muse 历史）-> 文本未被本地覆盖才补，防旧历史重灌。
/// `existing_remote_ids`/`existing_ms` 与 `existing_texts` 同序同长
/// （缺项按未知处理）。
pub fn direct_sync_plan(
  existing_texts: &[String],
  existing_remote_ids: &[Option<String>],
  existing_ms: &[u64],
  last_local_ms: u64,
  bubbles: &[(Option<String>, String, u64)],
) -> DirectSyncPlan {
  let mut state: Vec<String> = existing_texts.to_vec();
  let mut seen: HashSet<String> = HashSet::new();
  let mut plan = DirectSyncPlan::default();
  for (id, raw, ms) in bubbles {
    let text = raw.trim().to_string();
    if text.is_empty() {
      continue;
    }
    if let Some(mid) = id {
      if !seen.insert(format!("{mid}\u{1}{text}")) {
        continue;
      }
      // 同 id 完整版补头/补尾：旧逻辑 id 已知直接跳过，
      // 首字同步时缺了就永远缺下去。
      if let Some(idx) = existing_remote_ids
        .iter()
        .position(|rid| rid.as_deref() == Some(mid.as_str()))
      {
        if idx < state.len() {
          let merged = merge_reply_texts(&state[idx], &text);
          if merged != state[idx].trim() {
            state[idx] = merged;
            plan.updates.push((idx, id.clone(), text));
          }
        }
        continue;
      }
    }
    // 未知 id 的完整版给本地缺字气泡补头（与群聊同一通用核），
    // 但只认时间接近的目标：无时间戳（Muse 历史）或目标时间
    // 未知时放行，时间差太远的是新回复，走 fresh。
    if let Some((idx, merged)) = head_restore_target(&state, &text) {
      let target_ms = existing_ms.get(idx).copied().unwrap_or(0);
      let close_in_time = *ms == 0
        || target_ms == 0
        || ms.abs_diff(target_ms) <= DIRECT_SYNC_HEAD_RESTORE_WINDOW_MS;
      if close_in_time {
        if merged != state[idx].trim() {
          state[idx] = merged;
          plan.updates.push((idx, id.clone(), text));
        }
        continue;
      }
    }
    // 本轮已补入的缺字气泡随后到完整版（不同 id 的重复表示）：
    // 合并进已补入那条，不再追加第二条。
    let fresh_texts: Vec<String> =
      plan.fresh.iter().map(|(_, t, _)| t.clone()).collect();
    if let Some((fidx, merged)) = head_restore_target(&fresh_texts, &text) {
      let fresh_ms = plan.fresh[fidx].2;
      if *ms == 0
        || fresh_ms == 0
        || ms.abs_diff(fresh_ms) <= DIRECT_SYNC_HEAD_RESTORE_WINDOW_MS
      {
        plan.fresh[fidx].1 = merged;
        continue;
      }
    }
    let is_newer = *ms > 0 && *ms > last_local_ms;
    if !is_newer && text_covered_by(&state, &text) {
      continue;
    }
    if id.is_none()
      && plan
        .fresh
        .iter()
        .any(|(_, t, _): &(Option<String>, String, u64)| t == &text)
    {
      continue;
    }
    plan.fresh.push((id.clone(), text, *ms));
  }
  plan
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
    let ids = vec![None, Some("r1".to_string())];
    let existing_ms = vec![1000, 5000];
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
    let plan = direct_sync_plan(&existing, &ids, &existing_ms, 6000, &bubbles);
    assert!(plan.updates.is_empty(), "{plan:?}");
    let texts: Vec<&str> = plan.fresh.iter().map(|(_, t, _)| t.as_str()).collect();
    assert_eq!(texts, vec!["在", "https://www.baidu.com", "主动提醒：该喝水了"]);
  }

  #[test]
  fn direct_sync_restores_missing_head_instead_of_appending() {
    // 单聊补头（群聊早有、单聊此前没有）：本地气泡缺首字，
    // 回拉完整版必须更新已有气泡，不能追加成第二条、
    // 也不能因 id 已知被跳过。
    let existing = vec!["在截取当前手机屏幕。".to_string()];
    // 形态一：同 remote_id 的完整版。
    let plan = direct_sync_plan(
      &existing,
      &[Some("r1".to_string())],
      &[100_000],
      100_000,
      &[(Some("r1".to_string()), "正在截取当前手机屏幕。".to_string(), 100_000)],
    );
    assert_eq!(plan.updates.len(), 1, "{plan:?}");
    assert_eq!(plan.updates[0].0, 0);
    assert!(plan.fresh.is_empty(), "{plan:?}");
    // 形态二：流式落库无 remote_id，完整版 id 未知、时间接近。
    let plan = direct_sync_plan(
      &existing,
      &[None],
      &[100_000],
      100_000,
      &[(Some("r9".to_string()), "正在截取当前手机屏幕。".to_string(), 105_000)],
    );
    assert_eq!(plan.updates.len(), 1, "{plan:?}");
    assert!(plan.fresh.is_empty(), "{plan:?}");
    // 形态三：很久以后真发的一条相似完整回复不能吞进旧气泡。
    let later = 100_000 + DIRECT_SYNC_HEAD_RESTORE_WINDOW_MS + 60_000;
    let plan = direct_sync_plan(
      &existing,
      &[None],
      &[100_000],
      100_000,
      &[(Some("r10".to_string()), "正在截取当前手机屏幕。".to_string(), later)],
    );
    assert!(plan.updates.is_empty(), "{plan:?}");
    assert_eq!(plan.fresh.len(), 1, "{plan:?}");
    // 帧日志指纹只给长度/首字。
    assert_eq!(text_len_first_char(" 正在截取 "), (4, Some('正')));
    assert_eq!(text_len_first_char(""), (0, None));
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
  #[test]
  fn restore_head_when_tails_differ() {
    // 真机形态：完整版与缺字版尾部不同（截断/多段/标点），
    // 旧对齐要求 missing 以完整 core 开头，必然放弃补头。
    assert_eq!(
      restore_head_prefix("正在截取当前手机屏幕，请稍等。", "在截取当前手机屏幕。").unwrap(),
      "正在截取当前手机屏幕。"
    );
    assert_eq!(
      restore_head_prefix("截图没成功，我再试一次。", "图没成功").unwrap(),
      "截图没成功"
    );
    // 缺字版带代码块且代码块在正文前：头插回正文对齐处。
    let missing = "```fleet-phone\n{\"tool\":\"phone_screenshot\"}\n```\n在截取当前屏幕。";
    let restored = restore_head_prefix("正在截取当前屏幕。", missing).unwrap();
    assert!(restored.contains("正在截取当前屏幕。"), "{restored}");
    // 首段丢失（头 >16 字）。
    let complete = "先说结论：这次截取失败是因为权限没开。\n\n下面是具体原因和解决办法。";
    let missing = "下面是具体原因和解决办法。";
    assert_eq!(
      restore_head_prefix(complete, missing).unwrap(),
      complete
    );
    // 标点/分段表示不同也能对齐。
    assert_eq!(
      restore_head_prefix("好的，我来截取屏幕。", "的, 我来截取屏幕.").unwrap(),
      "好的, 我来截取屏幕."
    );
    // 完整版反着传不许重复插头。
    assert_eq!(
      restore_head_prefix("：先调用截图工具。", "截：先调用截图工具。"),
      None
    );
  }

  #[test]
  fn merge_complete_reply_order_independent_never_loses_head() {
    // 各协议形态的同一回复多表示：完整短版 / 缺字带围栏长版 /
    // 缺字分段版。任意顺序合并都必须带首字且保留代码块。
    let complete = "正在截取当前手机屏幕。";
    let fenced = "在截取当前手机屏幕。\n```fleet-phone\n{\"tool\":\"phone_screenshot\"}\n```";
    let segmented = "在截取\n\n当前手机屏幕。";
    for cands in [
      vec![complete, fenced, segmented],
      vec![fenced, segmented, complete],
      vec![segmented, fenced, complete],
      vec![fenced, complete],
      vec![complete, fenced],
    ] {
      let merged = merge_complete_reply(&cands);
      assert!(merged.starts_with("正在截取"), "{cands:?} -> {merged}");
      if cands.contains(&fenced) {
        assert!(merged.contains("fleet-phone"), "{cands:?} -> {merged}");
      }
    }
    // pick 同样不许缺字长版胜出。
    assert_eq!(pick_complete_reply(&[fenced, complete]), complete);
    assert_eq!(pick_complete_reply(&[complete, fenced]), complete);
  }

  #[test]
  fn snapshot_never_overwrites_complete_accumulation() {
    // Hark/Cue/Dot/小豆 FULL 共用形态：delta 累积完整，
    // 随后快照缺首字（哪怕带更长尾部）不许覆盖。
    assert_eq!(
      apply_snapshot("正在截取", "在截取当前手机屏幕，请稍等。"),
      "正在截取当前手机屏幕，请稍等。"
    );
    // 累积缺字、快照完整：补头且保留累积多出的代码块。
    let acc = "在截取当前屏幕。\n```fleet-phone\n{\"tool\":\"x\"}\n```";
    let merged = apply_snapshot(acc, "正在截取当前屏幕。");
    assert!(merged.starts_with("正在截取"), "{merged}");
    assert!(merged.contains("fleet-phone"), "{merged}");
    // 无对齐关系的快照是权威修订，整段替换。
    assert_eq!(apply_snapshot("旧版本回复内容", "全新修订后的回复"), "全新修订后的回复");
    // 更短的截断快照不回退已累积文本。
    assert_eq!(
      apply_snapshot("正在截取当前手机屏幕。", "正在截取"),
      "正在截取当前手机屏幕。"
    );
  }

  #[test]
  fn delta_and_ambiguous_chunk_guards() {
    // 真 delta：首帧单字照常进，逐片追加。
    let mut acc = String::new();
    for chunk in ["正", "在截", "取当前", "屏幕。"] {
      acc = apply_delta_chunk(&acc, chunk);
    }
    assert_eq!(acc, "正在截取当前屏幕。");
    // 累计快照误入 delta 通道：不追加成重复。
    assert_eq!(
      apply_delta_chunk("正在截取", "正在截取当前屏幕。"),
      "正在截取当前屏幕。"
    );
    // 重放帧忽略。
    assert_eq!(apply_delta_chunk("正在截取", "正在截取"), "正在截取");
    // 不分型通道：缺首字快照与累积首尾重叠拼装。
    assert_eq!(
      apply_ambiguous_chunk("正在截", "在截取当前屏幕。"),
      "正在截取当前屏幕。"
    );
    assert_eq!(
      apply_ambiguous_chunk("正在截取当前", "在截取当前手机屏幕。"),
      "正在截取当前手机屏幕。"
    );
    // 不分型通道真 delta 仍追加。
    assert_eq!(apply_ambiguous_chunk("截", "图没成功"), "截图没成功");
    assert_eq!(apply_ambiguous_chunk("h", "ttps://example.com"), "https://example.com");
  }

  #[test]
  fn merge_second_bubble_missing_head_restored() {
    // 首字丢失发生在第二气泡时同样补。
    let streamed = "第一条到了。\n\n在截取当前屏幕。";
    let pulled = "第一条到了。\n\n正在截取当前屏幕。";
    assert_eq!(merge_reply_texts(streamed, pulled), pulled);
    assert_eq!(merge_reply_texts(pulled, streamed), pulled);
    // 回拉完整版是本地缺字气泡的完整版：定位更新已有气泡。
    let existing = vec!["在截取当前屏幕。".to_string()];
    let (idx, merged) = head_restore_target(&existing, "正在截取当前屏幕。").unwrap();
    assert_eq!(idx, 0);
    assert_eq!(merged, "正在截取当前屏幕。");
    // 缺字回拉气泡已被完整本地覆盖，不再重复补入。
    let fresh = followup_new_bubbles(
      &["正在截取当前手机屏幕，请稍等。".to_string()],
      &bubbles(&[(Some("a1"), "在截取\n\n当前手机屏幕。")]),
    );
    assert!(fresh.is_empty(), "{fresh:?}");
  }
}
