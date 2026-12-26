import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, RefreshCw } from "lucide-react";
import { vaultLock, vaultStatus } from "./api";
import type { VaultStatus } from "./contracts";
import { AuthScreen } from "./components/AuthScreen";
import { QuickPalette } from "./components/QuickPalette";
import { Workspace } from "./components/Workspace";
import { BrandMark, LoadingState, ToastStack, type ToastMessage } from "./components/ui";

function sameVaultStatus(left: VaultStatus, right: VaultStatus): boolean {
  return (
    left.initialized === right.initialized &&
    left.unlocked === right.unlocked &&
    left.vaultId === right.vaultId &&
    left.deviceId === right.deviceId &&
    left.deviceName === right.deviceName &&
    left.epoch === right.epoch &&
    left.itemCount === right.itemCount
  );
}

export default function App() {
  const quickMode = useMemo(
    () =>
      typeof window !== "undefined" &&
      new URLSearchParams(window.location.search).get("mode") === "quick",
    [],
  );
  const [status, setStatus] = useState<VaultStatus | null>(null);
  // Set when this device joined another vault from the sync page, so the
  // unlock screen can explain that local records were merged.
  const [joinedFromMerge, setJoinedFromMerge] = useState(false);
  const [bootError, setBootError] = useState<string | null>(null);
  const [booting, setBooting] = useState(true);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const toastSequence = useRef(0);

  const notify = useCallback(
    (kind: ToastMessage["kind"], message: string) => {
      const id = ++toastSequence.current;
      setToasts((current) => [...current.slice(-3), { id, kind, message }]);
      window.setTimeout(() => {
        setToasts((current) => current.filter((toast) => toast.id !== id));
      }, kind === "error" ? 5500 : 3200);
    },
    [],
  );

  const dismissToast = useCallback((id: number) => {
    setToasts((current) => current.filter((toast) => toast.id !== id));
  }, []);

  const boot = useCallback(async () => {
    setBooting(true);
    setBootError(null);
    try {
      setStatus(await vaultStatus());
    } catch (cause) {
      setBootError(cause instanceof Error ? cause.message : "无法启动 AnyTips");
    } finally {
      setBooting(false);
    }
  }, []);

  useEffect(() => {
    void boot();
  }, [boot]);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    let disposed = false;
    const refresh = async () => {
      try {
        const next = await vaultStatus();
        if (!disposed) {
          setStatus((current) => (current && sameVaultStatus(current, next) ? current : next));
        }
      } catch {
        // A transient lock transition is reflected by the next poll or command.
      }
    };
    const timer = window.setInterval(() => void refresh(), 1800);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, []);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const release = await listen("vault-locked", () => {
        setStatus((current) => (current ? { ...current, unlocked: false } : current));
      });
      if (disposed) release();
      else unlisten = release;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (
      !quickMode ||
      !status ||
      status.unlocked ||
      typeof window === "undefined" ||
      !("__TAURI_INTERNALS__" in window)
    ) {
      return;
    }
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) =>
      getCurrentWindow().hide(),
    );
  }, [quickMode, status]);

  useEffect(() => {
    if (!quickMode || typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
      if (disposed) return;
      unlisten = await getCurrentWindow().onFocusChanged(({ payload }) => {
        if (!payload) {
          void getCurrentWindow().hide();
        }
      });
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [quickMode]);

  async function handleLocked() {
    try {
      const next = await vaultLock();
      setStatus(next);
    } catch (cause) {
      notify("error", cause instanceof Error ? cause.message : "锁定失败");
    }
  }

  async function closeQuickWindow() {
    if (typeof window === "undefined") return;
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      if ("__TAURI_INTERNALS__" in window) {
        await getCurrentWindow().hide();
      } else {
        window.close();
      }
    } catch {
      // The host window may already be hidden while losing focus.
    }
  }

  if (booting) {
    return (
      <main className="boot-screen">
        <BrandMark />
        <LoadingState label="正在打开本地保险库…" />
      </main>
    );
  }

  if (bootError || !status) {
    return (
      <main className="boot-screen boot-error">
        <BrandMark />
        <div className="boot-error-card">
          <AlertTriangle size={24} />
          <h1>无法打开 AnyTips</h1>
          <p>{bootError || "启动时没有获得保险库状态"}</p>
          <button type="button" className="primary-button" onClick={() => void boot()}>
            <RefreshCw size={15} /> 重新尝试
          </button>
        </div>
      </main>
    );
  }

  return (
    <>
      {!status.initialized || !status.unlocked ? (
        <AuthScreen
          status={status}
          joinedFromMerge={joinedFromMerge}
          onReady={(next) => {
            setJoinedFromMerge(false);
            setStatus(next);
          }}
        />
      ) : quickMode ? (
        <QuickPalette
          status={status}
          onLocked={() => {
            setStatus({ ...status, unlocked: false });
          }}
          onClose={closeQuickWindow}
        />
      ) : (
        <Workspace
          status={status}
          onStatusChange={setStatus}
          onLocked={handleLocked}
          onJoinedMerge={() => setJoinedFromMerge(true)}
          notify={notify}
        />
      )}
      <ToastStack toasts={toasts} dismiss={dismissToast} />
    </>
  );
}

