import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ShortcutStatus } from "../contracts";

const apiMocks = vi.hoisted(() => ({
  shortcutGet: vi.fn(),
  shortcutSet: vi.fn(),
}));

vi.mock("../api", () => apiMocks);

import { ShortcutSettingsCard } from "./ShortcutSettingsCard";

const defaults: ShortcutStatus = {
  quickSearch: "Ctrl+Alt+Space",
  quickCapture: "Ctrl+Alt+N",
  quickSearchActive: true,
  quickCaptureActive: true,
};

function statusFrom(quickSearch: string, quickCapture: string): ShortcutStatus {
  return { quickSearch, quickCapture, quickSearchActive: true, quickCaptureActive: true };
}

describe("ShortcutSettingsCard", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.shortcutGet.mockResolvedValue(defaults);
  });

  it("shows the configured shortcuts", async () => {
    render(<ShortcutSettingsCard notify={vi.fn()} />);
    expect(await screen.findByText("Ctrl + Alt + Space")).toBeInTheDocument();
    expect(screen.getByText("Ctrl + Alt + N")).toBeInTheDocument();
  });

  it("records a new combination and applies it right away", async () => {
    const notify = vi.fn();
    apiMocks.shortcutSet.mockImplementation(async (quickSearch: string, quickCapture: string) =>
      statusFrom(quickSearch, quickCapture),
    );
    render(<ShortcutSettingsCard notify={notify} />);

    fireEvent.click(await screen.findByRole("button", { name: "设置快速搜索快捷键" }));
    expect(screen.getByText("请按下新快捷键…")).toBeInTheDocument();

    // Pressing a modifier on its own keeps recording until the main key arrives.
    fireEvent.keyDown(window, { key: "Control", code: "ControlLeft", ctrlKey: true });
    expect(screen.getByText("请按下新快捷键…")).toBeInTheDocument();
    expect(apiMocks.shortcutSet).not.toHaveBeenCalled();

    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true, altKey: true });
    await waitFor(() =>
      expect(apiMocks.shortcutSet).toHaveBeenCalledWith("Ctrl+Alt+KeyK", "Ctrl+Alt+N"),
    );
    expect(notify).toHaveBeenCalledWith("success", "快速搜索快捷键已更新");
    expect(await screen.findByText("Ctrl + Alt + K")).toBeInTheDocument();
  });

  it("asks for a modifier when the combination has none, and Esc cancels", async () => {
    render(<ShortcutSettingsCard notify={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "设置快速记录快捷键" }));
    fireEvent.keyDown(window, { key: "k", code: "KeyK" });

    expect(screen.getByText("需同时按下 Ctrl / Alt / Shift / Win 之一")).toBeInTheDocument();
    expect(screen.getByText("请按下新快捷键…")).toBeInTheDocument();
    expect(apiMocks.shortcutSet).not.toHaveBeenCalled();

    fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    expect(screen.queryByText("请按下新快捷键…")).not.toBeInTheDocument();
    expect(screen.getByText("Ctrl + Alt + N")).toBeInTheDocument();
  });

  it("shows a backend conflict and keeps the previous shortcut", async () => {
    const notify = vi.fn();
    apiMocks.shortcutSet.mockRejectedValueOnce(
      new Error("快速搜索快捷键 Ctrl+Alt+K 无法注册，可能已被其他程序占用"),
    );
    render(<ShortcutSettingsCard notify={notify} />);
    fireEvent.click(await screen.findByRole("button", { name: "设置快速搜索快捷键" }));
    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true, altKey: true });

    expect(await screen.findByText(/无法注册，可能已被其他程序占用/)).toBeInTheDocument();
    expect(notify).toHaveBeenCalledWith(
      "error",
      "快速搜索快捷键 Ctrl+Alt+K 无法注册，可能已被其他程序占用",
    );
    expect(screen.getByText("Ctrl + Alt + Space")).toBeInTheDocument();
  });

  it("marks inactive bindings and restores the defaults", async () => {
    apiMocks.shortcutGet.mockResolvedValue({
      quickSearch: "Ctrl+Shift+K",
      quickCapture: "Alt+F5",
      quickSearchActive: true,
      quickCaptureActive: false,
    });
    apiMocks.shortcutSet.mockResolvedValue(defaults);
    render(<ShortcutSettingsCard notify={vi.fn()} />);

    expect(await screen.findByText("Ctrl + Shift + K")).toBeInTheDocument();
    expect(screen.getByText("未生效，可能被其他程序占用")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "恢复默认" }));
    await waitFor(() =>
      expect(apiMocks.shortcutSet).toHaveBeenCalledWith("Ctrl+Alt+Space", "Ctrl+Alt+N"),
    );
    expect(await screen.findByText("Ctrl + Alt + Space")).toBeInTheDocument();
    expect(screen.getByText("Ctrl + Alt + N")).toBeInTheDocument();
    expect(screen.queryByText("未生效，可能被其他程序占用")).not.toBeInTheDocument();
  });
});
