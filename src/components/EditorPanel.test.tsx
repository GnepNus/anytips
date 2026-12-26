import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemDetail, ItemInput } from "../contracts";

vi.mock("../api", () => ({
  revealSecret: vi.fn(async () => "stored-password-value"),
}));

import { EditorPanel } from "./EditorPanel";

const item: ItemDetail = {
  id: "host-1",
  itemType: "host",
  title: "内网构建机",
  body: "重启前确认队列为空",
  tags: ["内网", "CI"],
  pinned: true,
  fields: [
    { id: "host", label: "主机名", value: "build-01", secret: false, hasValue: true },
    { id: "ip", label: "IP 地址", value: "10.1.2.3", secret: false, hasValue: true },
    { id: "pass", label: "密码", value: null, secret: true, hasValue: true },
  ],
  conflictCount: 0,
  version: 1,
  createdAt: 1,
  updatedAt: Date.now(),
};

function renderEditor(overrides: Partial<Parameters<typeof EditorPanel>[0]> = {}) {
  const onCopy = vi.fn(async () => undefined);
  const onChooseNewType = vi.fn();
  render(
    <EditorPanel
      item={item}
      draftToken={0}
      onSave={vi.fn(async () => item)}
      onDelete={vi.fn(async () => undefined)}
      onCancelDraft={vi.fn()}
      onCopy={onCopy}
      onOpenConflict={vi.fn()}
      onChooseNewType={onChooseNewType}
      {...overrides}
    />,
  );
  return { onCopy, onChooseNewType };
}

describe("EditorPanel secrets and templates", () => {
  beforeEach(() => vi.clearAllMocks());

  it("keeps a stored secret masked until explicitly revealed", async () => {
    renderEditor();
    const input = screen.getByLabelText("字段 密码 的值");
    expect(input).toHaveAttribute("type", "password");
    expect(input).toHaveValue("");

    fireEvent.click(screen.getByRole("button", { name: "显示凭据" }));
    await waitFor(() => expect(input).toHaveAttribute("type", "text"));
    expect(input).toHaveValue("stored-password-value");
  });

  it("copies a credential through the explicit action rather than automatically", async () => {
    const { onCopy } = renderEditor();
    expect(onCopy).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "复制凭据" }));
    await waitFor(() =>
      expect(onCopy).toHaveBeenCalledWith("stored-password-value", "密码", true),
    );
  });

  it("preserves a stored secret when saving other fields without retyping it", async () => {
    const onSave = vi.fn(async (_input: ItemInput, _existingId: string | null) => item);
    renderEditor({ onSave });
    fireEvent.click(screen.getByRole("button", { name: "修改" }));
    fireEvent.change(screen.getByLabelText("记录标题"), {
      target: { value: "内网构建机（已复核）" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
    // A normal save happens right away; only destructive actions ask first.
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const input = onSave.mock.calls[0]![0];
    const password = input.fields.find((field: { label: string }) => field.label === "密码");
    expect(password?.id).toBe("pass");
    expect(password?.value).toBeUndefined();
    expect(password?.secret).toBe(true);
  });

  it("still asks for confirmation before deleting a record", async () => {
    const onDelete = vi.fn(async () => undefined);
    renderEditor({ onDelete });
    fireEvent.click(screen.getByRole("button", { name: "修改" }));
    fireEvent.click(screen.getByRole("button", { name: "删除记录" }));

    const dialog = await screen.findByRole("dialog");
    expect(onDelete).not.toHaveBeenCalled();
    fireEvent.click(within(dialog).getByRole("button", { name: "确认删除" }));
    await waitFor(() => expect(onDelete).toHaveBeenCalledWith("host-1"));
  });

  it("keeps an existing record read-only until edit mode is requested", () => {
    renderEditor();
    const title = screen.getByLabelText("记录标题");
    expect(title).toHaveAttribute("readonly");
    expect(screen.queryByRole("button", { name: "保存" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "修改" }));
    expect(title).not.toHaveAttribute("readonly");
    expect(screen.getByRole("button", { name: "保存" })).toBeDisabled();
  });

  it("starts the host template from the empty editor", () => {
    const { onChooseNewType } = renderEditor({ item: null, draftInput: null });
    fireEvent.click(screen.getByRole("button", { name: /主机信息/ }));
    expect(onChooseNewType).toHaveBeenCalledWith("host");
  });
});

