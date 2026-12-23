// 前端纯逻辑测试（无测试框架）：node scripts/test-frontend-logic.mjs
// Node >= 22.6 可直接 import .ts（type stripping）；逻辑在 src/direct-mode.ts。
import assert from "node:assert/strict";
import {
  canToggleDirectWebMode,
  resolveDirectModeSegActive,
  resolveUsesNativeDirectStage,
  groupControlsOpenOnEnter,
  directViewingTarget,
  groupViewingTarget,
  isViewingNotificationTarget,
} from "../src/direct-mode.ts";
import {
  mayRestoreInputFocus,
  nextKeyboardState,
  resolveDefaultLanguage,
  shouldBlurRefocusOnInputTap,
  shouldDeferBackgroundRenderForInput,
  shouldReleaseInputFocusOnKeyboardClose,
  shouldDeferRenderForInput,
  shouldIncrementUnreadForNotification,
  unreadKeyForViewingTarget,
} from "../src/focus-gate.ts";
import { splitBubbles, splitBubblesStreaming, stripBubbleMarkers } from "../src/bubble-markers.ts";
import { humanizeToolBlocks, renderMarkdownHtml } from "../src/markdown.ts";
import { humanReleaseNotes, isCommitLogLine } from "../src/update-notes.ts";
import { readFileSync } from "node:fs";

let passed = 0;
function check(name, fn) {
  fn();
  passed += 1;
  console.log(`ok - ${name}`);
}

const muse = (extra = {}) => ({
  providerId: "muse",
  authState: "authenticated",
  lightweightChat: false,
  directModePref: null,
  ...extra,
});

// 1) 协议/网页：用户选择优先于 phoneReady 强制原生
check("muse 未选过 + phoneReady -> 原生（旧默认）", () => {
  assert.equal(resolveUsesNativeDirectStage(muse(), true, true), true);
});
check("muse 未选过 + 无 phoneReady + 未开轻量 -> 网页", () => {
  assert.equal(resolveUsesNativeDirectStage(muse(), false, true), false);
});
check("muse 选了网页 + phoneReady -> 网页（不被强制原生）", () => {
  assert.equal(
    resolveUsesNativeDirectStage(muse({ directModePref: "web" }), true, true),
    false
  );
});
check("muse 选了网页 + 开过轻量 -> 仍网页", () => {
  assert.equal(
    resolveUsesNativeDirectStage(
      muse({ directModePref: "web", lightweightChat: true }),
      true,
      true
    ),
    false
  );
});
check("muse 选了协议 + 无 phoneReady + 未开轻量 -> 原生", () => {
  assert.equal(
    resolveUsesNativeDirectStage(muse({ directModePref: "proto" }), false, true),
    true
  );
});
check("muse 未登录 -> 不走原生（先网页登录），选了协议也一样", () => {
  assert.equal(
    resolveUsesNativeDirectStage(
      muse({ authState: "unknown", directModePref: "proto" }),
      true,
      true
    ),
    false
  );
});
check("hark 同 muse 口径", () => {
  const hark = { ...muse({ directModePref: "web" }), providerId: "hark" };
  assert.equal(resolveUsesNativeDirectStage(hark, true, true), false);
});
check("cue/xiaodou 纯原生不受偏好影响", () => {
  assert.equal(
    resolveUsesNativeDirectStage(
      { providerId: "cue", directModePref: "web" },
      false,
      true
    ),
    true
  );
  assert.equal(
    resolveUsesNativeDirectStage({ providerId: "xiaodou" }, false, true),
    true
  );
});
check("dot 移动端始终原生；桌面选网页走网页", () => {
  const dot = { providerId: "dot", lightweightChat: true, directModePref: "web" };
  assert.equal(resolveUsesNativeDirectStage(dot, false, true), true);
  assert.equal(resolveUsesNativeDirectStage(dot, false, false), false);
});
check("普通网页成员 -> 网页；空账号 -> 网页", () => {
  assert.equal(
    resolveUsesNativeDirectStage(
      { providerId: "gpt", authState: "authenticated", directModePref: "proto" },
      true,
      true
    ),
    false
  );
  assert.equal(resolveUsesNativeDirectStage(undefined, true, true), false);
});

check("双模式成员才有切换控件；dot 移动端无、桌面有", () => {
  assert.equal(canToggleDirectWebMode(muse(), true), true);
  assert.equal(
    canToggleDirectWebMode({ providerId: "hark" }, true),
    true
  );
  assert.equal(canToggleDirectWebMode({ providerId: "dot" }, true), false);
  assert.equal(canToggleDirectWebMode({ providerId: "dot" }, false), true);
  assert.equal(canToggleDirectWebMode({ providerId: "cue" }, true), false);
  assert.equal(canToggleDirectWebMode({ providerId: "xiaodou" }, true), false);
  assert.equal(canToggleDirectWebMode({ providerId: "gpt" }, true), false);
  assert.equal(canToggleDirectWebMode(undefined, true), false);
});
check("原生页 seg 按真实选择高亮：选网页显示网页、选协议显示协议", () => {
  assert.equal(
    resolveDirectModeSegActive(muse({ directModePref: "web" }), true, true),
    "web"
  );
  assert.equal(
    resolveDirectModeSegActive(muse({ directModePref: "proto" }), false, true),
    "proto"
  );
  assert.equal(resolveDirectModeSegActive(muse(), true, true), "proto");
  assert.equal(resolveDirectModeSegActive(muse(), false, true), "web");
});

// 2) 群面板：只在首次建群弹出，之后默认收起
check("首次建群进入 -> 展开", () => {
  assert.equal(groupControlsOpenOnEnter("g1", "g1"), true);
});
check("之后再进同一群 -> 收起", () => {
  assert.equal(groupControlsOpenOnEnter("g1", null), false);
});
check("切到别的群 -> 收起（哪怕刚建了另一个群）", () => {
  assert.equal(groupControlsOpenOnEnter("g2", "g1"), false);
});

// 3) 通知横幅：正在查看的对话不弹
check("看 Muse 单聊时 Muse 单聊新消息 -> 抑制", () => {
  const viewing = directViewingTarget("muse", "u1");
  assert.equal(
    isViewingNotificationTarget(viewing, {
      kind: "direct",
      providerId: "muse",
      accountUuid: "u1",
    }),
    true
  );
});
check("看 Muse 单聊时别的成员/群消息 -> 不抑制", () => {
  const viewing = directViewingTarget("muse", "u1");
  assert.equal(
    isViewingNotificationTarget(viewing, {
      kind: "direct",
      providerId: "muse",
      accountUuid: "u2",
    }),
    false
  );
  assert.equal(
    isViewingNotificationTarget(viewing, { kind: "group", groupId: "g1" }),
    false
  );
});
check("看群聊时该群新消息 -> 抑制；alert/test 不抑制", () => {
  const viewing = groupViewingTarget("g1");
  assert.equal(
    isViewingNotificationTarget(viewing, { kind: "group", groupId: "g1" }),
    true
  );
  assert.equal(
    isViewingNotificationTarget(viewing, {
      kind: "alert",
      providerId: "muse",
      accountUuid: "u1",
    }),
    false
  );
  assert.equal(isViewingNotificationTarget(null, { kind: "group", groupId: "g1" }), false);
});

check("记住选择：成员互不串（A选网页 B选协议各自恢复）", () => {
  assert.equal(resolveUsesNativeDirectStage(muse({ directModePref: "web" }), true, true), false);
  assert.equal(resolveUsesNativeDirectStage(muse({ directModePref: "proto" }), false, true), true);
});
check("记录损坏（非法值）回退默认不卡", () => {
  assert.equal(resolveUsesNativeDirectStage(muse({ directModePref: "garbage" }), false, true), false);
  assert.equal(resolveUsesNativeDirectStage(muse({ directModePref: "garbage" }), true, true), true);
});

check("iOS 渲染永不自动恢复焦点：全三态/点按窗口/键盘开着一律 false（键盘只认手动点）", () => {
  for (const keyboardState of ["open", "unknown", "closed", undefined]) {
    for (const msSinceInputTap of [null, 0, 100, 999, 3000]) {
      for (const keyboardOpen of [true, false]) {
        assert.equal(
          mayRestoreInputFocus({ platform: "ios", keyboardOpen, msSinceInputTap, keyboardState }),
          false
        );
      }
    }
  }
});
check("非 iOS 保持原行为（桌面/Android 渲染恢复焦点）", () => {
  assert.equal(mayRestoreInputFocus({ platform: "macos", keyboardOpen: false, msSinceInputTap: null }), true);
  assert.equal(mayRestoreInputFocus({ platform: "android", keyboardOpen: false, msSinceInputTap: null }), true);
  assert.equal(mayRestoreInputFocus({ platform: "windows", keyboardOpen: false, msSinceInputTap: null }), true);
});
// 回归（0.3.11c 真机：多成员同时回复键盘残留弹一次立马收回）：
// 模拟同时回复的渲染序列——发送后收键盘动画中（open 粘性）、
// 流式快照、汇总快照、flush 全量渲染、force 导航渲染，每一步
// 断言不调用 focus 恢复。旧门控在 open/unknown+点按窗口会 true。
check("同时回复渲染序列：iOS 任一阶段都不恢复焦点", () => {
  const sequence = [
    { keyboardState: "open", msSinceInputTap: 100 },    // 刚点发送、键盘收起动画中
    { keyboardState: "unknown", msSinceInputTap: 300 }, // 成员1流式快照
    { keyboardState: "unknown", msSinceInputTap: 800 }, // 成员2同时回复
    { keyboardState: "closed", msSinceInputTap: null }, // vv 恢复确认收起
    { keyboardState: "open", msSinceInputTap: null },   // 状态误判 open（基准污染）
    { keyboardState: "unknown", msSinceInputTap: 0 },   // 汇总/补充气泡快照
  ];
  let focusCalls = 0;
  for (const step of sequence) {
    if (mayRestoreInputFocus({ platform: "ios", keyboardOpen: step.keyboardState === "open", ...step })) {
      focusCalls += 1;
    }
  }
  assert.equal(focusCalls, 0);
});
check("源码守卫：点按窗口已删、后端群派活 refocus 仅桌面（iOS 不程序化 set_focus）", () => {
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.doesNotMatch(main, /lastInputTapAt/);
  assert.doesNotMatch(main, /shouldRecordInputTapForFocusRestore/);
  const rust = readFileSync(
    new URL("../src-tauri/src/session_manager/group_execution.rs", import.meta.url),
    "utf8"
  );
  const idx = rust.indexOf("should_refocus_manager");
  assert.ok(idx > 0);
  // set_focus 必须被 #[cfg(desktop)] 块包住：其前 600 字符内有 cfg(desktop)
  assert.match(rust.slice(Math.max(0, idx - 600), idx), /#\[cfg\(desktop\)\]/);
});

check("iOS 点已聚焦但键盘收起的输入框 -> blur+refocus 拉键盘", () => {
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: false, alreadyFocused: true }),
    true
  );
});
check("键盘开着/未聚焦/非 iOS 点输入框 -> 不 blur（不打断输入、原生聚焦）", () => {
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: true, alreadyFocused: true }),
    false
  );
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: false, alreadyFocused: false }),
    false
  );
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "android", keyboardOpen: false, alreadyFocused: true }),
    false
  );
});
check("三态 unknown/open 点已聚焦输入框 -> 不 blur（打开动画中不先缩后弹）", () => {
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: false, alreadyFocused: true, keyboardState: "unknown" }),
    false
  );
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: false, alreadyFocused: true, keyboardState: "open" }),
    false
  );
  assert.equal(
    shouldBlurRefocusOnInputTap({ platform: "ios", keyboardOpen: true, alreadyFocused: true, keyboardState: "closed" }),
    true
  );
});

// 键盘弹缩打断输入回归（0.3.10b 真机）：旧链路是组字期快照整表
// 延后 -> compositionend 全量 render 重建 textarea -> 键盘开着
// mayRestore=true 对新节点 focus，旧节点移除已收键盘 => 弹/缩。
// 修法：后台全量渲染在输入期间延后，消息区局部更新不碰输入框。
check("后台渲染+键盘开着+输入框聚焦 -> 延后（成员回复不重建 textarea）", () => {
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: true, platform: "ios", keyboardOpen: true,
    composing: false, focusedPreservedInput: true,
  }), true);
});
check("后台渲染+组字中 -> 延后（任意平台，不丢组字）", () => {
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: true, platform: "ios", keyboardOpen: true,
    composing: true, focusedPreservedInput: true,
  }), true);
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: true, platform: "macos", keyboardOpen: false,
    composing: true, focusedPreservedInput: true,
  }), true);
});
check("组字中前台渲染也延后，force（弹窗/导航）不延后", () => {
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: false, platform: "ios", keyboardOpen: true,
    composing: true, focusedPreservedInput: true,
  }), true);
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: false, force: true, platform: "ios", keyboardOpen: true,
    composing: true, focusedPreservedInput: true,
  }), false);
  // 反转默认：键盘开着没组字，前台渲染（发送初帧等）也延后，
  // 只有 force（手势弹窗/导航）放行。
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: false, platform: "ios", keyboardOpen: true,
    composing: false, focusedPreservedInput: true,
  }), true);
});
check("main.ts 接线：异步完成渲染标 background（成员回复不重建）", () => {
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /cueDirectSending = false;\s*\n\s*rerenderPreservingScroll\(true\);/);
  assert.match(main, /if \(changed\) rerenderPreservingScroll\(true\);/);
  assert.ok((main.match(/render\(\{ background: true \}\);\s*\n\s*restoreScrollPosition\(\);/g) ?? []).length >= 3);
});
check("没在输入（未聚焦）后台渲染不延后且不弹键盘", () => {
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: true, platform: "ios", keyboardOpen: false,
    composing: false, focusedPreservedInput: false,
  }), false);
  // 反转默认：键盘未确认收起（unknown）+仍聚焦 -> 延后；只有
  // vv 恢复确认 closed 才 flush（见三态测试）。iOS mayRestore
  // 恒 false -> flush 时不 refocus，键盘不被弹起。
  assert.equal(shouldDeferBackgroundRenderForInput({
    background: true, platform: "ios", keyboardOpen: false,
    composing: false, focusedPreservedInput: true,
  }), true);
  assert.equal(mayRestoreInputFocus({
    platform: "ios", keyboardOpen: false, msSinceInputTap: null,
  }), false);
});
check("组字中点输入框 -> 不 blur+refocus（不取消组字）", () => {
  assert.equal(shouldBlurRefocusOnInputTap({
    platform: "ios", keyboardOpen: false, alreadyFocused: true, composing: true,
  }), false);
});
check("main.ts 接线：后台渲染延后、组字期先局部更新、收键盘 flush", () => {
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /shouldDeferRenderForInput\(\{/);
  assert.match(main, /scheduleDeferredRenderFlush\(120\)/);
  assert.match(main, /cancelDeferredRenderFlush\(\);/);
  assert.match(main, /shouldDeferRenderForInput\(\{/);
  assert.doesNotMatch(main, /focusedPreservedInput/);
  assert.doesNotMatch(main, /lastInputTapAt/);
  // 快照处理：群消息局部更新必须排在组字延后之前（组字期消息照常
  // 局部刷新、不重建 textarea）；旧顺序正是打断输入的根因链。
  const partialIdx = main.indexOf('document.activeElement?.id === "group-chat-input"');
  const composingDeferIdx = main.indexOf("pendingRenderAfterComposition = true;", partialIdx);
  assert.ok(partialIdx > 0 && composingDeferIdx > partialIdx);
  // 快照全量渲染与未读重渲染都标 background
  assert.match(main, /render\(\{ background: true \}\);\s*\n\s*if \(!pendingBackgroundRender\) restoreScrollPosition\(\);/);
});

check("默认语言：日文/中文设备 -> 中文（完成不显示 Done），英文设备 -> 英文", () => {
  assert.equal(resolveDefaultLanguage(null, "ja-JP"), "zh-CN");
  assert.equal(resolveDefaultLanguage(null, "zh-CN"), "zh-CN");
  assert.equal(resolveDefaultLanguage(null, "en-US"), "en");
  assert.equal(resolveDefaultLanguage(null, ""), "zh-CN");
});
check("默认语言：存过的选择优先，不被系统语言覆盖", () => {
  assert.equal(resolveDefaultLanguage("en", "ja-JP"), "en");
  assert.equal(resolveDefaultLanguage("zh-CN", "en-US"), "zh-CN");
  assert.equal(resolveDefaultLanguage("garbage", "en-US"), "en");
});

check("清未读只认正在看的对话：列表/弹窗（viewing=null）不清", () => {
  assert.equal(unreadKeyForViewingTarget(null), null);
  assert.equal(unreadKeyForViewingTarget("group:g1"), "group:g1");
  assert.equal(unreadKeyForViewingTarget("direct:muse:u1"), "acc:muse:u1");
  assert.equal(unreadKeyForViewingTarget("direct:api:ext:1"), "acc:api:ext:1");
  assert.equal(unreadKeyForViewingTarget("direct:muse:"), null);
});
check("不在对话新消息 -> 加未读红点；在对话内 -> 不加", () => {
  assert.equal(
    shouldIncrementUnreadForNotification(null, { kind: "group", groupId: "g1" }),
    true
  );
  assert.equal(
    shouldIncrementUnreadForNotification("group:g2", { kind: "group", groupId: "g1" }),
    true
  );
  assert.equal(
    shouldIncrementUnreadForNotification("group:g1", { kind: "group", groupId: "g1" }),
    false
  );
  assert.equal(
    shouldIncrementUnreadForNotification(null, {
      kind: "direct", providerId: "muse", accountUuid: "u1", title: "Muse", body: "hi",
    }),
    true
  );
  assert.equal(
    shouldIncrementUnreadForNotification("direct:muse:u1", {
      kind: "direct", providerId: "muse", accountUuid: "u1", title: "Muse", body: "hi",
    }),
    false
  );
  assert.equal(
    shouldIncrementUnreadForNotification("direct:muse:u1", {
      kind: "alert", providerId: "muse", accountUuid: "u1",
    }),
    false
  );
});
check("群结论摘要同步/test 不加未读", () => {
  assert.equal(
    shouldIncrementUnreadForNotification(null, {
      kind: "direct", providerId: "muse", accountUuid: "u1",
      title: "Muse", body: "本轮结论摘要：…",
    }),
    false
  );
  assert.equal(shouldIncrementUnreadForNotification(null, { kind: "test" }), false);
});

// 源码接线守卫：纯逻辑对了但没接进 main.ts/CSS 等于没修。
check("main.ts 接线：点按 blur+refocus、移动端列表不上报 viewing、语言纠正", () => {
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /shouldBlurRefocusOnInputTap\(\{/);
  assert.match(main, /el\.blur\(\);\s*\n\s*el\.focus\(\{ preventScroll: true \}\)/);
  assert.match(main, /!isMobile && viewMode === "provider"/);
  assert.match(main, /resolveDefaultLanguage\(savedLanguage, navigator\.language\)/);
  assert.match(main, /unreadKeyForViewingTarget\(computeViewingTarget\(\)\)/);
  assert.doesNotMatch(main, />Done</);
});
check("styles.css 接线：输入框容器纵向排布、字数统计留位", () => {
  const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  const tail = css.slice(css.lastIndexOf("输入框占位/附件重叠修正"));
  assert.match(tail, /flex-direction: column/);
  assert.match(tail, /padding-right: 56px/);
});


check("检查更新说明：提交记录过滤、无更新为空、人话保留去重", () => {
  const commitWall = [
    "- ci: fresh iOS rust-cache key for Xcode 16.4",
    "- ci: pin DEVELOPER_DIR to Xcode 16.4 for iOS build",
    "- fix: stable batch 0.3.9 check build (local 173ba0d)",
    "- docs: README 更新到 v0.3.8 最新版",
  ].join("\n");
  assert.equal(humanReleaseNotes(commitWall, true), "");
  assert.equal(humanReleaseNotes("修复键盘自动弹。", false), "");
  assert.equal(
    humanReleaseNotes("修复键盘自动弹。\n- fix: keyboard\n修复键盘自动弹。\n多气泡拆分。", true),
    "修复键盘自动弹。\n多气泡拆分。"
  );
  assert.equal(isCommitLogLine("- feat(phone): layer 2"), true);
  assert.equal(isCommitLogLine("- 修复：键盘自动弹"), false);
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /humanReleaseNotes\(res\.releaseNotes, hasUpdate\)/);
  assert.doesNotMatch(main, /noteText \|\| t\("当前已是最新版本。"\)/);
});

// ---- 键盘三态与反转延后 ----
check("键盘三态：聚焦未收缩=unknown、收缩=open、vv恢复=closed、浮动键盘保持unknown", () => {
  const base = { hasEditableFocus: true, baselineHeight: 800 };
  assert.equal(nextKeyboardState({ ...base, prev: "unknown", viewportHeight: 800 }), "unknown");
  assert.equal(nextKeyboardState({ ...base, prev: "unknown", viewportHeight: 500 }), "open");
  assert.equal(nextKeyboardState({ ...base, prev: "open", viewportHeight: 798 }), "closed");
  assert.equal(nextKeyboardState({ ...base, prev: "closed", viewportHeight: 800 }), "closed");
  assert.equal(nextKeyboardState({ ...base, prev: "open", viewportHeight: 650 }), "open");
  assert.equal(nextKeyboardState({ prev: "open", hasEditableFocus: false, baselineHeight: 800, viewportHeight: 500 }), "closed");
  assert.equal(nextKeyboardState({ prev: "unknown", hasEditableFocus: true, baselineHeight: 0, viewportHeight: 500 }), "unknown");
});
check("反转延后：iOS聚焦+开/未知一切延后，closed/未聚焦/force放行，非iOS仅组字延后", () => {
  const d = (o) => shouldDeferRenderForInput({ platform: "ios", keyboardState: "open", composing: false, focusedEditable: true, ...o });
  assert.equal(d({}), true);
  assert.equal(d({ keyboardState: "unknown" }), true);
  assert.equal(d({ keyboardState: "closed" }), false);
  assert.equal(d({ focusedEditable: false }), false);
  assert.equal(d({ force: true }), false);
  assert.equal(d({ platform: "macos" }), false);
  assert.equal(d({ platform: "macos", composing: true }), true);
  assert.equal(d({ platform: "android", keyboardState: "unknown" }), false);
});
check("收键盘释放焦点：仅 iOS open→closed+聚焦+非组字，防回复渲染重弹键盘/上部空白", () => {
  const r = (o) => shouldReleaseInputFocusOnKeyboardClose({ platform: "ios", prev: "open", next: "closed", hasEditableFocus: true, composing: false, ...o });
  assert.equal(r({}), true);
  assert.equal(r({ prev: "unknown" }), false);
  assert.equal(r({ next: "unknown" }), false);
  assert.equal(r({ hasEditableFocus: false }), false);
  assert.equal(r({ composing: true }), false);
  assert.equal(r({ platform: "android" }), false);
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /shouldReleaseInputFocusOnKeyboardClose/);
  assert.match(main, /iosKeyboardState === "closed" && window\.scrollY !== 0/);
  const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /\.group-msg\{content-visibility/);
});
check("main.ts 接线：open-direct-chat 不 force；自加审批横幅已清、对话内审批卡保留", () => {
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /forceRender: false/);
  assert.doesNotMatch(main, /GlobalApprovalBanner|global-approval/);
  // 上游协议界面审批卡（单聊/群聊 waiting_approval）不许误伤。
  assert.match(main, /direct-approval-summary/);
  assert.match(main, /group-approval-input-/);
  const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /global-approval/);
});

// ---- [[气泡]] split/strip ----
check("splitBubbles：整行标记拆段、变体、围栏内不拆、行内不拆、单段剥标记", () => {
  assert.deepEqual(splitBubbles("一\n[[气泡]]\n二"), ["一", "二"]);
  assert.deepEqual(splitBubbles("一\n---气泡---\n二\n【气泡】\n三"), ["一", "二", "三"]);
  assert.deepEqual(splitBubbles("一\n[[bubble]]\n二\n<<<气泡>>>\n三"), ["一", "二", "三"]);
  assert.equal(splitBubbles("```\n[[气泡]]\n```\n正文"), null);
  assert.equal(splitBubbles("~~~\n[[气泡]]\n~~~\n正文"), null);
  assert.equal(splitBubbles("说 [[气泡]] 这个标记\n下一行"), null);
  assert.deepEqual(splitBubbles("[[气泡]]\n只有一段"), ["只有一段"]);
  assert.equal(stripBubbleMarkers("[[气泡]]\n只有一段"), "只有一段");
  assert.equal(stripBubbleMarkers("一\n[[气泡]]\n二"), "一\n\n二");
  assert.equal(stripBubbleMarkers("无标记"), "无标记");
  // 围栏闭合长度不足不算闭合，标记仍在围栏内
  assert.equal(splitBubbles("````\n```\n[[气泡]]\n````\n正文"), null);
  // 流式：标记一出现就拆，尾部空段保留等后续正文进新气泡。
  assert.deepEqual(splitBubblesStreaming("一\n[[气泡]]\n"), ["一", ""]);
  assert.deepEqual(splitBubblesStreaming("一\n[[气泡]]\n二"), ["一", "二"]);
  assert.deepEqual(splitBubblesStreaming("一\n[[气泡]]"), ["一", ""]);
  assert.equal(splitBubblesStreaming("```\n[[气泡]]\n```"), null);
  assert.equal(splitBubblesStreaming("没有标记"), null);
});

// ---- Markdown 速查样本回归 ----
const mdOpts = {
  renderPlain: (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;"),
  copyCodeLabel: "复制代码",
  toolLabel: (kind, intent) => `[${kind === "desktop" ? "操控电脑" : "操控手机"}${intent ? `：${intent}` : ""}]`,
};
const md = (text) => renderMarkdownHtml(text, mdOpts);

check("markdown 标题/段落/hr/链接/图片", () => {
  const html = md("# 一级\n\n## 二级 ##\n\n正文 **粗** *斜* ~~删~~ `code`\n\n---\n\n[链接](https://example.com) 与 https://example.com/a。\n\n![图注](https://example.com/x.png)");
  assert.match(html, /<h1 class="md-h md-h1">一级<\/h1>/);
  assert.match(html, /<h2 class="md-h md-h2">二级<\/h2>/);
  assert.match(html, /<strong>粗<\/strong>/);
  assert.match(html, /<em>斜<\/em>/);
  assert.match(html, /<del>删<\/del>/);
  assert.match(html, /<code class="md-inline-code">code<\/code>/);
  assert.match(html, /<hr class="md-hr" \/>/);
  assert.match(html, /<a class="md-link" href="https:\/\/example\.com"[^>]*>链接<\/a>/);
  assert.match(html, /<img class="md-img" src="https:\/\/example\.com\/x\.png" alt="图注"/);
  assert.doesNotMatch(html, /!\[图注\]/);
});
check("markdown 嵌套列表/任务列表/ol start", () => {
  const html = md("- 甲\n  - 乙\n    - 丙\n- 丁\n\n- [ ] 待办\n- [x] 已办\n\n3. 三\n4. 四");
  assert.match(html, /<ul class="md-list"><li>甲<ul class="md-list"><li>乙<ul class="md-list"><li>丙<\/li><\/ul><\/li><\/ul><\/li><li>丁<\/li><\/ul>/);
  assert.match(html, /<input type="checkbox" class="md-task-checkbox" disabled \/> 待办/);
  assert.match(html, /<input type="checkbox" class="md-task-checkbox" disabled checked \/> 已办/);
  assert.match(html, /<ol class="md-list" start="3"><li>三<\/li><li>四<\/li><\/ol>/);
});
check("markdown 引用嵌套列表", () => {
  const html = md("> 引用\n> - 项一\n> - 项二");
  assert.match(html, /<blockquote class="md-quote">/);
  assert.match(html, /<li>项一<\/li>/);
});
check("markdown 对齐表格：首尾管道可选、转义管道、对齐生效", () => {
  const html = md("名称 | 值 | 备注\n:--- | ---: | :---:\na\\|b | 1 | 中\nc | 2 | 右");
  assert.match(html, /<th style="text-align:left">名称<\/th>/);
  assert.match(html, /<th style="text-align:right">值<\/th>/);
  assert.match(html, /<th style="text-align:center">备注<\/th>/);
  assert.match(html, /<td style="text-align:left">a\|b<\/td>/);
  const html2 = md("| 甲 | 乙 |\n|---|---|\n| 1 | 2 |");
  assert.match(html2, /<td>1<\/td><td>2<\/td>/);
});
check("markdown 围栏：~~~、嵌套长围栏、信息串首词、未闭合兜底", () => {
  assert.match(md("~~~js extra\nconst a=1;\n~~~"), /md-code-lang">js</);
  const nested = md("````md\n```js\ncode\n```\n````\n\n尾");
  assert.match(nested, /md-code-lang">md</);
  assert.match(nested, /```js\ncode\n```/);
  assert.match(nested, /<p class="md-p">尾<\/p>/);
  const unclosed = md("前\n\n```python\nprint(1)\nprint(2)");
  assert.match(unclosed, /md-code-lang">python</);
  assert.match(unclosed, /print\(1\)\nprint\(2\)/);
  // 无换行帧：开启行后直接文末
  assert.match(md("```js"), /md-code-block/);
  // 闭合长度不足不闭合
  const short = md("````\ncode\n```\nstill code\n````");
  assert.match(short, /still code/);
  assert.doesNotMatch(short, /class="md-p"/);
});
check("markdown 长代码块不截断", () => {
  const long = Array.from({ length: 500 }, (_, i) => `line${i}`).join("\n");
  const html = md("```text\n" + long + "\n```");
  assert.match(html, /line0/);
  assert.match(html, /line499/);
  assert.ok(html.length > long.length);
});
check("humanizeToolBlocks：闭合/未闭合/同行 JSON 都人话化且剥气泡标记", () => {
  const label = mdOpts.toolLabel;
  assert.equal(
    humanizeToolBlocks('```fleet-phone\n{"intent":"打开微信"}\n```', label),
    "[操控手机：打开微信]"
  );
  assert.equal(
    humanizeToolBlocks('```fleet-phone {"intent":"点发送"}', label),
    "[操控手机：点发送]"
  );
  assert.equal(
    humanizeToolBlocks("一\n[[气泡]]\n二", label),
    "一\n\n二"
  );
  assert.match(md("正文\n[[气泡]]\n第二段"), /正文/);
  assert.doesNotMatch(md("正文\n[[气泡]]\n第二段"), /\[\[气泡\]\]/);
});

check("语音输入：iOS 走原生双权限+用途说明齐全+拒绝引导设置", () => {
  const plist = readFileSync(new URL("../src-tauri/Info.ios.plist", import.meta.url), "utf8");
  assert.match(plist, /NSMicrophoneUsageDescription/);
  assert.match(plist, /NSSpeechRecognitionUsageDescription/);
  const swift = readFileSync(
    new URL("../src-tauri/plugins/account-session/ios/Sources/AccountSessionPlugin.swift", import.meta.url),
    "utf8"
  );
  assert.match(swift, /SFSpeechRecognizer\.requestAuthorization/);
  assert.match(swift, /requestRecordPermission/);
  assert.match(swift, /openSettingsURLString/);
  const main = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
  assert.match(main, /snapshot\?\.platform === "ios"[\s\S]{0,120}startNativeVoiceInput/);
  assert.match(main, /"start_voice_input"/);
  assert.match(main, /"open_app_settings"/);
});

check("群聊派活并行发送：移动端网页成员每人一个许可，不独占信号量", () => {
  const rust = readFileSync(
    new URL("../src-tauri/src/session_manager/group_execution.rs", import.meta.url),
    "utf8"
  );
  // 独占全部许可 = 串行派活，回归禁止
  assert.doesNotMatch(rust, /acquire_many_owned/);
  const mobile = rust.slice(rust.indexOf("execute_mobile_webview_member_turn("));
  assert.match(rust, /group_worker_semaphore\)\s*\n\s*\.acquire_owned\(\)/);
  assert.ok(mobile.length > 0);
});

console.log(`\n${passed} passed`);
