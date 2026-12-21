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
    expect(screen.getByRole("heading", { name: "加入成功，现在解锁" })).toBeInTheDocument();
    expect(screen.getByText(/请输入两台电脑共用的主密码解锁/)).toBeInTheDocument();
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
    expect(screen.queryByRole("heading", { name: "加入成功，现在解锁" })).not.toBeInTheDocument();
  });
});

