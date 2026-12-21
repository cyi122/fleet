// [[气泡]] 分段标记前端唯一入口 splitBubbles（单聊/群聊/历史/
// 流式四处渲染共用，禁止各处散写）+ strip（与后端
// reply_capture::split_marker_bubbles 同口径）：只认整行标记
// （可带空格），代码围栏（``` / ~~~，闭合长度 >= 开启）内的
// 同名行不拆不剥。存量消息（后端未拆的）靠这里兜底，标记
// 在任何视图都不许露出。

const BUBBLE_MARKER_LINES = new Set([
"[[气泡]]",
"[[bubble]]",
"---气泡---",
"<<<气泡>>>",
"\u3010气泡\u3011",
]);

export function isBubbleMarkerLine(line: string): boolean {
return BUBBLE_MARKER_LINES.has(line.trim());
}

// 围栏开启/闭合判定：行首至多 3 空格，>=3 个 ` 或 ~。
// 返回 { ch, len, info}；闭合行信息串必须为空（CommonMark）。
function fenceRun(line: string): { ch: string; len: number; info: string} | null {
const m = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
if (!m) return null;
// 反引号围栏信息串不许含反引号（否则是行内代码段落）。
if (m[1][0] === "`" && m[2].includes("`")) return null;
return { ch: m[1][0], len: m[1].length, info: m[2].trim()};
}

// 逐行扫描，返回去掉标记行后的段落数组（段内原文保留）。
// 无标记返回 null；有标记但只剩一段非空也返回该一段数组
// （调用方决定拆气泡还是只剥标记，单段标记同样不露）。
export function splitBubbles(text: string): string[] | null {
if (!text.includes("气泡") &&!text.includes("bubble")) return null;
const segments: string[][] = [[]];
let fence: { ch: string; len: number} | null = null;
let sawMarker = false;
for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
const run = fenceRun(line);
if (fence) {
if (run && run.ch === fence.ch && run.len >= fence.len &&!run.info) {
fence = null;
}
segments[segments.length - 1].push(line);
continue;
}
if (run) {
fence = { ch: run.ch, len: run.len};
segments[segments.length - 1].push(line);
continue;
}
if (isBubbleMarkerLine(line)) {
sawMarker = true;
segments.push([]);
continue;
}
segments[segments.length - 1].push(line);
}
if (!sawMarker) return null;
return segments
.map((seg) => seg.join("\n").trim())
.filter((seg) => seg.length > 0);
}

// 只剥标记不拆段：折叠预览 / 流式 / 引用 / 列表预览 / 搜索用。
// 段间以空行连接；无标记原样返回。
export function stripBubbleMarkers(text: string): string {
const segments = splitBubbles(text);
if (!segments) return text;
return segments.join("\n\n");
}

// 流式拆分：标记行一完整出现就拆，后续内容进新气泡，不许先合
// 成一气泡、Done 时才拆。标记后尚无正文时保留尾部空段（渲染层
// 显示输入中占位），正文一到直接填进该段。围栏内标记不拆；
// 无标记返回 null；首/中间空段丢弃，只保留尾部空段。
export function splitBubblesStreaming(text: string): string[] | null {
  if (!text.includes("气泡") && !text.includes("bubble")) return null;
  const segments: string[][] = [[]];
  let fence: { ch: string; len: number } | null = null;
  let sawMarker = false;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const run = fenceRun(line);
    if (fence) {
      if (run && run.ch === fence.ch && run.len >= fence.len && !run.info) {
        fence = null;
      }
      segments[segments.length - 1].push(line);
      continue;
    }
    if (run) {
      fence = { ch: run.ch, len: run.len };
      segments[segments.length - 1].push(line);
      continue;
    }
    if (isBubbleMarkerLine(line)) {
      sawMarker = true;
      segments.push([]);
      continue;
    }
    segments[segments.length - 1].push(line);
  }
  if (!sawMarker) return null;
  const trimmed = segments.map((seg) => seg.join("\n").trim());
  const out = trimmed.filter((seg, i) => seg.length > 0 || i === trimmed.length - 1);
  return out.length ? out : [""];
}
