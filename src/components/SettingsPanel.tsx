import { FormEvent, useState } from "react";
import {
  AlertTriangle,
  Eye,
  EyeOff,
  KeyRound,
  RefreshCcw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { compactAndRotate, vaultChangePassword, vaultReset } from "../api";
import type { VaultStatus } from "../contracts";
import { ShortcutSettingsCard } from "./ShortcutSettingsCard";
import { Modal } from "./ui";

type Notify = (kind: "success" | "error" | "info", message: string) => void;

export function SettingsPanel({
  onStatus,
  notify,
}: {
  onStatus: (status: VaultStatus) => void;
  notify: Notify;
}) {
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [showPasswords, setShowPasswords] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [rotatePassword, setRotatePassword] = useState("");
  const [rotating, setRotating] = useState(false);
  const [rotateError, setRotateError] = useState<string | null>(null);
  const [resetOpen, setResetOpen] = useState(false);
  const [resetPassword, setResetPassword] = useState("");
  const [resetting, setResetting] = useState(false);
  const [resetError, setResetError] = useState<string | null>(null);

  async function changePassword(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (!currentPassword) {
      setError("请输入当前主密码");
      return;
    }
    if (newPassword.length < 10) {
      setError("新主密码至少需要 10 个字符");
      return;
    }
    if (newPassword !== confirmPassword) {
      setError("两次输入的新主密码不一致");
      return;
    }
    if (newPassword === currentPassword) {
      setError("新主密码不能与当前主密码相同");
      return;
    }
    setBusy(true);
    try {
      const next = await vaultChangePassword(currentPassword, newPassword);
      onStatus(next);
      setCurrentPassword("");
      setNewPassword("");
      setConfirmPassword("");
      notify("success", "主密码已更新并完成密钥代际轮换");
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "修改主密码失败";
      setError(message);
      notify("error", message);
    } finally {
      setBusy(false);
    }
  }

  async function rotateKey(event: FormEvent) {
    event.preventDefault();
    setRotateError(null);
    if (!rotatePassword) {
      setRotateError("请输入当前主密码");
      return;
    }
    setRotating(true);
    try {
      const next = await compactAndRotate(rotatePassword);
      onStatus(next);
      setRotatePassword("");
      notify("success", `已压缩历史并轮换到第 ${next.epoch} 代密钥`);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "压缩并轮换失败";
      setRotateError(message);
      notify("error", message);
    } finally {
      setRotating(false);
    }
  }

  async function resetVault() {
    setResetError(null);
    if (!resetPassword) {
      setResetError("请输入当前主密码以确认清空");
      return;
    }
    setResetting(true);
    try {
      const next = await vaultReset(resetPassword);
      setResetOpen(false);
      setResetPassword("");
      onStatus(next);
      notify("success", "本机保险库已清空；现在可以从另一台电脑重新加入");
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "清空本机保险库失败";
      setResetError(message);
      notify("error", message);
    } finally {
      setResetting(false);
    }
  }

  return (
    <section className="page-panel settings-page">
      <header className="page-heading">
        <h1>保险库与设置</h1>
      </header>

      <div className="settings-main">
        <ShortcutSettingsCard notify={notify} />

        <article className="surface-card">
          <header className="card-heading">
            <span className="card-icon">
              <KeyRound size={19} />
            </span>
            <h2>修改共用主密码</h2>
          </header>

          <form className="settings-form" onSubmit={changePassword}>
            {error && (
              <div className="inline-error" role="alert">
                <AlertTriangle size={15} />
                <span>{error}</span>
              </div>
            )}
            <label>
              <span>当前主密码</span>
              <div className="input-with-action">
                <input
                  className="text-input"
                  type={showPasswords ? "text" : "password"}
                  autoComplete="current-password"
                  placeholder="当前密码"
                  value={currentPassword}
                  onChange={(event) => setCurrentPassword(event.target.value)}
                />
                <button
                  type="button"
                  className="input-action"
                  aria-label={showPasswords ? "隐藏密码" : "显示密码"}
                  onClick={() => setShowPasswords((value) => !value)}
                >
                  {showPasswords ? <EyeOff size={16} /> : <Eye size={16} />}
                </button>
              </div>
            </label>
            <div className="form-two-col">
              <label>
                <span>新主密码</span>
                <input
                  className="text-input"
                  type={showPasswords ? "text" : "password"}
                  autoComplete="new-password"
                  placeholder="至少 10 个字符"
                  value={newPassword}
                  onChange={(event) => setNewPassword(event.target.value)}
                />
              </label>
              <label>
                <span>确认新主密码</span>
                <input
                  className="text-input"
                  type={showPasswords ? "text" : "password"}
                  autoComplete="new-password"
                  placeholder="再次输入新主密码"
                  value={confirmPassword}
                  onChange={(event) => setConfirmPassword(event.target.value)}
                />
              </label>
            </div>
            <div className="settings-form-footer">
              <button
                type="submit"
                className="primary-button"
                disabled={busy || !currentPassword || !newPassword || !confirmPassword}
              >
                <ShieldCheck size={15} />
                {busy ? "正在轮换密钥…" : "修改主密码"}
              </button>
            </div>
          </form>
        </article>

        <article className="surface-card">
          <header className="card-heading">
            <span className="card-icon">
              <RefreshCcw size={19} />
            </span>
            <h2>压缩并轮换密钥</h2>
          </header>
          <form className="settings-form" onSubmit={rotateKey}>
            {rotateError && (
              <div className="inline-error" role="alert">
                <AlertTriangle size={15} />
                <span>{rotateError}</span>
              </div>
            )}
            <div className="input-with-action">
              <input
                className="text-input"
                type={showPasswords ? "text" : "password"}
                autoComplete="current-password"
                placeholder="输入当前主密码以确认轮换"
                value={rotatePassword}
                onChange={(event) => setRotatePassword(event.target.value)}
              />
              <button
                type="button"
                className="input-action"
                aria-label={showPasswords ? "隐藏密码" : "显示密码"}
                onClick={() => setShowPasswords((value) => !value)}
              >
                {showPasswords ? <EyeOff size={16} /> : <Eye size={16} />}
              </button>
            </div>
            <div className="settings-form-footer">
              <button
                type="submit"
                className="primary-button"
                disabled={rotating || !rotatePassword}
              >
                <RefreshCcw size={15} />
                {rotating ? "正在压缩并轮换…" : "压缩并轮换"}
              </button>
            </div>
          </form>
        </article>

        <article className="surface-card">
          <header className="card-heading">
            <span className="card-icon">
              <Trash2 size={19} />
            </span>
            <h2>清空本机保险库</h2>
          </header>
          <div className="settings-actions">
            <button
              type="button"
              className="danger-button"
              onClick={() => {
                setResetError(null);
                setResetPassword("");
                setResetOpen(true);
              }}
            >
              <Trash2 size={15} /> 清空本机保险库
            </button>
          </div>
        </article>
      </div>

      <Modal
        open={resetOpen}
        title="清空本机保险库？"
        onClose={() => !resetting && setResetOpen(false)}
        width="480px"
      >
        {resetError && (
          <div className="inline-error" role="alert">
            <AlertTriangle size={15} />
            <span>{resetError}</span>
          </div>
        )}
        <div className="danger-callout">
          <AlertTriangle size={18} />
          <p>
            本机记录与密钥材料会被永久删除，只保留设备身份。若仍有未同步的修改，请先在记录页完成同步。
          </p>
        </div>
        <form
          className="settings-form"
          onSubmit={(event) => {
            event.preventDefault();
            void resetVault();
          }}
        >
          <label>
            <span>输入当前主密码确认</span>
            <input
              className="text-input"
              type="password"
              autoComplete="current-password"
              placeholder="当前主密码"
              value={resetPassword}
              disabled={resetting}
              onChange={(event) => setResetPassword(event.target.value)}
            />
          </label>
          <div className="modal-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={resetting}
              onClick={() => setResetOpen(false)}
            >
              取消
            </button>
            <button
              type="submit"
              className="danger-button"
              disabled={resetting || !resetPassword}
            >
              <Trash2 size={15} />
              {resetting ? "正在清空…" : "永久清空本机保险库"}
            </button>
          </div>
        </form>
      </Modal>
    </section>
  );
}
