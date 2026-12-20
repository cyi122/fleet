// 检查更新说明只展示人话：latest.json 的 notes 曾被 CI 写成
// git log（"- ci: ..." 一串提交记录），无更新时也照样展示，
// 用户看到的就是提交记录墙。这里统一过滤：
// - 没有新版本 -> 空（界面显示「当前已是最新版本。」）
// - 提交记录行（conventional commit 前缀）整行丢弃
// - 剩下的人话行去重后保留；全被丢弃 -> 空（界面用兜底文案）

const COMMIT_LINE_RE =
  /^(ci|fix|feat|docs|chore|refactor|test|tests|build|perf|style|revert|merge|release)(\([^)]*\))?!?:\s/i;

export function isCommitLogLine(line: string): boolean {
  const clean = line.trim().replace(/^[-*•]\s+/, "");
  if (!clean) return true;
  if (COMMIT_LINE_RE.test(clean)) return true;
  // "- fix: stable batch 0.3.9 check build (local 173ba0d)" 这类
  // 带本地提交哈希标注的行同样是提交记录，不是给用户看的说明。
  if (/\(local [0-9a-f]{6,}\)\s*$/i.test(clean)) return true;
  return false;
}

export function humanReleaseNotes(
  raw: string | null | undefined,
  hasUpdate: boolean
): string {
  if (!hasUpdate) return "";
  const seen = new Set<string>();
  const kept: string[] = [];
  for (const line of (raw ?? "").split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || isCommitLogLine(trimmed)) continue;
    if (seen.has(trimmed)) continue;
    seen.add(trimmed);
    kept.push(trimmed);
  }
  return kept.join("\n");
}
