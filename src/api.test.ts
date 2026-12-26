import { beforeEach, describe, expect, it } from "vitest";
import {
  mockSearchForTests,
  resetMockForTests,
  seedMockForTests,
  shortcutGet,
  shortcutSet,
  syncJoinOffer,
  syncUpdatePeerAddress,
  vaultStatus,
} from "./api";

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

describe("browser mock shortcuts and peer reconnect commands", () => {
  beforeEach(() => resetMockForTests());

  it("stores canonical shortcut settings and rejects invalid combinations", async () => {
    expect(await shortcutGet()).toEqual({
      quickSearch: "Ctrl+Alt+Space",
      quickCapture: "Ctrl+Alt+N",
      quickSearchActive: true,
      quickCaptureActive: true,
    });

    const saved = await shortcutSet("Ctrl+Shift+KeyK", "Alt+F5");
    expect(saved.quickSearch).toBe("Ctrl+Shift+K");
    expect(saved.quickCapture).toBe("Alt+F5");
    expect((await shortcutGet()).quickCapture).toBe("Alt+F5");

    await expect(shortcutSet("KeyK", "Alt+F5")).rejects.toThrow(/修饰键/);
    await expect(shortcutSet("Ctrl+Swap", "Alt+F5")).rejects.toThrow(/无法识别/);
    await expect(shortcutSet("Ctrl+Shift+K", "Ctrl+Shift+K")).rejects.toThrow(/相同/);
    expect((await shortcutGet()).quickSearch).toBe("Ctrl+Shift+K");
  });

  it("explains that LAN peer reconnection needs the desktop app", async () => {
    seedMockForTests([]);
    await expect(syncUpdatePeerAddress("device-1", "192.168.1.30:41234")).rejects.toThrow(
      /浏览器预览不支持/,
    );
  });
});

describe("browser mock join and merge", () => {
  beforeEach(() => resetMockForTests());

  it("simulates a merge join that locks the preview on the host vault", async () => {
    seedMockForTests([
      {
        itemType: "note",
        title: "本机记录",
        body: "会被合并到对方保险库",
        tags: [],
        pinned: false,
        fields: [],
      },
    ]);

    await expect(syncJoinOffer("192.168.1.20:48765", "ABCD")).rejects.toThrow(
      /配对码应为 8 位字母数字/,
    );
    await expect(syncJoinOffer("bad address", "ABCD2345")).rejects.toThrow(/地址格式应为 IP:端口/);

    const offer = await syncJoinOffer("192.168.1.20:48765", "ABCD2345");
    expect(offer.role).toBe("join");
    expect(offer.code).toBe("ABCD2345");

    const after = await vaultStatus();
    expect(after.initialized).toBe(true);
    expect(after.unlocked).toBe(false);
    expect(after.vaultId).not.toBe("mock-vault");
    // A locked vault must be unlocked before it can merge again.
    await expect(syncJoinOffer("192.168.1.20:48765", "ABCD2345")).rejects.toThrow(
      /请先解锁本机保险库/,
    );
  });

  it("keeps refusing pairing for a device without a vault", async () => {
    await expect(syncJoinOffer("192.168.1.20:48765", "ABCD2345")).rejects.toThrow(
      /浏览器预览不支持/,
    );
  });
});

