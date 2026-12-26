export const DEFAULT_SHORTCUTS = {
  quickSearch: "Ctrl+Alt+Space",
  quickCapture: "Ctrl+Alt+N",
} as const;

const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta", "OS"]);

const KEY_SYMBOLS: Record<string, string> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
};

/** True when a keydown only reports the modifier key itself, e.g. ControlLeft. */
export function isModifierKeyCode(code: string): boolean {
  return /^(Control|Alt|Shift|Meta|OS)(Left|Right)$/.test(code);
}

export interface ModifierState {
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  code: string;
}

/**
 * Builds an accelerator string the backend can parse, or null when the
 * combination is unusable (no modifier, or only modifier keys pressed).
 * At least one modifier is required so a global shortcut never swallows a
 * plain key in every application.
 */
export function acceleratorFromKeyEvent(event: ModifierState): string | null {
  const mods: string[] = [];
  if (event.ctrlKey) mods.push("Ctrl");
  if (event.altKey) mods.push("Alt");
  if (event.shiftKey) mods.push("Shift");
  if (event.metaKey) mods.push("Super");
  if (mods.length === 0) return null;
  if (!event.code || isModifierKeyCode(event.code) || MODIFIER_KEYS.has(event.code)) {
    return null;
  }
  return [...mods, event.code].join("+");
}

/** Turns a stored accelerator such as `Ctrl+Alt+KeyN` into `Ctrl + Alt + N`. */
export function formatShortcut(accelerator: string): string {
  const trimmed = accelerator.trim();
  if (!trimmed) return "未设置";
  const labels: string[] = [];
  for (const raw of trimmed.split("+")) {
    const part = raw.trim();
    if (!part) continue;
    const lower = part.toLowerCase();
    if (lower === "ctrl" || lower === "control") labels.push("Ctrl");
    else if (lower === "alt" || lower === "option") labels.push("Alt");
    else if (lower === "shift") labels.push("Shift");
    else if (lower === "super" || lower === "cmd" || lower === "command") labels.push("Win");
    else if (/^key[a-z]$/i.test(part)) labels.push(part.slice(3).toUpperCase());
    else if (/^digit[0-9]$/i.test(part)) labels.push(part.slice(5));
    else if (/^f\d{1,2}$/i.test(part)) labels.push(part.toUpperCase());
    else labels.push(KEY_SYMBOLS[part] ?? part);
  }
  return labels.join(" + ");
}
