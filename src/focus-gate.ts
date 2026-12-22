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
  keyboardState?: KeyboardState;
}): boolean {
  if (opts.platform !== "ios") return true;
  // 三态优先于布尔/点按窗口：closed 是 vv 确认用户已收键盘，
  // 哪怕刚点过输入框（开着时点光标、随即下滑收起）也不许
  // refocus 把键盘再弹起来——群回复快照渲染正是落在这个窗口。
  // 点按窗口只在 unknown（键盘打开动画中）救重建丢焦点。
  if (opts.keyboardState === "open") return true;
  if (opts.keyboardState === "closed") return false;
  if (opts.keyboardState === undefined && opts.keyboardOpen) return true;
  return opts.msSinceInputTap !== null && opts.msSinceInputTap >= 0 && opts.msSinceInputTap < 1000;
}

// 是否记录这次点按供焦点恢复判定：键盘已开时点输入框只是移
// 光标，不是「要键盘」的意图；记录下来会在用户随即收键盘后
// 被 mayRestore 的点按窗口误用、回复到达时把键盘弹回来。
export function shouldRecordInputTapForFocusRestore(opts: {
  platform: string;
  keyboardState: KeyboardState;
}): boolean {
  return opts.platform !== "ios" || opts.keyboardState !== "open";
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
  composing?: boolean;
  keyboardState?: KeyboardState;
}): boolean {
  // 组字中 blur 会取消组字：哪怕键盘开合检测误报收起，也不许动焦点。
  if (opts.composing) return false;
  if (opts.platform !== "ios" || !opts.alreadyFocused) return false;
  // 三态优先：只有 vv 确认 closed（用户下滑/Done 收起、元素仍
  // 聚焦）才 blur+refocus 拉键盘。unknown 是打开动画中/未确认，
  // ios-kb-open 类此时还没挂上，旧判定只看类会误判「键盘没开」
  // 对已聚焦输入框 blur+refocus，键盘先缩后弹。open 更不许动。
  if (opts.keyboardState !== undefined) return opts.keyboardState === "closed";
  return !opts.keyboardOpen;
}

// 键盘状态三态：open=visualViewport 确认收缩；closed=vv 已恢复
// 到基准（或无可编辑焦点）；unknown=有可编辑焦点但 vv 既未确认
// 收缩也未确认恢复（浮动键盘/分屏/检测失效都落这里）。聚焦即可
// 编辑视为开/未知，只有 vv 恢复才允许 flush——单点差值检测失效
// 时默认延后，不再默认放行重建。
export type KeyboardState = "open" | "unknown" | "closed";

export function nextKeyboardState(opts: {
  prev: KeyboardState;
  hasEditableFocus: boolean;
  baselineHeight: number;
  viewportHeight: number;
}): KeyboardState {
  if (!opts.hasEditableFocus) return "closed";
  if (opts.baselineHeight > 0) {
    const shrink = opts.baselineHeight - opts.viewportHeight;
    if (shrink > 150) return "open";
    // 只有曾经确认开过、vv 又恢复到基准附近，才算确认收起；
    // 从未收缩过（浮动键盘等）保持 unknown，不许误判 closed。
    if (opts.prev === "open" && shrink <= 4) return "closed";
    // 已确认收起后 vv 保持恢复即保持 closed；重新点按/focusin 由
    // 调用方先置 unknown，再由 vv 收缩确认 open。
    if (opts.prev === "closed" && shrink <= 4) return "closed";
  }
  return opts.prev === "open" ? "open" : "unknown";
}

// 键盘确认收起（open→closed）时是否释放可编辑焦点：iOS 点
// Done/下滑收键盘后 textarea 仍是 first responder，之后成员
// 回复渲染/布局变化会让 WKWebView 把键盘重新呈现（47s 自动
// 弹、60s 一闪），页面滚动偏移也不复位（发送后上部空白）。
// 收键盘即 blur，下次点按原生聚焦；unknown/open 不动（用户
// 还在输入/打开动画中），组字中不动。
export function shouldReleaseInputFocusOnKeyboardClose(opts: {
  platform: string;
  prev: KeyboardState;
  next: KeyboardState;
  hasEditableFocus: boolean;
  composing: boolean;
}): boolean {
  return (
    opts.platform === "ios" &&
    opts.prev === "open" &&
    opts.next === "closed" &&
    opts.hasEditableFocus &&
    !opts.composing
  );
}

// 全量渲染是否必须延后（反转默认）：iOS 上有可编辑元素聚焦
// （不限白名单）且键盘开/未知时，一切渲染延后——前台/后台不
// 再区分，发送初帧、异步完成、快照到达都一样，因为病根是
// innerHTML 重建聚焦中的 textarea 本身。force 只留用户手势
// 当场弹窗/导航（setModal、切 tab/进会话）；异步事件
// （open-direct-chat 等）不许 force。消息区/横幅走局部更新
// 不碰输入框，不受延后影响。
export function shouldDeferRenderForInput(opts: {
  force?: boolean;
  platform: string;
  keyboardState: KeyboardState;
  composing: boolean;
  focusedEditable: boolean;
}): boolean {
  if (opts.force) return false;
  if (opts.composing) return true;
  if (!opts.focusedEditable) return false;
  return opts.platform === "ios" && opts.keyboardState !== "closed";
}

// 旧名保留给既有调用/测试语义对照：background 不再影响判定。
export function shouldDeferBackgroundRenderForInput(opts: {
  background: boolean;
  force?: boolean;
  platform: string;
  keyboardOpen: boolean;
  composing: boolean;
  focusedPreservedInput: boolean;
}): boolean {
  return shouldDeferRenderForInput({
    force: opts.force,
    platform: opts.platform,
    keyboardState: opts.keyboardOpen ? "open" : "unknown",
    composing: opts.composing,
    focusedEditable: opts.focusedPreservedInput,
  });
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
