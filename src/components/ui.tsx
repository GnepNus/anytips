import type { ReactNode } from "react";
import {
  Check,
  Globe2,
  KeyRound,
  LoaderCircle,
  Server,
  ShieldCheck,
  StickyNote,
  X,
} from "lucide-react";
import type { ItemType } from "../contracts";

export function BrandMark({ compact = false }: { compact?: boolean }) {
  return (
    <div className={`brand-mark ${compact ? "is-compact" : ""}`} aria-label="AnyTips">
      <span className="brand-symbol">
        <ShieldCheck size={compact ? 17 : 21} strokeWidth={2.2} />
      </span>
      {!compact && (
        <span className="brand-word">
          Any<span>Tips</span>
        </span>
      )}
    </div>
  );
}

export function TypeIcon({ type, size = 16 }: { type: ItemType; size?: number }) {
  if (type === "host") return <Server size={size} />;
  if (type === "url") return <Globe2 size={size} />;
  return <StickyNote size={size} />;
}

export function Modal({
  open,
  title,
  description,
  onClose,
  children,
  width = "560px",
}: {
  open: boolean;
  title: string;
  description?: string;
  onClose: () => void;
  children: ReactNode;
  width?: string;
}) {
  if (!open) return null;
  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={onClose}>
      <section
        className="modal-card"
        role="dialog"
        aria-modal="true"
        aria-labelledby="modal-title"
        style={{ maxWidth: width }}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="modal-header">
          <div>
            <h2 id="modal-title">{title}</h2>
            {description && <p>{description}</p>}
          </div>
          <button className="icon-button" type="button" aria-label="关闭" onClick={onClose}>
            <X size={18} />
          </button>
        </header>
        <div className="modal-body">{children}</div>
      </section>
    </div>
  );
}

export interface ToastMessage {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
}

export function ToastStack({
  toasts,
  dismiss,
}: {
  toasts: ToastMessage[];
  dismiss: (id: number) => void;
}) {
  return (
    <div className="toast-stack" aria-live="polite">
      {toasts.map((toast) => (
        <button
          key={toast.id}
          className={`toast toast-${toast.kind}`}
          type="button"
          onClick={() => dismiss(toast.id)}
        >
          <span className="toast-icon">
            {toast.kind === "success" ? (
              <Check size={15} />
            ) : toast.kind === "error" ? (
              <X size={15} />
            ) : (
              <KeyRound size={15} />
            )}
          </span>
          <span>{toast.message}</span>
        </button>
      ))}
    </div>
  );
}

export function LoadingState({ label = "正在加载…" }: { label?: string }) {
  return (
    <div className="loading-state">
      <LoaderCircle className="spin" size={20} />
      <span>{label}</span>
    </div>
  );
}

export function ErrorBanner({
  message,
  onRetry,
}: {
  message: string;
  onRetry?: () => void;
}) {
  return (
    <div className="error-banner" role="alert">
      <span>{message}</span>
      {onRetry && (
        <button type="button" className="text-button" onClick={onRetry}>
          重试
        </button>
      )}
    </div>
  );
}

