// Markdown 渲染纯逻辑（从 main.ts 抽出以便 node 直接回归测试）。
// 围栏走逐行扫描器：记录围栏字符（` 或 ~）与长度，闭合须同字符
// 且长度 >= 开启、信息串为空；信息串首词为语言；未闭合围栏到
// 文末兜底（含开启行后无换行的流式中间帧）。代码块不截断。
// 与 i18n.escapeHtml 同实现内联，避免 node 测试导入 i18n（localStorage）。
function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}
import { stripBubbleMarkers } from "./bubble-markers.ts";

export type MarkdownRenderOptions = {
  // 行内 @提及渲染（main.ts 注入，含成员别名匹配）。
  renderPlain: (text: string) => string;
  copyCodeLabel: string;
  toolLabel: (kind: "phone" | "desktop", intent: string | null) => string;
};

type FenceRun = { ch: string; len: number; info: string };

export function fenceRunOf(line: string): FenceRun | null {
  const m = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
  if (!m) return null;
  if (m[1][0] === "`" && m[2].includes("`")) return null;
  return { ch: m[1][0], len: m[1].length, info: m[2].trim() };
}

// 工具块人话化：fleet-phone / diehao-desktop 代码块不露原文。
// 与正文渲染共用逐行围栏扫描：未闭合（流式中间态）同样吞到文末，
// 同行 JSON（开启行信息串后直接跟 {）也认。
export function humanizeToolBlocks(
  text: string,
  toolLabel: MarkdownRenderOptions["toolLabel"]
): string {
  const stripped = stripBubbleMarkers(text);
  if (
    !stripped.includes("fleet-phone") &&
    !stripped.includes("diehao-desktop") &&
    !stripped.includes("fleet_phone")
  ) {
    return stripped;
  }
  const isToolInfo = (info: string) =>
    /^(fleet-phone|fleet_phone|diehao-desktop)\b/.test(info);
  const label = (info: string, body: string): string => {
    const kind = info.includes("desktop") ? "desktop" : "phone";
    const m = /"intent"\s*:\s*"([^"]{1,60})"/.exec(body);
    return toolLabel(kind, m ? m[1] : null);
  };
  const lines = stripped.split("\n");
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const run = fenceRunOf(lines[i]);
    if (run && isToolInfo(run.info)) {
      const bodyLines: string[] = [];
      // 同行 JSON：信息串里工具名之后的部分算 body 首行。
      const rest = run.info.replace(/^(fleet-phone|fleet_phone|diehao-desktop)\b/, "").trim();
      if (rest) bodyLines.push(rest);
      i += 1;
      while (i < lines.length) {
        const close = fenceRunOf(lines[i]);
        if (close && close.ch === run.ch && close.len >= run.len && !close.info) {
          i += 1;
          break;
        }
        bodyLines.push(lines[i]);
        i += 1;
      }
      out.push(label(run.info, bodyLines.join("\n")));
      continue;
    }
    out.push(lines[i]);
    i += 1;
  }
  return out.join("\n");
}

function renderInline(text: string, opts: MarkdownRenderOptions): string {
  const codeSegments = text.split(/(`[^`\n]+`)/g);
  return codeSegments
    .map((seg) => {
      if (seg.startsWith("`") && seg.endsWith("`") && seg.length >= 2) {
        return `<code class="md-inline-code">${escapeHtml(seg.slice(1, -1))}</code>`;
      }
      // 图片先于链接：![alt](url)。加载失败由全局 error 捕获换成
      // 占位（main.ts），不留标签原文；CSP 只放行 data/blob/self，
      // 远程图失败即占位并保留 alt。
      const imgSegments = seg.split(/(!\[[^\]\n]*\]\((?:https?:\/\/|data:image\/)[^\s)]+\))/g);
      return imgSegments
        .map((part) => {
          const im = /^!\[([^\]\n]*)\]\(((?:https?:\/\/|data:image\/)[^\s)]+)\)$/.exec(part);
          if (im) {
            return `<img class="md-img" src="${escapeHtml(im[2])}" alt="${escapeHtml(im[1])}" loading="lazy" data-md-img="1" />`;
          }
          const linkSegments = part.split(/(\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))/g);
          return linkSegments
            .map((linkPart) => {
              const lm = /^\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)$/.exec(linkPart);
              if (lm) {
                return `<a class="md-link" href="${escapeHtml(lm[2])}" target="_blank" rel="noopener noreferrer">${opts.renderPlain(lm[1])}</a>`;
              }
              const urlSegments = linkPart.split(/(https?:\/\/[^\s<>\]"']+)/g);
              return urlSegments
                .map((uSeg) => {
                  if (/^https?:\/\//i.test(uSeg)) {
                    let cleanUrl = uSeg;
                    let tail = "";
                    const punctMatch = /([.,;:!?。，；：！？】）》」』>]+)$/.exec(cleanUrl);
                    if (punctMatch) {
                      cleanUrl = cleanUrl.slice(0, -punctMatch[1].length);
                      tail = punctMatch[1];
                    }
                    while (cleanUrl.endsWith(")")) {
                      const opens = (cleanUrl.match(/\(/g) ?? []).length;
                      const closes = (cleanUrl.match(/\)/g) ?? []).length;
                      if (closes > opens) {
                        cleanUrl = cleanUrl.slice(0, -1);
                        tail = ")" + tail;
                      } else {
                        break;
                      }
                    }
                    if (/^https?:\/\/\S+$/i.test(cleanUrl)) {
                      return `<a class="md-link" href="${escapeHtml(cleanUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(cleanUrl)}</a>${escapeHtml(tail)}`;
                    }
                  }
                  let html = opts.renderPlain(uSeg);
                  html = html.replace(/\*\*([^*>\n]+)\*\*/g, "<strong>$1</strong>");
                  html = html.replace(/~~([^~\n]+)~~/g, "<del>$1</del>");
                  html = html.replace(/(^|[^*])\*([^*>\n]+)\*(?!\*)/g, "$1<em>$2</em>");
                  return html;
                })
                .join("");
            })
            .join("");
        })
        .join("");
    })
    .join("");
}

// 表格行拆分：首尾管道可选，\| 转义为字面 |，代码段内 | 不拆。
function splitTableRow(row: string): string[] {
  let s = row.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells: string[] = [];
  let cur = "";
  let inCode = false;
  for (let i = 0; i < s.length; i += 1) {
    const ch = s[i];
    if (ch === "\\" && s[i + 1] === "|") {
      cur += "|";
      i += 1;
      continue;
    }
    if (ch === "`") inCode = !inCode;
    if (ch === "|" && !inCode) {
      cells.push(cur.trim());
      cur = "";
      continue;
    }
    cur += ch;
  }
  cells.push(cur.trim());
  return cells;
}

function tableAlignments(sep: string): Array<"left" | "center" | "right" | null> | null {
  const cells = splitTableRow(sep);
  if (!cells.length || !cells.every((c) => /^:?-{1,}:?$/.test(c))) return null;
  return cells.map((c) =>
    c.startsWith(":") && c.endsWith(":") && c.length > 1
      ? "center"
      : c.endsWith(":")
        ? "right"
        : c.startsWith(":")
          ? "left"
          : null
  );
}

type ListItem = { indent: number; ordered: boolean; start: number; text: string };

function parseListItem(line: string): ListItem | null {
  const ul = /^(\s*)[-*+]\s+(.*)$/.exec(line);
  if (ul) return { indent: ul[1].length, ordered: false, start: 1, text: ul[2] };
  const ol = /^(\s*)(\d+)[.)]\s+(.*)$/.exec(line);
  if (ol) {
    return { indent: ol[1].length, ordered: true, start: Number(ol[2]), text: ol[3] };
  }
  return null;
}

// 嵌套列表：按缩进递归；任务列表 [ ]/[x] 渲染禁用 checkbox；
// 有序列表保留 start。续行（缩进对齐的非列表行）并入上一项。
function renderList(
  items: ListItem[],
  from: number,
  baseIndent: number,
  opts: MarkdownRenderOptions
): { html: string; next: number } {
  const ordered = items[from].ordered;
  const start = items[from].start;
  const lis: string[] = [];
  let i = from;
  while (i < items.length && items[i].indent >= baseIndent) {
    if (items[i].indent > baseIndent) break;
    if (items[i].ordered !== ordered) break;
    const item = items[i];
    i += 1;
    let children = "";
    while (i < items.length && items[i].indent > baseIndent) {
      const sub = renderList(items, i, items[i].indent, opts);
      children += sub.html;
      i = sub.next;
    }
    const task = /^\[([ xX])\]\s+(.*)$/.exec(item.text);
    const body = task
      ? `<input type="checkbox" class="md-task-checkbox" disabled${task[1].toLowerCase() === "x" ? " checked" : ""} /> ${renderInline(task[2], opts)}`
      : renderInline(item.text, opts);
    lis.push(`<li>${body}${children}</li>`);
  }
  const tag = ordered ? "ol" : "ul";
  const startAttr = ordered && start !== 1 ? ` start="${start}"` : "";
  return {
    html: `<${tag} class="md-list"${startAttr}>${lis.join("")}</${tag}>`,
    next: i,
  };
}

export function renderMarkdownBlocks(segment: string, opts: MarkdownRenderOptions): string {
  segment = segment.replace(/\[\[hatch_widget:[^\]]+\]\]/g, "");
  segment = segment.replace(/<message_break\s*\/>/g, "\n\n");
  const lines = segment.split("\n");
  const out: string[] = [];
  let i = 0;
  const isTableCandidate = (s: string) => s.includes("|");

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i += 1;
      continue;
    }
    if (/^\s*(?:-{3,}|_{3,}|\*{3,})\s*$/.test(line)) {
      out.push(`<hr class="md-hr" />`);
      i += 1;
      continue;
    }
    const hm = /^\s*(#{1,6})\s+(.+?)\s*#*\s*$/.exec(line);
    if (hm) {
      const level = hm[1].length;
      out.push(
        `<h${level} class="md-h md-h${level}">${renderInline(hm[2], opts)}</h${level}>`
      );
      i += 1;
      continue;
    }
    if (i + 1 < lines.length && isTableCandidate(line)) {
      const aligns = tableAlignments(lines[i + 1]);
      if (aligns && splitTableRow(line).length >= 1 && lines[i + 1].includes("-")) {
        const headers = splitTableRow(line);
        const colCount = Math.max(headers.length, aligns.length);
        const alignAttr = (idx: number) =>
          aligns[idx] ? ` style="text-align:${aligns[idx]}"` : "";
        i += 2;
        const rows: string[][] = [];
        while (i < lines.length && lines[i].trim() && isTableCandidate(lines[i])) {
          rows.push(splitTableRow(lines[i]));
          i += 1;
        }
        out.push(
          `<div class="md-table-wrap"><table class="md-table"><thead><tr>${Array.from(
            { length: colCount },
            (_, idx) =>
              `<th${alignAttr(idx)}>${renderInline(headers[idx] ?? "", opts)}</th>`
          ).join("")}</tr></thead><tbody>${rows
            .map(
              (r) =>
                `<tr>${Array.from({ length: colCount }, (_, idx) => `<td${alignAttr(idx)}>${renderInline(r[idx] ?? "", opts)}</td>`).join("")}</tr>`
            )
            .join("")}</tbody></table></div>`
        );
        continue;
      }
    }
    if (/^\s*>\s?/.test(line)) {
      const qLines: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        qLines.push(lines[i].replace(/^\s*>\s?/, ""));
        i += 1;
      }
      // 引用内递归块级渲染（嵌套列表/标题等），单段纯文本保持原样。
      const inner = renderMarkdownBlocks(qLines.join("\n"), opts);
      out.push(`<blockquote class="md-quote">${inner}</blockquote>`);
      continue;
    }
    if (parseListItem(line)) {
      const items: ListItem[] = [];
      while (i < lines.length) {
        const item = parseListItem(lines[i]);
        if (item) {
          items.push(item);
          i += 1;
          continue;
        }
        // 续行：缩进且非空并入上一项。
        if (lines[i].trim() && /^\s{2,}\S/.test(lines[i]) && items.length) {
          items[items.length - 1].text += `\n${lines[i].trim()}`;
          i += 1;
          continue;
        }
        break;
      }
      let idx = 0;
      while (idx < items.length) {
        const rendered = renderList(items, idx, items[idx].indent, opts);
        out.push(rendered.html);
        idx = rendered.next;
      }
      continue;
    }
    const pLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^\s*(?:#{1,6}\s+|>\s?|(?:-{3,}|_{3,}|\*{3,})\s*$)/.test(lines[i]) &&
      !parseListItem(lines[i]) &&
      !(i + 1 < lines.length && isTableCandidate(lines[i]) && tableAlignments(lines[i + 1]))
    ) {
      pLines.push(lines[i]);
      i += 1;
    }
    if (!pLines.length) {
      // 防御：未知行型不许死循环，按段落原文渲染。
      pLines.push(lines[i]);
      i += 1;
    }
    out.push(`<p class="md-p">${renderInline(pLines.join("\n"), opts)}</p>`);
  }
  return out.join("");
}

function codeBlockHtml(lang: string, code: string, opts: MarkdownRenderOptions): string {
  return `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${escapeHtml(opts.copyCodeLabel)}</button></div><pre class="md-pre"><code>${escapeHtml(code)}</code></pre></div>`;
}

// 正文渲染入口：逐行围栏扫描 + 块级 markdown。气泡标记在此统一
// 剥除（拆多气泡由调用方先 splitBubbles 分段再逐段调用）。
export function renderMarkdownHtml(content: string, opts: MarkdownRenderOptions): string {
  const normalized = humanizeToolBlocks(content.replace(/\r\n/g, "\n"), opts.toolLabel);
  const lines = normalized.split("\n");
  const out: string[] = [];
  let textLines: string[] = [];
  const flushText = () => {
    if (textLines.length) {
      out.push(renderMarkdownBlocks(textLines.join("\n"), opts));
      textLines = [];
    }
  };
  let i = 0;
  while (i < lines.length) {
    const run = fenceRunOf(lines[i]);
    if (!run) {
      textLines.push(lines[i]);
      i += 1;
      continue;
    }
    flushText();
    const lang = run.info.split(/\s+/)[0] || "text";
    const codeLines: string[] = [];
    i += 1;
    while (i < lines.length) {
      const close = fenceRunOf(lines[i]);
      if (close && close.ch === run.ch && close.len >= run.len && !close.info) {
        i += 1;
        break;
      }
      codeLines.push(lines[i]);
      i += 1;
    }
    // 未闭合围栏：codeLines 已吞到文末，照常成块（不截断）。
    out.push(codeBlockHtml(lang, codeLines.join("\n"), opts));
  }
  flushText();
  return out.join("");
}
