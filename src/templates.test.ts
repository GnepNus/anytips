import { describe, expect, it } from "vitest";
import {
  detailToInput,
  emptyDraft,
  maskSecret,
  normalizeInput,
  parseTags,
  primaryValue,
} from "./templates";
import type { ItemDetail } from "./contracts";

function detail(overrides: Partial<ItemDetail> = {}): ItemDetail {
  return {
    id: "item-1",
    itemType: "host",
    title: "生产 Web",
    body: "",
    tags: ["生产"],
    pinned: false,
    fields: [
      { id: "f1", label: "主机名", value: "prod-web-01", secret: false, hasValue: true },
      { id: "f2", label: "IP 地址", value: "10.0.0.18", secret: false, hasValue: true },
      { id: "f3", label: "密码", value: null, secret: true, hasValue: true },
    ],
    conflictCount: 0,
    version: 2,
    createdAt: 1,
    updatedAt: 2,
    ...overrides,
  };
}

describe("templates and helpers", () => {
  it("prefills host template with a secret credential field", () => {
    const draft = emptyDraft("host");
    expect(draft.fields.some((field) => field.label === "IP 地址" && !field.secret)).toBe(true);
    expect(draft.fields.find((field) => field.label === "密码")?.secret).toBe(true);
  });

  it("splits tags on spaces (and tolerates pasted commas or semicolons)", () => {
    expect(parseTags("内网 生产\t运维　备机")).toEqual(["内网", "生产", "运维", "备机"]);
    expect(parseTags("内网，生产, 运维；生产\n内网")).toEqual(["内网", "生产", "运维"]);
  });

  it("prefers an IP address as the primary host copy value", () => {
    expect(primaryValue(detail())).toEqual({ label: "IP 地址", value: "10.0.0.18" });
  });

  it("maps existing secrets to omitted input values instead of exposing them", () => {
    const input = detailToInput(detail());
    expect(input.fields.find((field) => field.label === "密码")).toMatchObject({
      id: "f3",
      secret: true,
      value: undefined,
    });
  });

  it("drops empty new secret rows but keeps existing secrets for update", () => {
    const input = normalizeInput({
      itemType: "url",
      title: " 后台 ",
      body: "",
      tags: [" 内网 ", "内网", ""],
      pinned: false,
      fields: [
        { label: "网址", value: "https://example.test", secret: false },
        { label: "新密码", value: "", secret: true },
        { id: "existing", label: "旧密码", value: "", secret: true },
      ],
    });
    expect(input.title).toBe("后台");
    expect(input.tags).toEqual(["内网"]);
    expect(input.fields.map((field) => field.label)).toEqual(["网址", "旧密码"]);
  });

  it("never renders a short secret literally", () => {
    expect(maskSecret("x")).toBe("••••••••");
    expect(maskSecret("a-very-long-secret-value")).not.toContain("secret");
  });
});

