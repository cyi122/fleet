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
import { mayRestoreInputFocus } from "../src/focus-gate.ts";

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

check("iOS 键盘收起+没点输入框 -> 不恢复焦点（成员回复不弹键盘）", () => {
  assert.equal(mayRestoreInputFocus({ platform: "ios", keyboardOpen: false, msSinceInputTap: null }), false);
  assert.equal(mayRestoreInputFocus({ platform: "ios", keyboardOpen: false, msSinceInputTap: 3000 }), false);
});
check("iOS 键盘开着 -> 恢复焦点（输入中不丢）", () => {
  assert.equal(mayRestoreInputFocus({ platform: "ios", keyboardOpen: true, msSinceInputTap: null }), true);
});
check("iOS 刚亲手点输入框 -> 恢复焦点（重建丢焦点瞬间）", () => {
  assert.equal(mayRestoreInputFocus({ platform: "ios", keyboardOpen: false, msSinceInputTap: 100 }), true);
});
check("非 iOS 保持原行为", () => {
  assert.equal(mayRestoreInputFocus({ platform: "macos", keyboardOpen: false, msSinceInputTap: null }), true);
});

console.log(`\n${passed} passed`);
