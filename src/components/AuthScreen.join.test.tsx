import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { VaultStatus } from "../contracts";

const apiMocks = vi.hoisted(() => ({
  vaultInit: vi.fn(),
  vaultUnlock: vi.fn(),
  vaultStatus: vi.fn(),
  syncJoinOffer: vi.fn(),
}));

vi.mock("../api", () => apiMocks);

import { AuthScreen } from "./AuthScreen";

const initial: VaultStatus = {
  initialized: false,
  unlocked: false,
  vaultId: null,
  deviceId: "device-new",
  deviceName: "新电脑",
  epoch: 0,
  itemCount: 0,
};

const joined: VaultStatus = {
  initialized: true,
  unlocked: false,
  vaultId: "vault-remote",
  deviceId: "device-new",
  deviceName: "新电脑",
  epoch: 2,
  itemCount: 14,
};

function Harness() {
  const [status, setStatus] = useState(initial);
  return <AuthScreen status={status} onReady={setStatus} />;
}

describe("join from a paired device", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.syncJoinOffer.mockResolvedValue({
      sessionId: "session-1",
      code: "ABCD2345",
      address: "192.168.1.20:48765",
      expiresAt: Date.now() + 60_000,
      role: "join",
    });
    apiMocks.vaultStatus.mockResolvedValue(joined);
  });

  it("validates address and code before contacting the host", async () => {
    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: /从已配对电脑加入/ }));
    fireEvent.change(screen.getByLabelText("主机地址"), { target: { value: "bad address" } });
    fireEvent.change(screen.getByLabelText("8 位配对码"), { target: { value: "ABCD" } });
    fireEvent.click(screen.getByRole("button", { name: "核对并加入保险库" }));

    expect(screen.getByText(/地址格式应为 IP:端口/)).toBeInTheDocument();
    expect(apiMocks.syncJoinOffer).not.toHaveBeenCalled();
  });

  it("joins, refreshes status and prompts for the shared master password", async () => {
    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: /从已配对电脑加入/ }));
    fireEvent.change(screen.getByLabelText("主机地址"), {
      target: { value: "192.168.1.20:48765" },
    });
    fireEvent.change(screen.getByLabelText("8 位配对码"), {
      target: { value: "ABCD2345" },
    });
    fireEvent.click(screen.getByRole("button", { name: "核对并加入保险库" }));

    await waitFor(() => expect(apiMocks.syncJoinOffer).toHaveBeenCalledWith("192.168.1.20:48765", "ABCD2345"));
    expect(apiMocks.vaultStatus).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("heading", { name: "解锁" })).toBeInTheDocument();
    expect(screen.getByText("加入成功，请输入共用主密码解锁。")).toBeInTheDocument();
    expect(screen.getByLabelText("主密码")).toBeInTheDocument();
  });

  it("shows the backend error clearly when joining fails", async () => {
    apiMocks.syncJoinOffer.mockRejectedValueOnce(new Error("配对码不正确或已过期"));
    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: /从已配对电脑加入/ }));
    fireEvent.change(screen.getByLabelText("主机地址"), {
      target: { value: "192.168.1.20:48765" },
    });
    fireEvent.change(screen.getByLabelText("8 位配对码"), {
      target: { value: "WXYZ6789" },
    });
    fireEvent.click(screen.getByRole("button", { name: "核对并加入保险库" }));

    expect(await screen.findByText("配对码不正确或已过期")).toBeInTheDocument();
    expect(screen.queryByText("加入成功，请输入共用主密码解锁。")).not.toBeInTheDocument();
  });

  it("explains the merged records when the join came from the sync page", () => {
    render(<AuthScreen status={joined} onReady={vi.fn()} joinedFromMerge />);

    expect(screen.getByRole("heading", { name: "解锁" })).toBeInTheDocument();
    expect(
      screen.getByText("加入成功，请输入该保险库的主密码解锁。本机原有记录已合并。"),
    ).toBeInTheDocument();
    expect(screen.getByText("新电脑 · 14 条记录")).toBeInTheDocument();
    expect(screen.getByLabelText("主密码")).toBeInTheDocument();
    // The welcome-page join panel only belongs to a device without a vault.
    expect(screen.queryByRole("button", { name: /从已配对电脑加入/ })).not.toBeInTheDocument();
  });

  it("keeps the unlock screen free of join copy when no join happened", () => {
    render(<AuthScreen status={joined} onReady={vi.fn()} />);

    expect(screen.getByRole("heading", { name: "解锁" })).toBeInTheDocument();
    expect(screen.queryByText(/加入成功/)).not.toBeInTheDocument();
    expect(screen.queryByText(/本机原有记录已合并/)).not.toBeInTheDocument();
  });

  it("asks only for the master password when creating the vault", () => {
    render(<AuthScreen status={initial} onReady={vi.fn()} />);

    expect(screen.getByRole("heading", { name: "设置主密码" })).toBeInTheDocument();
    expect(screen.getByText("至少 10 个字符，忘记后无法找回")).toBeInTheDocument();
    expect(screen.getByLabelText("主密码")).toBeInTheDocument();
    expect(screen.getByLabelText("确认主密码")).toBeInTheDocument();
    expect(screen.getByLabelText("设备名")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "创建保险库" })).toBeInTheDocument();
  });
});

