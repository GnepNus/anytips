import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemSummary, VaultStatus } from "../contracts";

const apiMocks = vi.hoisted(() => ({
  compactAndRotate: vi.fn(),
  copyText: vi.fn(),
  createItem: vi.fn(),
  deleteItem: vi.fn(),
  getItem: vi.fn(),
  listConflicts: vi.fn(),
  listItems: vi.fn(),
  resolveConflict: vi.fn(),
  revealSecret: vi.fn(),
  searchItems: vi.fn(),
  syncNow: vi.fn(),
  syncPairOffer: vi.fn(),
  syncRevokePeer: vi.fn(),
  syncStatus: vi.fn(),
  updateItem: vi.fn(),
  vaultChangePassword: vi.fn(),
  vaultReset: vi.fn(),
}));

vi.mock("../api", () => apiMocks);

import { Workspace } from "./Workspace";

const status: VaultStatus = {
  initialized: true,
  unlocked: true,
  vaultId: "vault-1",
  deviceId: "device-1",
  deviceName: "工作电脑",
  epoch: 1,
  itemCount: 3,
};

const items: ItemSummary[] = [
  {
    id: "note-1",
    itemType: "note",
    title: "通用记录条目",
    preview: "注意事项",
    tags: [],
    pinned: false,
    conflictCount: 0,
    secretCount: 0,
    createdAt: 1,
    updatedAt: 3,
  },
  {
    id: "host-1",
    itemType: "host",
    title: "主机信息条目",
    preview: "10.0.0.8",
    tags: [],
    pinned: false,
    conflictCount: 0,
    secretCount: 0,
    createdAt: 1,
    updatedAt: 2,
  },
  {
    id: "url-1",
    itemType: "url",
    title: "网址收藏条目",
    preview: "https://example.test",
    tags: [],
    pinned: false,
    conflictCount: 0,
    secretCount: 0,
    createdAt: 1,
    updatedAt: 1,
  },
];

describe("Workspace category filters", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.listItems.mockResolvedValue(items);
  });

  it("filters the list when a category is clicked without a search query", async () => {
    render(
      <Workspace
        status={status}
        onStatusChange={vi.fn()}
        onLocked={vi.fn()}
        notify={vi.fn()}
      />,
    );
    const nav = screen.getByRole("navigation", { name: "记录分类" });
    await waitFor(() =>
      expect(screen.getByText("通用记录条目")).toBeInTheDocument(),
    );

    fireEvent.click(within(nav).getByRole("button", { name: /通用记录/ }));
    await waitFor(() => {
      expect(screen.getByText("通用记录条目")).toBeInTheDocument();
      expect(screen.queryByText("主机信息条目")).not.toBeInTheDocument();
      expect(screen.queryByText("网址收藏条目")).not.toBeInTheDocument();
    });

    fireEvent.click(within(nav).getByRole("button", { name: /主机信息/ }));
    await waitFor(() => {
      expect(screen.getByText("主机信息条目")).toBeInTheDocument();
      expect(screen.queryByText("通用记录条目")).not.toBeInTheDocument();
      expect(screen.queryByText("网址收藏条目")).not.toBeInTheDocument();
    });

    fireEvent.click(within(nav).getByRole("button", { name: /网址收藏/ }));
    await waitFor(() => {
      expect(screen.getByText("网址收藏条目")).toBeInTheDocument();
      expect(screen.queryByText("通用记录条目")).not.toBeInTheDocument();
      expect(screen.queryByText("主机信息条目")).not.toBeInTheDocument();
    });
  });
});
