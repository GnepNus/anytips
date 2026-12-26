import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemDetail, ItemSummary, SearchHit, VaultStatus } from "../contracts";

const apiMocks = vi.hoisted(() => ({
  copyText: vi.fn(),
  createItem: vi.fn(),
  getItem: vi.fn(),
  listItems: vi.fn(),
  revealSecret: vi.fn(),
  searchItems: vi.fn(),
  vaultLock: vi.fn(),
}));

vi.mock("../api", () => apiMocks);

import { QuickPalette } from "./QuickPalette";

const status: VaultStatus = {
  initialized: true,
  unlocked: true,
  vaultId: "vault-1",
  deviceId: "device-1",
  deviceName: "工作电脑",
  epoch: 1,
  itemCount: 1,
};

const summary: ItemSummary = {
  id: "item-1",
  itemType: "url",
  title: "内部后台",
  preview: "https://admin.example.test",
  tags: ["内网"],
  pinned: false,
  conflictCount: 0,
  secretCount: 1,
  createdAt: 1,
  updatedAt: Date.now(),
};

const detail: ItemDetail = {
  id: "item-1",
  itemType: "url",
  title: "内部后台",
  body: "仅 VPN 可访问",
  tags: ["内网"],
  pinned: false,
  fields: [
    { id: "url", label: "网址", value: "https://admin.example.test", secret: false, hasValue: true },
    { id: "pass", label: "密码", value: null, secret: true, hasValue: true },
  ],
  conflictCount: 0,
  version: 1,
  createdAt: 1,
  updatedAt: Date.now(),
};

function hit(secretMatched = false): SearchHit {
  return { item: summary, score: 10, matchedFields: secretMatched ? ["凭据"] : ["标题"], secretMatched };
}

describe("QuickPalette keyboard and credential safety", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.listItems.mockResolvedValue([summary]);
    apiMocks.searchItems.mockResolvedValue([hit(false)]);
    apiMocks.getItem.mockResolvedValue(detail);
    apiMocks.revealSecret.mockResolvedValue("super-secret-token");
    apiMocks.copyText.mockResolvedValue({ copied: true, clearsAt: null });
  });

  it("copies the primary public value with Enter for a normal result", async () => {
    render(<QuickPalette status={status} onLocked={vi.fn()} />);
    await waitFor(() => expect(screen.getByText("内部后台")).toBeInTheDocument());
    fireEvent.keyDown(window, { key: "Enter" });

    await waitFor(() =>
      expect(apiMocks.copyText).toHaveBeenCalledWith("https://admin.example.test", false),
    );
    expect(apiMocks.revealSecret).not.toHaveBeenCalled();
  });

  it("opens a secret-matched result instead of copying the secret", async () => {
    apiMocks.searchItems.mockResolvedValue([hit(true)]);
    render(<QuickPalette status={status} onLocked={vi.fn()} />);
    const input = screen.getByLabelText("快捷搜索");
    fireEvent.change(input, { target: { value: "super-secret" } });

    await waitFor(() => expect(apiMocks.searchItems).toHaveBeenCalled(), { timeout: 2000 });
    await waitFor(() => expect(screen.getByText("内部后台")).toBeInTheDocument());
    fireEvent.keyDown(window, { key: "Enter" });

    await waitFor(() => expect(apiMocks.getItem).toHaveBeenCalledWith("item-1"));
    expect(apiMocks.copyText).not.toHaveBeenCalled();
    expect(apiMocks.revealSecret).not.toHaveBeenCalled();
    expect(await screen.findByRole("heading", { name: "内部后台" })).toBeInTheDocument();
    expect(screen.queryByText("super-secret-token")).not.toBeInTheDocument();
    expect(screen.getAllByText("••••••••").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "显示凭据" }));
    expect(await screen.findByText("super-secret-token")).toBeInTheDocument();
  });

  it("creates a record from the quick capture form and shows it", async () => {
    apiMocks.createItem.mockResolvedValue(detail);
    render(<QuickPalette status={status} onLocked={vi.fn()} />);
    await waitFor(() => expect(screen.getByText("内部后台")).toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "记一条" }));
    expect(screen.getByRole("heading", { name: "记一条" })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("标题"), { target: { value: "内部后台" } });
    fireEvent.change(screen.getByLabelText("标签"), { target: { value: "内网 生产" } });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() =>
      expect(apiMocks.createItem).toHaveBeenCalledWith(
        expect.objectContaining({ title: "内部后台", itemType: "note", tags: ["内网", "生产"] }),
      ),
    );
    expect(await screen.findByRole("heading", { name: "内部后台" })).toBeInTheDocument();
  });
});

