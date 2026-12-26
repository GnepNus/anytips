import { invoke } from "@tauri-apps/api/core";
import type {
  ConflictInfo,
  CopyResult,
  FieldInput,
  ItemDetail,
  ItemInput,
  ItemSummary,
  ItemType,
  PairingOffer,
  SearchHit,
  ShortcutStatus,
  SyncReport,
  SyncStatus,
  VaultStatus,
} from "./contracts";
import { DEFAULT_SHORTCUTS } from "./shortcuts";

type TauriWindow = Window & {
  __TAURI_INTERNALS__?: unknown;
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as TauriWindow).__TAURI_INTERNALS__);
}

function toMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  return "操作失败，请稍后重试";
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) return mockInvoke<T>(command, args);

  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new Error(toMessage(error));
  }
}

export function vaultStatus(): Promise<VaultStatus> {
  return call("vault_status");
}

export function vaultInit(masterPassword: string, deviceName: string): Promise<VaultStatus> {
  return call("vault_init", { masterPassword, deviceName });
}

export function vaultUnlock(masterPassword: string): Promise<VaultStatus> {
  return call("vault_unlock", { masterPassword });
}

export function vaultLock(): Promise<VaultStatus> {
  return call("vault_lock");
}

export function vaultChangePassword(
  currentPassword: string,
  newPassword: string,
): Promise<VaultStatus> {
  return call("vault_change_password", { currentPassword, newPassword });
}

export function compactAndRotate(currentPassword: string): Promise<VaultStatus> {
  return call("compact_and_rotate", { currentPassword });
}

export function vaultReset(currentPassword: string): Promise<VaultStatus> {
  return call("vault_reset", { currentPassword });
}

export function listItems(): Promise<ItemSummary[]> {
  return call("list_items");
}

export function searchItems(query: string, itemType?: ItemType | null): Promise<SearchHit[]> {
  return call("search_items", { query, itemType: itemType ?? null });
}

export function getItem(id: string): Promise<ItemDetail> {
  return call("get_item", { id });
}

export function createItem(input: ItemInput): Promise<ItemDetail> {
  return call("create_item", { input });
}

export function updateItem(id: string, input: ItemInput): Promise<ItemDetail> {
  return call("update_item", { id, input });
}

export function deleteItem(id: string): Promise<void> {
  return call("delete_item", { id });
}

export function revealSecret(itemId: string, fieldId: string): Promise<string> {
  return call("reveal_secret", { itemId, fieldId });
}

export function copyText(text: string, secret = false): Promise<CopyResult> {
  return call("copy_text", { text, secret });
}

export function listConflicts(): Promise<ConflictInfo[]> {
  return call("list_conflicts");
}

export function resolveConflict(
  itemId: string,
  fieldId: string,
  valueIndex: number,
): Promise<void> {
  return call("resolve_conflict", { itemId, fieldId, valueIndex });
}

export function syncStatus(): Promise<SyncStatus> {
  return call("sync_status");
}

export function syncPairOffer(): Promise<PairingOffer> {
  return call("sync_pair_offer");
}

export function syncJoinOffer(address: string, code: string): Promise<PairingOffer> {
  return call("sync_join_offer", { address, code });
}

export function syncNow(): Promise<SyncReport[]> {
  return call("sync_now");
}

export function syncRevokePeer(deviceId: string): Promise<void> {
  return call("sync_revoke_peer", { deviceId });
}

export function syncUpdatePeerAddress(deviceId: string, address: string): Promise<SyncReport> {
  return call("sync_update_peer_address", { deviceId, address });
}

export function shortcutGet(): Promise<ShortcutStatus> {
  return call("shortcut_get");
}

export function shortcutSet(quickSearch: string, quickCapture: string): Promise<ShortcutStatus> {
  return call("shortcut_set", { quickSearch, quickCapture });
}

interface MockField {
  id: string;
  label: string;
  value: string;
  secret: boolean;
}

interface MockItem {
  id: string;
  itemType: ItemType;
  title: string;
  body: string;
  tags: string[];
  pinned: boolean;
  fields: MockField[];
  createdAt: number;
  updatedAt: number;
  version: number;
}

interface MockState {
  initialized: boolean;
  unlocked: boolean;
  masterPassword: string;
  deviceId: string;
  deviceName: string;
  vaultId: string | null;
  epoch: number;
  items: Map<string, MockItem>;
  quickSearchShortcut: string;
  quickCaptureShortcut: string;
}

const mock: MockState = {
  initialized: false,
  unlocked: false,
  masterPassword: "",
  deviceId: "mock-device-local",
  deviceName: "浏览器预览",
  vaultId: null,
  epoch: 0,
  items: new Map(),
  quickSearchShortcut: DEFAULT_SHORTCUTS.quickSearch,
  quickCaptureShortcut: DEFAULT_SHORTCUTS.quickCapture,
};

function normalizeMockAccelerator(input: string): string {
  const tokens = input
    .split("+")
    .map((token) => token.trim())
    .filter(Boolean);
  if (tokens.length < 2) {
    throw new Error(`快捷键 ${input.trim() || "(空)"} 至少需要一个修饰键（Ctrl、Alt、Shift 或 Win）`);
  }
  const mods = new Set<string>();
  const key = tokens[tokens.length - 1];
  for (const token of tokens.slice(0, -1)) {
    const lower = token.toLowerCase();
    if (lower === "ctrl" || lower === "control") mods.add("Ctrl");
    else if (lower === "alt" || lower === "option") mods.add("Alt");
    else if (lower === "shift") mods.add("Shift");
    else if (["super", "win", "meta", "cmd", "command"].includes(lower)) mods.add("Super");
    else throw new Error(`无法识别的快捷键组合：${input.trim()}`);
  }
  if (mods.size === 0) {
    throw new Error(`快捷键 ${input.trim()} 至少需要一个修饰键（Ctrl、Alt、Shift 或 Win）`);
  }
  const lowerKey = key.toLowerCase();
  let label = key;
  if (/^key[a-z]$/i.test(key)) label = key.slice(3).toUpperCase();
  else if (/^digit[0-9]$/i.test(key)) label = key.slice(5);
  else if (key.length === 1) label = key.toUpperCase();
  else if (lowerKey === "space") label = "Space";
  else if (/^f\d{1,2}$/i.test(key)) label = key.toUpperCase();
  else throw new Error(`无法识别的快捷键组合：${input.trim()}`);
  const order = ["Ctrl", "Alt", "Shift", "Super"];
  return [...order.filter((mod) => mods.has(mod)), label].join("+");
}

function mockShortcutStatus(): ShortcutStatus {
  return {
    quickSearch: mock.quickSearchShortcut,
    quickCapture: mock.quickCaptureShortcut,
    quickSearchActive: true,
    quickCaptureActive: true,
  };
}

let mockSaveRevision = Date.now();

function mockStatus(): VaultStatus {
  return {
    initialized: mock.initialized,
    unlocked: mock.unlocked,
    vaultId: mock.vaultId,
    deviceId: mock.deviceId,
    deviceName: mock.deviceName,
    epoch: mock.epoch,
    itemCount: mock.items.size,
  };
}

function requireUnlocked() {
  if (!mock.unlocked) throw new Error("保险库已锁定，请先解锁");
}

function summarize(item: MockItem, conflictCount = 0): ItemSummary {
  const firstText =
    item.body.trim().replace(/\s+/g, " ") ||
    item.fields.find((field) => !field.secret && field.value.trim())?.value ||
    (item.fields.some((field) => field.secret) ? "包含已加密凭据" : "暂无补充内容");
  return {
    id: item.id,
    itemType: item.itemType,
    title: item.title,
    preview: firstText.slice(0, 100),
    tags: item.tags,
    pinned: item.pinned,
    conflictCount,
    secretCount: item.fields.filter((field) => field.secret).length,
    createdAt: item.createdAt,
    updatedAt: item.updatedAt,
  };
}

function detail(item: MockItem): ItemDetail {
  return {
    id: item.id,
    itemType: item.itemType,
    title: item.title,
    body: item.body,
    tags: item.tags,
    pinned: item.pinned,
    fields: item.fields.map((field) => ({
      id: field.id,
      label: field.label,
      value: field.secret ? null : field.value,
      secret: field.secret,
      hasValue: field.value.length > 0,
    })),
    conflictCount: 0,
    version: item.version,
    createdAt: item.createdAt,
    updatedAt: item.updatedAt,
  };
}

function normalize(value: string): string {
  return value.normalize("NFKC").toLocaleLowerCase();
}

function editDistance(left: string, right: string): number {
  const rows = left.length + 1;
  const cols = right.length + 1;
  const matrix = Array.from({ length: rows }, () => Array<number>(cols).fill(0));
  for (let row = 0; row < rows; row += 1) matrix[row][0] = row;
  for (let col = 0; col < cols; col += 1) matrix[0][col] = col;
  for (let row = 1; row < rows; row += 1) {
    for (let col = 1; col < cols; col += 1) {
      const cost = left[row - 1] === right[col - 1] ? 0 : 1;
      matrix[row][col] = Math.min(
        matrix[row - 1][col] + 1,
        matrix[row][col - 1] + 1,
        matrix[row - 1][col - 1] + cost,
      );
    }
  }
  return matrix[left.length][right.length];
}

function tokenMatches(candidate: string, token: string): boolean {
  const haystack = normalize(candidate);
  if (haystack.includes(token)) return true;
  if (token.length < 4 || /[\u3400-\u9fff]/.test(token)) return false;
  const limit = token.length >= 8 ? 2 : 1;
  if (Math.abs(haystack.length - token.length) <= limit && editDistance(haystack, token) <= limit) {
    return true;
  }
  return haystack
    .split(/[^a-z0-9]+/i)
    .filter(Boolean)
    .some((word) => {
      return Math.abs(word.length - token.length) <= limit && editDistance(word, token) <= limit;
    });
}

function mockSearch(rawQuery: string, itemType?: ItemType | null): SearchHit[] {
  requireUnlocked();
  const tokens = normalize(rawQuery).split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return [];

  const hits: SearchHit[] = [];
  for (const item of mock.items.values()) {
    if (itemType && item.itemType !== itemType) continue;
    const weighted: Array<{ label: string; text: string; weight: number; secret?: boolean }> = [
      { label: "标题", text: item.title, weight: 8 },
      { label: "标签", text: item.tags.join(" "), weight: 5 },
      ...item.fields.map((field) => ({
        label: field.label,
        text: field.value,
        weight: field.secret ? 3 : 4,
        secret: field.secret,
      })),
      { label: "正文", text: item.body, weight: 2 },
    ];
    let score = 0;
    let allMatch = true;
    let secretMatched = false;
    const matched = new Set<string>();
    for (const token of tokens) {
      let best = 0;
      for (const field of weighted) {
        if (tokenMatches(field.text, token)) {
          best = Math.max(best, field.weight);
          matched.add(field.secret ? "凭据" : field.label);
          secretMatched ||= Boolean(field.secret);
        }
      }
      if (best === 0) {
        allMatch = false;
        break;
      }
      score += best;
    }
    if (!allMatch) continue;
    hits.push({
      item: summarize(item),
      score: score + (item.pinned ? 1 : 0) + Math.min(item.updatedAt / 1e15, 0.9),
      matchedFields: [...matched],
      secretMatched,
    });
  }
  return hits.sort((left, right) => right.score - left.score);
}

function nextItems(input: ItemInput, existing?: MockItem): { item: MockItem; plainFields: MockField[] } {
  const now = Date.now();
  mockSaveRevision += 1;
  const previous = new Map((existing?.fields ?? []).map((field) => [field.id, field]));
  const plainFields = input.fields
    .filter((field) => field.label.trim())
    .map((field, index): MockField => {
      const old = field.id ? previous.get(field.id) : undefined;
      const id = field.id || `field-${mockSaveRevision}-${index}`;
      const value = field.value ?? old?.value ?? "";
      return { id, label: field.label.trim(), value, secret: Boolean(field.secret) };
    });
  const item: MockItem = {
    id: existing?.id ?? crypto.randomUUID(),
    itemType: input.itemType,
    title: input.title.trim() || "未命名记录",
    body: input.body,
    tags: [...new Set(input.tags.map((tag) => tag.trim()).filter(Boolean))],
    pinned: input.pinned,
    fields: plainFields,
    createdAt: existing?.createdAt ?? now,
    updatedAt: now,
    version: (existing?.version ?? 0) + 1,
  };
  return { item, plainFields };
}

async function mockCopy(text: string, secret: boolean): Promise<CopyResult> {
  if (!navigator.clipboard?.writeText) throw new Error("系统剪贴板当前不可用");
  await navigator.clipboard.writeText(text);
  if (!secret) return { copied: true, clearsAt: null };
  return { copied: true, clearsAt: Date.now() + 30_000 };
}

async function mockInvoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await (async (): Promise<unknown> => {
    switch (command) {
      case "vault_status":
        return mockStatus();
      case "vault_init": {
        const password = String(args.masterPassword ?? "");
        const deviceName = String(args.deviceName ?? "").trim() || "我的电脑";
        if (password.length < 10) throw new Error("主密码至少需要 10 个字符");
        if (mock.initialized) throw new Error("保险库已经初始化");
        mock.initialized = true;
        mock.unlocked = true;
        mock.masterPassword = password;
        mock.deviceName = deviceName;
        mock.vaultId = crypto.randomUUID();
        mock.epoch = 1;
        return mockStatus();
      }
      case "vault_unlock": {
        if (!mock.initialized) throw new Error("请先初始化保险库");
        if (String(args.masterPassword ?? "") !== mock.masterPassword) {
          throw new Error("主密码不正确");
        }
        mock.unlocked = true;
        return mockStatus();
      }
      case "vault_lock":
        mock.unlocked = false;
        return mockStatus();
      case "vault_change_password": {
        requireUnlocked();
        if (String(args.currentPassword ?? "") !== mock.masterPassword) {
          throw new Error("当前主密码不正确");
        }
        const next = String(args.newPassword ?? "");
        if (next.length < 10) throw new Error("新主密码至少需要 10 个字符");
        mock.masterPassword = next;
        mock.epoch += 1;
        return mockStatus();
      }
      case "compact_and_rotate": {
        requireUnlocked();
        if (String(args.currentPassword ?? "") !== mock.masterPassword) {
          throw new Error("当前主密码不正确");
        }
        mock.epoch += 1;
        return mockStatus();
      }
      case "vault_reset": {
        requireUnlocked();
        if (String(args.currentPassword ?? "") !== mock.masterPassword) {
          throw new Error("当前主密码不正确");
        }
        mock.initialized = false;
        mock.unlocked = false;
        mock.masterPassword = "";
        mock.vaultId = null;
        mock.epoch = 0;
        mock.items.clear();
        return mockStatus();
      }
      case "list_items":
        requireUnlocked();
        return [...mock.items.values()]
          .sort(
            (left, right) =>
              Number(right.pinned) - Number(left.pinned) || right.updatedAt - left.updatedAt,
          )
          .map((item) => summarize(item));
      case "search_items":
        return mockSearch(String(args.query ?? ""), args.itemType as ItemType | null | undefined);
      case "get_item": {
        requireUnlocked();
        const item = mock.items.get(String(args.id ?? ""));
        if (!item) throw new Error("记录不存在或已被删除");
        return detail(item);
      }
      case "create_item": {
        requireUnlocked();
        const { item } = nextItems(args.input as ItemInput);
        mock.items.set(item.id, item);
        return detail(item);
      }
      case "update_item": {
        requireUnlocked();
        const id = String(args.id ?? "");
        const existing = mock.items.get(id);
        if (!existing) throw new Error("记录不存在或已被删除");
        const { item } = nextItems(args.input as ItemInput, existing);
        mock.items.set(id, item);
        return detail(item);
      }
      case "delete_item":
        requireUnlocked();
        if (!mock.items.delete(String(args.id ?? ""))) throw new Error("记录不存在或已被删除");
        return null;
      case "reveal_secret": {
        requireUnlocked();
        const item = mock.items.get(String(args.itemId ?? ""));
        const field = item?.fields.find((candidate) => candidate.id === String(args.fieldId ?? ""));
        if (!field || !field.secret) throw new Error("凭据字段不存在");
        return field.value;
      }
      case "copy_text":
        return mockCopy(String(args.text ?? ""), Boolean(args.secret));
      case "list_conflicts":
        requireUnlocked();
        return [];
      case "resolve_conflict":
        requireUnlocked();
        return null;
      case "sync_status":
        requireUnlocked();
        return {
          running: true,
          discovering: true,
          listenAddress: "127.0.0.1:0",
          vaultEpoch: mock.epoch,
          peers: [],
          lastError: null,
        } satisfies SyncStatus;
      case "sync_pair_offer":
        requireUnlocked();
        {
          const alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
          const code = Array.from(
            { length: 8 },
            () => alphabet[Math.floor(Math.random() * alphabet.length)],
          ).join("");
          return {
            sessionId: crypto.randomUUID(),
            code,
            address: "127.0.0.1:0",
            expiresAt: Date.now() + 60_000,
            role: "host",
          } satisfies PairingOffer;
        }
      case "sync_join_offer": {
        const address = String(args.address ?? "").trim();
        const code = String(args.code ?? "").trim();
        if (!/^(\[[0-9a-fA-F:]+\]|[^:\s]+):\d{1,5}$/.test(address)) {
          throw new Error("地址格式应为 IP:端口，例如 192.168.1.20:48765");
        }
        if (!/^[2-9A-HJ-NP-Z]{8}$/i.test(code)) {
          throw new Error("配对码应为 8 位字母数字（不含 0、1、I、O）");
        }
        if (!mock.initialized) {
          throw new Error("浏览器预览不支持局域网配对，请在两个 AnyTips 桌面实例之间操作");
        }
        if (!mock.unlocked) throw new Error("请先解锁本机保险库，再加入另一台电脑");
        // The host merges this device's records and hands back its own vault,
        // so the preview ends up locked on the other machine's vault. Local
        // records stay visible once unlocked, as they were merged, and the
        // password is kept so the preview remains usable.
        mock.unlocked = false;
        mock.vaultId = crypto.randomUUID();
        return {
          sessionId: crypto.randomUUID(),
          code,
          address,
          expiresAt: Date.now() + 300_000,
          role: "join",
        } satisfies PairingOffer;
      }
      case "sync_now":
        requireUnlocked();
        return [] satisfies SyncReport[];
      case "sync_revoke_peer":
        requireUnlocked();
        return null;
      case "sync_update_peer_address":
        requireUnlocked();
        throw new Error("浏览器预览不支持连接局域网设备");
      case "shortcut_get":
        return mockShortcutStatus();
      case "shortcut_set": {
        const quickSearch = normalizeMockAccelerator(String(args.quickSearch ?? ""));
        const quickCapture = normalizeMockAccelerator(String(args.quickCapture ?? ""));
        if (quickSearch === quickCapture) {
          throw new Error("快速搜索和快速记录不能使用相同的快捷键");
        }
        mock.quickSearchShortcut = quickSearch;
        mock.quickCaptureShortcut = quickCapture;
        return mockShortcutStatus();
      }
      default:
        throw new Error(`未实现的命令：${command}`);
    }
  })();
  return result as T;
}

export function resetMockForTests() {
  mock.initialized = false;
  mock.unlocked = false;
  mock.masterPassword = "";
  mock.deviceName = "浏览器预览";
  mock.vaultId = null;
  mock.epoch = 0;
  mock.items.clear();
  mock.quickSearchShortcut = DEFAULT_SHORTCUTS.quickSearch;
  mock.quickCaptureShortcut = DEFAULT_SHORTCUTS.quickCapture;
}

export function seedMockForTests(items: ItemInput[]): ItemDetail[] {
  mock.initialized = true;
  mock.unlocked = true;
  mock.masterPassword = "anytips-demo-password";
  mock.deviceName = "测试设备";
  mock.vaultId = "mock-vault";
  mock.epoch = 1;
  return items.map((input) => {
    const { item } = nextItems(input);
    mock.items.set(item.id, item);
    return detail(item);
  });
}

export function mockSearchForTests(query: string, itemType?: ItemType | null) {
  return mockSearch(query, itemType);
}

export function mockItemFieldIds(): Record<string, string[]> {
  const result: Record<string, string[]> = {};
  for (const item of mock.items.values()) {
    result[item.id] = item.fields.map((field) => field.id);
  }
  return result;
}

export type { FieldInput };
