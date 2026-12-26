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
  shortcutGet: vi.fn(),
  shortcutSet: vi.fn(),
  syncNow: vi.fn(),
  syncPairOffer: vi.fn(),
  syncJoinOffer: vi.fn(),
  syncRevokePeer: vi.fn(),
  syncStatus: vi.fn(),
  updateItem: vi.fn(),
  vaultChangePassword: vi.fn(),
  vaultReset: vi.fn(),
  vaultStatus: vi.fn(),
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
    apiMocks.shortcutGet.mockResolvedValue({
      quickSearch: "Ctrl+Alt+Space",
      quickCapture: "Ctrl+Alt+N",
      quickSearchActive: true,
      quickCaptureActive: true,
    });
  });

  it("filters the list when a category is clicked without a search query", async () => {
    render(
      <Workspace
        status={status}
        onStatusChange={vi.fn()}
        onLocked={vi.fn()}
        onJoinedMerge={vi.fn()}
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

describe("Workspace sync page join and merge", () => {
  const lockedAfterJoin: VaultStatus = {
    ...status,
    unlocked: false,
    vaultId: "vault-remote",
  };

  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.listItems.mockResolvedValue(items);
    apiMocks.shortcutGet.mockResolvedValue({
      quickSearch: "Ctrl+Alt+Space",
      quickCapture: "Ctrl+Alt+N",
      quickSearchActive: true,
      quickCaptureActive: true,
    });
    apiMocks.syncStatus.mockResolvedValue({
      running: true,
      discovering: false,
      listenAddress: "192.168.1.20:48765",
      vaultEpoch: 1,
      peers: [],
      lastError: null,
    });
    apiMocks.syncJoinOffer.mockResolvedValue({
      sessionId: "session-1",
      code: "ABCD2345",
      address: "192.168.1.20:48765",
      expiresAt: Date.now() + 300_000,
      role: "join",
    });
    apiMocks.vaultStatus.mockResolvedValue(lockedAfterJoin);
  });

  it("reports the merge and refreshes the vault status after joining", async () => {
    const onStatusChange = vi.fn();
    const onJoinedMerge = vi.fn();
    render(
      <Workspace
        status={status}
        onStatusChange={onStatusChange}
        onLocked={vi.fn()}
        onJoinedMerge={onJoinedMerge}
        notify={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /局域网同步/ }));
    expect(await screen.findByText(/合并本机 3 条记录后加入对方保险库/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("主机地址"), {
      target: { value: "192.168.1.20:48765" },
    });
    fireEvent.change(screen.getByLabelText("8 位配对码"), { target: { value: "ABCD2345" } });
    fireEvent.click(screen.getByRole("button", { name: "加入并合并" }));

    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "确认加入" }));

    await waitFor(() => expect(onJoinedMerge).toHaveBeenCalledTimes(1));
    expect(apiMocks.syncJoinOffer).toHaveBeenCalledWith("192.168.1.20:48765", "ABCD2345");
    expect(onStatusChange).toHaveBeenCalledWith(lockedAfterJoin);
  });
});
