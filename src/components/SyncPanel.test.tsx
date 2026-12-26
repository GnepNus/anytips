import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PeerView, SyncStatus } from "../contracts";

const apiMocks = vi.hoisted(() => ({
  copyText: vi.fn(),
  syncJoinOffer: vi.fn(),
  syncNow: vi.fn(),
  syncPairOffer: vi.fn(),
  syncRevokePeer: vi.fn(),
  syncStatus: vi.fn(),
  syncUpdatePeerAddress: vi.fn(),
}));

vi.mock("../api", () => apiMocks);

import { SyncPanel } from "./SyncPanel";

const offlinePeer: PeerView = {
  deviceId: "device-remote-0001",
  deviceName: "书房电脑",
  address: "192.168.1.30:41234",
  state: "offline",
  paired: true,
  lastSyncAt: null,
  error: "连接 192.168.1.30:41234 失败：Connection refused",
};

function statusWith(peer: PeerView): SyncStatus {
  return {
    running: true,
    discovering: false,
    listenAddress: "192.168.1.20:48765",
    vaultEpoch: 2,
    peers: [peer],
    lastError: null,
  };
}

async function openEditor() {
  fireEvent.click(await screen.findByRole("button", { name: "修改 书房电脑 的连接地址" }));
  return screen.getByRole("dialog");
}

function renderPanel() {
  const notify = vi.fn();
  const onJoined = vi.fn();
  render(<SyncPanel notify={notify} onJoined={onJoined} itemCount={3} />);
  return { notify, onJoined };
}

async function fillJoinForm(address: string, code: string) {
  fireEvent.change(await screen.findByLabelText("主机地址"), { target: { value: address } });
  fireEvent.change(screen.getByLabelText("8 位配对码"), { target: { value: code } });
  fireEvent.click(screen.getByRole("button", { name: "加入并合并" }));
}

describe("SyncPanel manual address reconnect", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.syncStatus.mockResolvedValue(statusWith(offlinePeer));
    apiMocks.syncNow.mockResolvedValue([]);
  });

  it("summarises the sync state in a single line and keeps one primary action", async () => {
    renderPanel();
    expect(
      await screen.findByText(/本机监听：192\.168\.1\.20:48765 · 已配对 1 台 · 在线 0 台/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "立即同步" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "刷新状态" })).not.toBeInTheDocument();
    expect(screen.queryByText("当前同步边界")).not.toBeInTheDocument();
  });

  it("opens with the stored address and rejects malformed input before calling the backend", async () => {
    render(<SyncPanel notify={vi.fn()} onJoined={vi.fn()} itemCount={3} />);
    const dialog = await openEditor();
    const input = within(dialog).getByLabelText("监听地址");
    expect(input).toHaveValue("192.168.1.30:41234");

    fireEvent.change(input, { target: { value: "bad address" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "保存并重连" }));

    expect(within(dialog).getByRole("alert")).toHaveTextContent("地址格式应为 IP:端口");
    expect(apiMocks.syncUpdatePeerAddress).not.toHaveBeenCalled();
  });

  it("saves the new address, reconnects and closes the dialog on success", async () => {
    const notify = vi.fn();
    apiMocks.syncUpdatePeerAddress.mockResolvedValue({
      peerId: offlinePeer.deviceId,
      sentChanges: 1,
      receivedChanges: 1,
      finishedAt: Date.now(),
    });
    render(<SyncPanel notify={notify} onJoined={vi.fn()} itemCount={3} />);
    const dialog = await openEditor();
    fireEvent.change(within(dialog).getByLabelText("监听地址"), {
      target: { value: " 192.168.1.30:50000 " },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "保存并重连" }));

    await waitFor(() =>
      expect(apiMocks.syncUpdatePeerAddress).toHaveBeenCalledWith(
        "device-remote-0001",
        "192.168.1.30:50000",
      ),
    );
    expect(notify).toHaveBeenCalledWith("success", "已重新连接 书房电脑 并完成同步");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("keeps the dialog open and shows the backend error when the reconnect fails", async () => {
    const notify = vi.fn();
    apiMocks.syncUpdatePeerAddress.mockRejectedValueOnce(
      new Error("地址已保存，但连接失败：连接 192.168.1.30:50000 失败：Connection refused"),
    );
    render(<SyncPanel notify={notify} onJoined={vi.fn()} itemCount={3} />);
    const dialog = await openEditor();
    fireEvent.change(within(dialog).getByLabelText("监听地址"), {
      target: { value: "192.168.1.30:50000" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "保存并重连" }));

    expect(await within(dialog).findByText(/地址已保存，但连接失败/)).toBeInTheDocument();
    expect(notify).toHaveBeenCalledWith(
      "error",
      "地址已保存，但连接失败：连接 192.168.1.30:50000 失败：Connection refused",
    );
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});

describe("SyncPanel join another vault and merge local records", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.syncStatus.mockResolvedValue(statusWith(offlinePeer));
    apiMocks.syncNow.mockResolvedValue([]);
    apiMocks.syncJoinOffer.mockResolvedValue({
      sessionId: "session-1",
      code: "ABCD2345",
      address: "192.168.1.20:48765",
      expiresAt: Date.now() + 300_000,
      role: "join",
    });
  });

  it("rejects a malformed address before opening the confirmation", async () => {
    renderPanel();
    await fillJoinForm("bad address", "ABCD2345");

    expect(screen.getByRole("alert")).toHaveTextContent("地址格式应为 IP:端口");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(apiMocks.syncJoinOffer).not.toHaveBeenCalled();
  });

  it("rejects a malformed pairing code and upper-cases what is typed", async () => {
    renderPanel();
    const codeInput = await screen.findByLabelText("8 位配对码");
    fireEvent.change(codeInput, { target: { value: "abcd-2345xy" } });
    expect(codeInput).toHaveValue("ABCD2345");

    fireEvent.change(screen.getByLabelText("主机地址"), {
      target: { value: "192.168.1.20:48765" },
    });
    fireEvent.change(codeInput, { target: { value: "ABCD" } });
    fireEvent.click(screen.getByRole("button", { name: "加入并合并" }));

    expect(screen.getByRole("alert")).toHaveTextContent("配对码应为 8 位字母数字");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(apiMocks.syncJoinOffer).not.toHaveBeenCalled();
  });

  it("explains the merge in a confirmation dialog before contacting the host", async () => {
    renderPanel();
    await fillJoinForm("192.168.1.20:48765", "ABCD2345");

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/本机现有的 3 条记录会合并到对方保险库/)).toBeInTheDocument();
    expect(within(dialog).getByText(/需要用对方的主密码解锁，本机原主密码作废/)).toBeInTheDocument();
    expect(within(dialog).getByText(/本机原先配对的设备会失效/)).toBeInTheDocument();
    expect(apiMocks.syncJoinOffer).not.toHaveBeenCalled();
  });

  it("merges after confirmation, notifies and reports the join", async () => {
    const { notify, onJoined } = renderPanel();
    await fillJoinForm(" 192.168.1.20:48765 ", "ABCD2345");
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "确认加入" }));

    await waitFor(() =>
      expect(apiMocks.syncJoinOffer).toHaveBeenCalledWith("192.168.1.20:48765", "ABCD2345"),
    );
    await waitFor(() => expect(onJoined).toHaveBeenCalledTimes(1));
    expect(notify).toHaveBeenCalledWith(
      "success",
      "已加入另一台电脑的保险库，请输入对方的主密码解锁",
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("keeps the dialog open with the backend error when joining fails", async () => {
    const { onJoined } = renderPanel();
    apiMocks.syncJoinOffer.mockRejectedValueOnce(
      new Error("配对码不正确或已过期，请让主机重新生成邀请"),
    );
    await fillJoinForm("192.168.1.20:48765", "WXYZ6789");
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "确认加入" }));

    expect(
      await within(dialog).findByText("配对码不正确或已过期，请让主机重新生成邀请"),
    ).toBeInTheDocument();
    expect(onJoined).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});
