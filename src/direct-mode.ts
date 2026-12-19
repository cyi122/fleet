// 纯逻辑：协议/网页模式判定、群控制面板首次展开、通知查看目标匹配。
// 抽出来是为了能在无前端测试框架时用 node 直接跑逻辑测试
// （scripts/test-frontend-logic.mjs），main.ts 与后端
// SessionManager::uses_native_direct_stage 必须保持同口径。

export type DirectModePref = "web" | "proto";

export interface DirectModeAccountLike {
  providerId: string;
  authState?: string;
  lightweightChat?: boolean;
  // 用户对该成员显式选过的模式（后端持久化，重启不丢）。
  // null/undefined = 从未显式选过，走旧默认（lightweightChat || phoneReady）。
  directModePref?: DirectModePref | null;
}

/**
 * 是否用原生协议单聊舞台。
 * 用户显式选择优先于 phoneReady 强制原生：选了网页就走网页，
 * 选了协议就走协议；没选过才用旧默认。
 */
export function resolveUsesNativeDirectStage(
  acc: DirectModeAccountLike | undefined,
  phoneReady: boolean,
  isMobile: boolean
): boolean {
  if (!acc) return false;
  if (acc.providerId === "cue" || acc.providerId === "xiaodou") return true;
  if (acc.providerId === "dot") {
    // Dot 移动端没有网页模式可选，始终原生。
    if (isMobile) return true;
    if (acc.directModePref === "web") return false;
    if (acc.directModePref === "proto") return true;
    return Boolean(acc.lightweightChat);
  }
  if (acc.providerId !== "hark" && acc.providerId !== "muse") return false;
  if (acc.authState !== "authenticated") return false;
  if (acc.directModePref === "web") return false;
  if (acc.directModePref === "proto") return true;
  return Boolean(acc.lightweightChat) || phoneReady;
}

/**
 * 该成员是否支持协议/网页双模式切换（原生页 seg、移动端网页层
 * 「⚡ 协议」按钮共用口径）：双模式成员才有切换控件，纯原生
 * （cue/xiaodou）与普通网页成员没有；Dot 移动端无网页模式。
 */
export function canToggleDirectWebMode(
  acc: DirectModeAccountLike | undefined,
  isMobile: boolean
): boolean {
  if (!acc) return false;
  if (acc.providerId === "dot") return !isMobile;
  return acc.providerId === "muse" || acc.providerId === "hark";
}

/**
 * 原生页协议/网页 seg 当前应高亮哪一侧：按用户真实选择渲染。
 * 切到网页后原生页还留在网页层底下，返回时 seg 必须显示「网页」
 * 为当前态、「⚡ 协议」可点回，不能写死协议高亮（否则无路可回）。
 */
export function resolveDirectModeSegActive(
  acc: DirectModeAccountLike | undefined,
  phoneReady: boolean,
  isMobile: boolean
): DirectModePref {
  return resolveUsesNativeDirectStage(acc, phoneReady, isMobile)
    ? "proto"
    : "web";
}

/**
 * 群控制面板进入某群时的初始展开状态：
 * 只在首次建群（justCreatedGroupId 命中）时弹出，
 * 之后每次进入默认收起，直到用户手动打开。
 */
export function groupControlsOpenOnEnter(
  groupId: string,
  justCreatedGroupId: string | null
): boolean {
  return Boolean(groupId) && justCreatedGroupId === groupId;
}

// 前端上报给后端的「正在查看」目标，格式与后端
// SessionManager::frontend_viewing_matches 约定一致。
export type ViewingTarget = string; // "direct:{providerId}:{uuid}" | "group:{groupId}"

export function directViewingTarget(providerId: string, uuid: string): ViewingTarget {
  return `direct:${providerId}:${uuid}`;
}

export function groupViewingTarget(groupId: string): ViewingTarget {
  return `group:${groupId}`;
}

export interface NotificationTargetLike {
  kind: string;
  providerId?: string | null;
  accountUuid?: string | null;
  groupId?: string | null;
}

/** 通知是否正好来自用户正在查看的那个对话（是则不弹横幅/不响铃）。 */
export function isViewingNotificationTarget(
  viewing: ViewingTarget | null,
  payload: NotificationTargetLike
): boolean {
  if (!viewing) return false;
  if (payload.kind === "direct" && payload.providerId && payload.accountUuid) {
    return viewing === directViewingTarget(payload.providerId, payload.accountUuid);
  }
  if (payload.kind === "group" && payload.groupId) {
    return viewing === groupViewingTarget(payload.groupId);
  }
  return false;
}
