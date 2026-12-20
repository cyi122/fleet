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
