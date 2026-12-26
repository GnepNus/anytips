import { FormEvent, useState } from "react";
import {
  ArrowRight,
  CheckCircle2,
  Eye,
  EyeOff,
  Link2,
  LoaderCircle,
  Monitor,
  ShieldAlert,
} from "lucide-react";
import { syncJoinOffer, vaultInit, vaultStatus, vaultUnlock } from "../api";
import type { VaultStatus } from "../contracts";
import { BrandMark, ErrorBanner } from "./ui";

export function AuthScreen({
  status,
  onReady,
  joinedFromMerge = false,
}: {
  status: VaultStatus;
  onReady: (status: VaultStatus) => void;
  /** True when this device just joined another vault from the sync page. */
  joinedFromMerge?: boolean;
}) {
  const initializing = !status.initialized;
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [deviceName, setDeviceName] = useState(status.deviceName || "我的电脑");
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [joinOpen, setJoinOpen] = useState(false);
  const [joinAddress, setJoinAddress] = useState("");
  const [joinCode, setJoinCode] = useState("");
  const [joinBusy, setJoinBusy] = useState(false);
  const [joinError, setJoinError] = useState<string | null>(null);
  const [joinNotice, setJoinNotice] = useState<"pair" | "merge" | null>(
    joinedFromMerge ? "merge" : null,
  );

  const strongEnough = password.length >= 10;

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (initializing) {
      if (!strongEnough) {
        setError("主密码至少需要 10 个字符");
        return;
      }
      if (password !== confirmPassword) {
        setError("两次输入的主密码不一致");
        return;
      }
      if (!deviceName.trim()) {
        setError("请填写这台设备的名称");
        return;
      }
    } else if (!password) {
      setError("请输入主密码");
      return;
    }

    setBusy(true);
    try {
      const next = initializing
        ? await vaultInit(password, deviceName.trim())
        : await vaultUnlock(password);
      setPassword("");
      setConfirmPassword("");
      onReady(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法打开保险库");
    } finally {
      setBusy(false);
    }
  }

  async function joinFromPairedDevice() {
    setJoinError(null);
    const address = joinAddress.trim();
    if (!address) {
      setJoinError("请输入另一台电脑显示的地址，例如 192.168.1.20:48765");
      return;
    }
    if (!/^(\[[0-9a-fA-F:]+\]|[^:\s]+):\d{1,5}$/.test(address)) {
      setJoinError("地址格式应为 IP:端口，例如 192.168.1.20:48765");
      return;
    }
    if (!/^[2-9A-HJ-NP-Z]{8}$/i.test(joinCode.trim())) {
      setJoinError("配对码应为 8 位字母数字（不含 0、1、I、O）");
      return;
    }

    setJoinBusy(true);
    try {
      await syncJoinOffer(address, joinCode.trim());
      const nextStatus = await vaultStatus();
      if (!nextStatus.initialized) {
        throw new Error("配对请求未完成，或另一台电脑尚未确认。请重新生成配对码后再试。");
      }
      setJoinNotice("pair");
      setJoinOpen(false);
      setJoinAddress("");
      setJoinCode("");
      setPassword("");
      setConfirmPassword("");
      onReady(nextStatus);
    } catch (cause) {
      setJoinError(cause instanceof Error ? cause.message : "从已配对电脑加入失败");
    } finally {
      setJoinBusy(false);
    }
  }

  return (
    <main className="auth-screen">
      <div className="auth-atmosphere" aria-hidden="true">
        <span className="auth-orb auth-orb-one" />
        <span className="auth-orb auth-orb-two" />
        <span className="auth-grid" />
      </div>

      <section className="auth-story">
        <BrandMark />
        <div className="auth-story-copy">
          <h1>
            零散信息，
            <br />
            随时想得起来。
          </h1>
        </div>
      </section>

      <section className="auth-panel-wrap">
        <form className="auth-panel" onSubmit={handleSubmit} data-testid="auth-form">
          <div className="auth-panel-heading">
            <h2>{initializing ? "设置主密码" : "解锁"}</h2>
            {initializing ? (
              <p>至少 10 个字符，忘记后无法找回</p>
            ) : status.vaultId ? (
              <p>
                {status.deviceName} · {status.itemCount} 条记录
              </p>
            ) : null}
          </div>

          {error && <ErrorBanner message={error} />}
          {!initializing && joinNotice && (
            <div className="join-success-note" role="status">
              <CheckCircle2 size={17} />
              <p>
                {joinNotice === "merge"
                  ? "加入成功，请输入该保险库的主密码解锁。本机原有记录已合并。"
                  : "加入成功，请输入共用主密码解锁。"}
              </p>
            </div>
          )}

          <label className="form-label" htmlFor="master-password">
            主密码
          </label>
          <div className="input-with-action">
            <input
              id="master-password"
              className="text-input prominent"
              type={showPassword ? "text" : "password"}
              autoFocus
              autoComplete={initializing ? "new-password" : "current-password"}
              placeholder={initializing ? "至少 10 个字符" : "输入主密码"}
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
            <button
              type="button"
              className="input-action"
              aria-label={showPassword ? "隐藏主密码" : "显示主密码"}
              onClick={() => setShowPassword((value) => !value)}
            >
              {showPassword ? <EyeOff size={17} /> : <Eye size={17} />}
            </button>
          </div>

          {initializing && (
            <>
              <label className="form-label" htmlFor="confirm-password">
                确认主密码
              </label>
              <input
                id="confirm-password"
                className="text-input"
                type={showPassword ? "text" : "password"}
                autoComplete="new-password"
                placeholder="再次输入主密码"
                value={confirmPassword}
                onChange={(event) => setConfirmPassword(event.target.value)}
              />

              <label className="form-label" htmlFor="device-name">
                设备名
              </label>
              <div className="input-with-icon">
                <Monitor size={16} />
                <input
                  id="device-name"
                  className="text-input"
                  type="text"
                  maxLength={40}
                  value={deviceName}
                  onChange={(event) => setDeviceName(event.target.value)}
                />
              </div>
            </>
          )}

          <button className="primary-button auth-submit" type="submit" disabled={busy}>
            <span>{busy ? "正在处理…" : initializing ? "创建保险库" : "解锁"}</span>
            {!busy && <ArrowRight size={17} />}
          </button>

          {initializing && (
            <div className={`join-device-panel ${joinOpen ? "is-open" : ""}`}>
              <button
                type="button"
                className="join-device-toggle"
                aria-expanded={joinOpen}
                onClick={() => {
                  setJoinOpen((value) => !value);
                  setJoinError(null);
                }}
              >
                <span>
                  <Link2 size={16} />
                  <strong>从已配对电脑加入</strong>
                </span>
                <ArrowRight size={15} className={joinOpen ? "is-rotated" : ""} />
              </button>

              {joinOpen && (
                <div className="join-device-body">
                  <p className="join-device-steps">
                    先在已解锁的电脑打开局域网同步，生成配对码。
                  </p>
                  {joinError && (
                    <div className="inline-error" role="alert">
                      <ShieldAlert size={15} />
                      <span>{joinError}</span>
                    </div>
                  )}
                  <label className="form-label" htmlFor="join-address">
                    主机地址
                  </label>
                  <input
                    id="join-address"
                    className="text-input"
                    type="text"
                    inputMode="url"
                    autoComplete="off"
                    placeholder="192.168.1.20:48765"
                    value={joinAddress}
                    disabled={joinBusy}
                    onChange={(event) => setJoinAddress(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        void joinFromPairedDevice();
                      }
                    }}
                  />
                  <label className="form-label" htmlFor="join-code">
                    8 位配对码
                  </label>
                  <input
                    id="join-code"
                    className="text-input join-code-input"
                    type="text"
                    inputMode="text"
                    autoComplete="one-time-code"
                    maxLength={8}
                    placeholder="ABCD2345"
                    value={joinCode}
                    disabled={joinBusy}
                    onChange={(event) =>
                      setJoinCode(
                        event.target.value
                          .toUpperCase()
                          .replace(/[^2-9A-HJ-NP-Z]/g, "")
                          .slice(0, 8),
                      )
                    }
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        void joinFromPairedDevice();
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="primary-button join-device-submit"
                    disabled={joinBusy}
                    onClick={() => void joinFromPairedDevice()}
                  >
                    {joinBusy ? (
                      <LoaderCircle size={16} className="spin" />
                    ) : (
                      <Link2 size={16} />
                    )}
                    {joinBusy ? "正在向主机核对配对码…" : "核对并加入保险库"}
                  </button>
                </div>
              )}
            </div>
          )}
        </form>
      </section>
    </main>
  );
}
