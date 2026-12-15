import type { ManagerSnapshot } from "../types";

export interface DesktopExtensionHost {
  rerender(): void;
  syncOverlay(): void;
}

export interface DesktopExtensionContext {
  snapshot: ManagerSnapshot;
  activeTab: string;
  searchQuery: string;
  setActiveTab(tab: string): void;
  rerender(): void;
  syncOverlay(): void;
  closeHostModal(): Promise<void>;
  t(text: string, ...args: Array<string | number>): string;
  tHtml(text: string, ...args: Array<string | number>): string;
  escapeHtml(value: string): string;
  modalOverlayClass(): string;
  showToast(message: string): void;
}

export interface DesktopExtensionRailItem {
  html: string;
  hasAlert?: boolean;
}

export interface DesktopExtensionTab {
  id: string;
  label(ctx: DesktopExtensionContext): string;
  railLabel?(ctx: DesktopExtensionContext): string;
  railIconSvg?: string;
  railAriaLabel?(ctx: DesktopExtensionContext): string;
  renderRailItems?(ctx: DesktopExtensionContext): DesktopExtensionRailItem[];
  searchPlaceholder(ctx: DesktopExtensionContext): string;
  plusTitle(ctx: DesktopExtensionContext): string;
  hidesNativeWebview?: boolean;
  onSelect?(ctx: DesktopExtensionContext): void;
  renderList(ctx: DesktopExtensionContext): string;
  renderStage(ctx: DesktopExtensionContext): string;
  onPlusClick(ctx: DesktopExtensionContext): void;
}

export interface DesktopExtensionCommandItem {
  label: string;
  tag: string;
  action: string;
  payload?: string;
}

export interface DesktopExtension {
  id: string;
  preservedInputIds?: string[];
  desktopTabs?: DesktopExtensionTab[];
  init?(host: DesktopExtensionHost): void;
  isModalOpen?(): boolean;
  closeModal?(): boolean;
  renderModal?(ctx: DesktopExtensionContext): string;
  renderSettingsSection?(ctx: DesktopExtensionContext): string;
  bindEvents?(ctx: DesktopExtensionContext): void;
  commandPaletteItems?(
    ctx: DesktopExtensionContext,
    query: string
  ): DesktopExtensionCommandItem[];
  handleCommandAction?(
    action: string,
    payload: string,
    ctx: DesktopExtensionContext
  ): boolean | Promise<boolean>;
}

// 舰队版不加载任何私有扩展（原作者 Pro overlay 的内置额度/会员功能
// 靠这里注入）。保留类型与查询接口，扩展列表恒为空。
const loadedExtensions: DesktopExtension[] = [];

export function getDesktopExtensions(): readonly DesktopExtension[] {
  return loadedExtensions;
}

export function getDesktopExtensionTabs(): DesktopExtensionTab[] {
  const tabs: DesktopExtensionTab[] = [];
  for (const ext of loadedExtensions) {
    if (ext.desktopTabs?.length) {
      tabs.push(...ext.desktopTabs);
    }
  }
  return tabs;
}

export function findDesktopExtensionTab(id: string): DesktopExtensionTab | undefined {
  for (const ext of loadedExtensions) {
    const found = ext.desktopTabs?.find((tab) => tab.id === id);
    if (found) return found;
  }
  return undefined;
}

export function hasActiveExtensionModal(): boolean {
  return loadedExtensions.some((ext) => Boolean(ext.isModalOpen?.()));
}

export function closeActiveExtensionModal(): boolean {
  let closed = false;
  for (const ext of loadedExtensions) {
    if (ext.closeModal?.()) {
      closed = true;
    }
  }
  return closed;
}

export function collectExtensionPreservedInputIds(): string[] {
  const ids: string[] = [];
  for (const ext of loadedExtensions) {
    if (ext.preservedInputIds?.length) {
      ids.push(...ext.preservedInputIds);
    }
  }
  return ids;
}
