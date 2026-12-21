import { FormEvent, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Database,
  Eye,
  EyeOff,
  HardDrive,
  KeyRound,
  LockKeyhole,
  Monitor,
  RefreshCcw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { compactAndRotate, vaultChangePassword, vaultReset } from "../api";
import type { VaultStatus } from "../contracts";
import { Modal } from "./ui";

type Notify = (kind: "success" | "error" | "info", message: string) => void;

export function SettingsPanel({
  status,
  onStatus,
  onLock,
  notify,
}: {
  status: VaultStatus;
  onStatus: (status: VaultStatus) => void;
  onLock: () => void;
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
        <div>
          <span className="eyebrow">
            <span className="eyebrow-dot" /> VAULT & DEVICE
          </span>
          <h1>保险库与设置</h1>
          <p>管理本机解锁、密钥轮换与安全边界。这里没有云端账户或远程恢复入口。</p>
        </div>
        <button type="button" className="secondary-button danger-text" onClick={onLock}>
          <LockKeyhole size={15} /> 立即锁定
        </button>
      </header>

      <div className="settings-grid">
        <div className="settings-main">
          <article className="surface-card">
            <header className="card-heading">
              <span className="card-icon">
                <KeyRound size={19} />
              </span>
              <div>
                <h2>修改共用主密码</h2>
                <p>主密码不会离开本机或被发送。修改时创建新密钥代际并重新加密当前数据。</p>
              </div>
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
                    placeholder="验证当前密码"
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
                  <span>再次输入新主密码</span>
                  <input
                    className="text-input"
                    type={showPasswords ? "text" : "password"}
                    autoComplete="new-password"
                    placeholder="确认新密码"
                    value={confirmPassword}
                    onChange={(event) => setConfirmPassword(event.target.value)}
                  />
                </label>
              </div>
              <div className="settings-form-footer">
                <div className="setting-hint">
                  <RefreshCcw size={15} />
                  轮换前会先同步在线设备，并把新代际推送给同步成功的设备（对方需输入新主密码）。离线设备不会被静默覆盖，请在旧设备上清空保险库后重新加入。
                </div>
                <button
                  type="submit"
                  className="primary-button"
                  disabled={busy || !currentPassword || !newPassword || !confirmPassword}
                >
                  <ShieldCheck size={15} />
                  {busy ? "正在轮换密钥…" : "更新主密码并轮换"}
                </button>
              </div>
            </form>
          </article>

          <article className="surface-card">
            <header className="card-heading">
              <span className="card-icon">
                <HardDrive size={19} />
              </span>
              <div>
                <h2>本机保险库</h2>
                <p>当前设备与加密代际信息。</p>
              </div>
            </header>
            <dl className="detail-list">
              <div>
                <dt>
                  <Monitor size={15} /> 设备名称
                </dt>
                <dd>{status.deviceName}</dd>
              </div>
              <div>
                <dt>设备标识</dt>
                <dd className="mono-value">{status.deviceId}</dd>
              </div>
              <div>
                <dt>保险库标识</dt>
                <dd className="mono-value">{status.vaultId ?? "尚未创建"}</dd>
              </div>
              <div>
                <dt>密钥代际</dt>
                <dd>第 {status.epoch} 代</dd>
              </div>
              <div>
                <dt>记录数量</dt>
                <dd>{status.itemCount} 条</dd>
              </div>
            </dl>
          </article>

          <article className="surface-card">
            <header className="card-heading">
              <span className="card-icon">
                <RefreshCcw size={19} />
              </span>
              <div>
                <h2>压缩并轮换密钥</h2>
                <p>保持主密码不变，压缩 Automerge 历史并生成新的密钥代际。适合在撤销设备后执行。</p>
              </div>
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
                <div className="setting-hint">
                  <AlertTriangle size={15} />
                  请先解决所有记录冲突。轮换不会远程擦除已撤销设备持有的旧副本。
                </div>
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
              <div>
                <h2>清空本机保险库</h2>
                <p>删除本机保险库文件与主密码材料，保留设备身份。适用于密钥代际不一致时重新加入另一台电脑。</p>
              </div>
            </header>
            <div className="settings-form-footer">
              <div className="setting-hint">
                <AlertTriangle size={15} />
                此操作不可撤销。请先确认记录已同步到其他设备；清空后需由另一台电脑重新生成配对邀请。
              </div>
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

        <aside className="settings-aside">
          <article className="surface-card security-summary">
            <div className="security-summary-icon">
              <Database size={22} />
            </div>
            <h2>静态加密设计</h2>
            <p>
              AnyTips 把整份保险库数据库加密保存在本机，搜索索引仅在内存中构建，锁库后立即释放。
            </p>
            <div className="crypto-stack">
              <span>Argon2id 派生 KEK</span>
              <i />
              <span>ChaCha20-Poly1305 包裹主密钥</span>
              <i />
              <span>HKDF 派生 SQLCipher 密钥</span>
              <i />
              <span>Noise XX + 代际 AEAD 同步</span>
            </div>
          </article>

          <article className="surface-card warning-card">
            <AlertTriangle size={20} />
            <h3>边界说明</h3>
            <ul>
              <li>没有恢复码；所有设备丢失后无法恢复保险库。</li>
              <li>撤销设备不会删除它已持有的旧副本。</li>
              <li>Windows 剪贴板历史可能保留复制过的凭据。</li>
              <li>浏览器或第三方工具无法读取加密数据库中的凭据。</li>
            </ul>
          </article>

          <div className="settings-version">
            <span>AnyTips Desktop</span>
            <span>v0.1.0 · Windows</span>
          </div>
        </aside>
      </div>

      <Modal
        open={resetOpen}
        title="清空本机保险库？"
        description="该操作会永久删除本机记录和保险库密钥材料，只保留设备标识与 Noise 身份。"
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
            如果本机仍有未同步到其他电脑的修改，请先返回记录页并让其他设备在线完成同步。
          </p>
        </div>
        <form className="settings-form" onSubmit={(event) => { event.preventDefault(); void resetVault(); }}>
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

