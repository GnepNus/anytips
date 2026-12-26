import type { FieldInput, ItemDetail, ItemInput, ItemSummary, ItemType } from "./contracts";

export interface FieldTemplate {
  label: string;
  secret: boolean;
  placeholder: string;
  multiline?: boolean;
}

export interface ItemTemplate {
  type: ItemType;
  label: string;
  shortLabel: string;
  description: string;
  fields: FieldTemplate[];
}

export const ITEM_TEMPLATES: Record<ItemType, ItemTemplate> = {
  note: {
    type: "note",
    label: "通用记录",
    shortLabel: "记录",
    description: "随手记下注意事项、配置或临时信息",
    fields: [],
  },
  host: {
    type: "host",
    label: "主机信息",
    shortLabel: "主机",
    description: "保存服务器、开发机与内网设备信息",
    fields: [
      { label: "主机名", secret: false, placeholder: "例如 prod-web-01" },
      { label: "IP 地址", secret: false, placeholder: "例如 192.168.1.20" },
      { label: "端口", secret: false, placeholder: "例如 22 / 3389" },
      { label: "登录账号", secret: false, placeholder: "用户名或域账号" },
      { label: "密码", secret: true, placeholder: "留空可稍后填写" },
      { label: "密钥口令 / Token", secret: true, placeholder: "可选加密凭据" },
    ],
  },
  url: {
    type: "url",
    label: "网址",
    shortLabel: "网址",
    description: "保存后台地址、文档或常用服务入口",
    fields: [
      { label: "网址", secret: false, placeholder: "https://example.com" },
      { label: "登录账号", secret: false, placeholder: "用户名或邮箱" },
      { label: "密码", secret: true, placeholder: "留空可稍后填写" },
      { label: "环境说明", secret: false, placeholder: "例如 生产环境 / 仅内网访问" },
    ],
  },
};

export const TEMPLATE_LIST: ItemTemplate[] = [
  ITEM_TEMPLATES.note,
  ITEM_TEMPLATES.host,
  ITEM_TEMPLATES.url,
];

export function emptyDraft(type: ItemType): ItemInput {
  return {
    itemType: type,
    title: "",
    body: "",
    tags: [],
    pinned: false,
    fields: ITEM_TEMPLATES[type].fields.map((field) => ({
      label: field.label,
      value: "",
      secret: field.secret,
    })),
  };
}

export function detailToInput(item: ItemDetail): ItemInput {
  return {
    itemType: item.itemType,
    title: item.title,
    body: item.body,
    tags: [...item.tags],
    pinned: item.pinned,
    fields: item.fields.map((field) => ({
      id: field.id,
      label: field.label,
      value: field.secret ? undefined : (field.value ?? ""),
      secret: field.secret,
    })),
  };
}

export function parseTags(value: string): string[] {
  return [
    ...new Set(
      value
        .split(/[\s,，;；]+/)
        .map((tag) => tag.trim())
        .filter(Boolean),
    ),
  ];
}

export function formatTags(tags: string[]): string {
  return tags.join(" ");
}

export function primaryValue(item: Pick<ItemDetail, "itemType" | "fields">): {
  label: string;
  value: string;
} | null {
  const candidates = item.fields.filter(
    (field) => !field.secret && field.value && field.value.trim().length > 0,
  );
  const priorities: Record<ItemType, RegExp[]> = {
    url: [/^(网址|url|地址|链接)$/i, /账号/, /说明/],
    host: [/^(ip|ip\s*地址|地址)$/i, /主机名/, /域名/, /端口/, /账号/],
    note: [/.*/],
  };
  for (const pattern of priorities[item.itemType]) {
    const match = candidates.find((field) => pattern.test(field.label.trim()));
    if (match?.value) return { label: match.label, value: match.value.trim() };
  }
  const first = candidates[0];
  return first?.value ? { label: first.label, value: first.value.trim() } : null;
}

export function summaryPrimaryValue(summary: ItemSummary, detail?: ItemDetail): string | null {
  if (detail?.id === summary.id) return primaryValue(detail)?.value ?? null;
  if (summary.itemType === "url") {
    return summary.preview.startsWith("http") ? summary.preview : null;
  }
  if (summary.itemType === "host") {
    return summary.preview.match(/\b(?:\d{1,3}\.){3}\d{1,3}\b/)?.[0] ?? null;
  }
  return summary.preview || null;
}

export function typeLabel(type: ItemType): string {
  return ITEM_TEMPLATES[type].shortLabel;
}

export function relativeTime(timestamp: number): string {
  const delta = Date.now() - timestamp;
  if (delta < 60_000) return "刚刚";
  if (delta < 3_600_000) return `${Math.floor(delta / 60_000)} 分钟前`;
  if (delta < 86_400_000) return `${Math.floor(delta / 3_600_000)} 小时前`;
  if (delta < 7 * 86_400_000) return `${Math.floor(delta / 86_400_000)} 天前`;
  return new Intl.DateTimeFormat("zh-CN", {
    year: "numeric",
    month: "short",
    day: "numeric",
  }).format(timestamp);
}

export function maskSecret(value: string): string {
  if (!value) return "••••••••";
  return "•".repeat(Math.min(Math.max(value.length, 8), 16));
}

export function stripEmptyNewSecrets(fields: FieldInput[]): FieldInput[] {
  return fields
    .map((field) => ({ ...field, label: field.label.trim() }))
    .filter(
      (field) =>
        field.label.length > 0 &&
        (!field.secret || Boolean(field.id) || Boolean(field.value?.trim())),
    );
}

export function normalizeInput(input: ItemInput): ItemInput {
  return {
    ...input,
    title: input.title.trim(),
    tags: [
      ...new Set(
        input.tags
          .map((tag) => tag.trim())
          .filter(Boolean),
      ),
    ],
    fields: stripEmptyNewSecrets(input.fields),
  };
}

