// 前端纯逻辑小件：焦点门控、默认语言、未读判定。
// 抽出来是为了能在无前端测试框架时用 node 直接跑逻辑测试
// （scripts/test-frontend-logic.mjs）。

// 全量渲染后是否允许恢复输入框焦点。
// iOS 上用户下滑收起键盘后元素仍是 activeElement，后台消息渲染若
// refocus 会把键盘重新弹起（群成员回复自动拉起输入法 bug）。
// 只允许两种情况恢复：键盘确实开着，或用户刚刚亲手点了这个输入框
// （渲染重建 DOM 丢焦点的瞬间）。navigator.userActivation 不能用：
// 任意点按后数秒内都为 true，成员回复恰好落在这个窗口就会误弹。
export function mayRestoreInputFocus(opts: {
  platform: string;
  keyboardOpen: boolean;
  msSinceInputTap: number | null;
}): boolean {
  if (opts.platform !== "ios") return true;
  if (opts.keyboardOpen) return true;
  return opts.msSinceInputTap !== null && opts.msSinceInputTap >= 0 && opts.msSinceInputTap < 1000;
}

// 用户亲手点输入框时是否需要 blur+refocus 才能把键盘拉起来。
// iOS 下滑收起键盘后元素仍是 activeElement，再点它没有焦点变化，
// 系统不会重新弹键盘（真机反馈「点输入框键盘根本不弹」）；渲染
// 重建后程序化 refocus 的元素同理。键盘开着时不用动（会打断输入），
// 没聚焦时原生点按自会聚焦弹键盘，也不用动。
export function shouldBlurRefocusOnInputTap(opts: {
  platform: string;
  keyboardOpen: boolean;
  alreadyFocused: boolean;
}): boolean {
  return opts.platform === "ios" && !opts.keyboardOpen && opts.alreadyFocused;
}

// 首次启动的默认语言：用户存过选择就尊重；系统语言是英文才用英文，
// 其余（中文、日文等）一律中文——舰队是中文优先产品。旧逻辑
// 「非 zh 即 en」让日文设备整站判成英文，未翻译串仍是中文、
// 已翻译的按钮却变英文（如「完成」显示 Done）。
export function resolveDefaultLanguage(
  saved: string | null,
  navigatorLanguage: string
): "zh-CN" | "en" {
  if (saved === "zh-CN" || saved === "en") return saved;
  return /^en(?:-|$)/i.test(navigatorLanguage) ? "en" : "zh-CN";
}

// 正在查看目标（"group:{gid}" / "direct:{pid}:{uuid}"）对应的未读
// 计数 key；没在看任何对话返回 null。清未读只认这个：停在列表、
// 我页或开着设置弹窗时 activeAccount/activeGroupId 仍有值，照旧
// 清会把刚到的未读红点清掉。
export function unreadKeyForViewingTarget(viewing: string | null): string | null {
  if (!viewing) return null;
  if (viewing.startsWith("group:")) return viewing;
  if (viewing.startsWith("direct:")) {
    const rest = viewing.slice("direct:".length);
    const colon = rest.indexOf(":");
    if (colon <= 0 || colon === rest.length - 1) return null;
    return `acc:${rest.slice(0, colon)}:${rest.slice(colon + 1)}`;
  }
  return null;
}

// 新消息通知是否应加未读红点：正在看的那个对话不加，其余对话加；
// 群聊结论摘要同步到单聊不加（不是新消息）；test 不加。
export function shouldIncrementUnreadForNotification(
  viewing: string | null,
  payload: {
    kind: string;
    providerId?: string | null;
    accountUuid?: string | null;
    groupId?: string | null;
    title?: string;
    body?: string;
  }
): boolean {
  if (payload.kind === "group") {
    return Boolean(payload.groupId) && viewing !== `group:${payload.groupId}`;
  }
  if (payload.kind === "direct" || payload.kind === "alert") {
    if (!payload.providerId || !payload.accountUuid) return false;
    if (
      payload.kind === "direct" &&
      /结论摘要|群聊摘要同步/.test(`${payload.title ?? ""} ${payload.body ?? ""}`)
    ) {
      return false;
    }
    return viewing !== `direct:${payload.providerId}:${payload.accountUuid}`;
  }
  return false;
}
