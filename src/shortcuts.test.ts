import { describe, expect, it } from "vitest";
import { acceleratorFromKeyEvent, formatShortcut, isModifierKeyCode } from "./shortcuts";

describe("shortcut helpers", () => {
  it("formats stored accelerators for display", () => {
    expect(formatShortcut("Ctrl+Alt+Space")).toBe("Ctrl + Alt + Space");
    expect(formatShortcut("ctrl+alt+KeyN")).toBe("Ctrl + Alt + N");
    expect(formatShortcut("Super+Shift+Digit1")).toBe("Win + Shift + 1");
    expect(formatShortcut("Alt+ArrowUp")).toBe("Alt + ↑");
    expect(formatShortcut("  ")).toBe("未设置");
  });

  it("builds accelerator strings from keydown events and requires a modifier", () => {
    expect(
      acceleratorFromKeyEvent({
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
        code: "KeyK",
      }),
    ).toBe("Ctrl+Alt+KeyK");
    expect(
      acceleratorFromKeyEvent({
        ctrlKey: false,
        altKey: false,
        shiftKey: true,
        metaKey: true,
        code: "Space",
      }),
    ).toBe("Shift+Super+Space");
    expect(
      acceleratorFromKeyEvent({
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
        code: "KeyK",
      }),
    ).toBeNull();
  });

  it("ignores modifier-only presses and recognises modifier key codes", () => {
    expect(
      acceleratorFromKeyEvent({
        ctrlKey: true,
        altKey: false,
        shiftKey: false,
        metaKey: false,
        code: "ControlLeft",
      }),
    ).toBeNull();
    expect(isModifierKeyCode("ControlLeft")).toBe(true);
    expect(isModifierKeyCode("MetaRight")).toBe(true);
    expect(isModifierKeyCode("KeyM")).toBe(false);
  });
});
