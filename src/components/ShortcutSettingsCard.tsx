import { useEffect, useState } from "react";
import { AlertTriangle, Keyboard } from "lucide-react";
import { shortcutGet, shortcutSet } from "../api";
import type { ShortcutStatus } from "../contracts";
import {
  DEFAULT_SHORTCUTS,
  acceleratorFromKeyEvent,
  formatShortcut,
  isModifierKeyCode,
} from "../shortcuts";

type Notify = (kind: "success" | "error" | "info", message: string) => void;
type ShortcutField = "quickSearch" | "quickCapture";

const FIELD_LABELS: Record<ShortcutField, string> = {
  quickSearch: "快速搜索",
  quickCapture: "快速记录",
};

const FIELDS: ShortcutField[] = ["quickSearch", "quickCapture"];

export function ShortcutSettingsCard({ notify }: { notify: Notify }) {
  const [status, setStatus] = useState<ShortcutStatus | null>(null);
  const [recording, setRecording] = useState<ShortcutField | null>(null);
  const [recordError, setRecordError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    shortcutGet()
      .then((next) => {
        if (!disposed) setStatus(next);
      })
      .catch((cause) => {
        if (!disposed) setError(cause instanceof Error ? cause.message : "无法读取快捷键设置");
      });
    return () => {
      disposed = true;
    };
  }, []);

  async function save(nextSearch: string, nextCapture: string, successMessage: string) {
    setBusy(true);
    setError(null);
    try {
      const next = await shortcutSet(nextSearch, nextCapture);
      setStatus(next);
      notify("success", successMessage);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "保存快捷键失败";
      setError(message);
      notify("error", message);
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    if (!recording || !status) return;
    const field = recording;
    const handleKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        setRecording(null);
        setRecordError(null);
        return;
      }
      // Modifier-only keydowns arrive first while the user holds the combo.
      if (isModifierKeyCode(event.code)) return;
      const accelerator = acceleratorFromKeyEvent(event);
      if (!accelerator) {
        setRecordError("需同时按下 Ctrl / Alt / Shift / Win 之一");
        return;
      }
      setRecordError(null);
      setRecording(null);
      const nextSearch = field === "quickSearch" ? accelerator : status.quickSearch;
      const nextCapture = field === "quickCapture" ? accelerator : status.quickCapture;
      void save(nextSearch, nextCapture, `${FIELD_LABELS[field]}快捷键已更新`);
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
  }, [recording, status]);

  return (
    <article className="surface-card shortcut-card">
      <header className="card-heading">
        <span className="card-icon">
          <Keyboard size={19} />
        </span>
        <h2>全局快捷键</h2>
      </header>

      {error && (
        <div className="inline-error" role="alert">
          <AlertTriangle size={15} />
          <span>{error}</span>
        </div>
      )}

      <div className="shortcut-grid">
        {FIELDS.map((field) => {
          const isRecording = recording === field;
          const active = status
            ? field === "quickSearch"
              ? status.quickSearchActive
              : status.quickCaptureActive
            : true;
          const value = status ? status[field] : DEFAULT_SHORTCUTS[field];
          return (
            <div className="shortcut-row" key={field}>
              <div className="shortcut-copy">
                <strong>{FIELD_LABELS[field]}</strong>
                {!active && !isRecording && (
                  <span className="shortcut-warning">未生效，可能被其他程序占用</span>
                )}
                {isRecording && recordError && (
                  <span className="shortcut-warning">{recordError}</span>
                )}
              </div>
              <button
                type="button"
                className={`shortcut-recorder${isRecording ? " is-recording" : ""}`}
                aria-label={`设置${FIELD_LABELS[field]}快捷键`}
                aria-pressed={isRecording}
                disabled={busy || !status}
                onClick={() => {
                  setError(null);
                  setRecordError(null);
                  setRecording(isRecording ? null : field);
                }}
              >
                {isRecording ? "请按下新快捷键…" : <kbd>{formatShortcut(value)}</kbd>}
              </button>
            </div>
          );
        })}
      </div>

      <div className="shortcut-footer">
        <button
          type="button"
          className="text-button"
          disabled={busy || recording !== null || !status}
          onClick={() =>
            void save(
              DEFAULT_SHORTCUTS.quickSearch,
              DEFAULT_SHORTCUTS.quickCapture,
              "已恢复默认快捷键",
            )
          }
        >
          恢复默认
        </button>
      </div>
    </article>
  );
}
