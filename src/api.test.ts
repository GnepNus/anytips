import { beforeEach, describe, expect, it } from "vitest";
import { mockSearchForTests, resetMockForTests, seedMockForTests } from "./api";

describe("browser mock search behavior", () => {
  beforeEach(() => resetMockForTests());

  it("matches Chinese substrings, URLs and slight Latin spelling errors", () => {
    seedMockForTests([
      {
        itemType: "host",
        title: "生产 Web 主机",
        body: "重启前先通知值班同事",
        tags: ["内网", "生产"],
        pinned: true,
        fields: [
          { label: "主机名", value: "prod-web-01", secret: false },
          { label: "IP 地址", value: "192.168.10.24", secret: false },
        ],
      },
      {
        itemType: "url",
        title: "管理后台",
        body: "仅公司 VPN 可访问",
        tags: ["后台"],
        pinned: false,
        fields: [{ label: "网址", value: "https://admin.example.test/login", secret: false }],
      },
    ]);

    expect(mockSearchForTests("值班")).toHaveLength(1);
    expect(mockSearchForTests("192.168.10")).toHaveLength(1);
    expect(mockSearchForTests("admin.example")).toHaveLength(1);
    expect(mockSearchForTests("prod-web-0")).toHaveLength(1);
    expect(mockSearchForTests("prod-webb-01")).toHaveLength(1);
    expect(mockSearchForTests("完全不存在的词")).toHaveLength(0);
  });

  it("search matches secret values without placing them in result previews", () => {
    const created = seedMockForTests([
      {
        itemType: "url",
        title: "测试服务",
        body: "登录说明",
        tags: [],
        pinned: false,
        fields: [
          { label: "网址", value: "https://service.test", secret: false },
          { label: "密码", value: "VeryUniqueSecret-4821", secret: true },
        ],
      },
    ])[0];

    const hits = mockSearchForTests("VeryUniqueSecret-4821");
    expect(hits).toHaveLength(1);
    expect(hits[0].secretMatched).toBe(true);
    expect(JSON.stringify(hits)).not.toContain("VeryUniqueSecret-4821");
    expect(created.fields.find((field) => field.secret)?.value).toBeNull();
  });
});

