import { FormEvent, useMemo, useState } from "react";
import {
  ArrowRight,
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Link2,
  LoaderCircle,
  LockKeyhole,
  Monitor,
  Network,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import { syncJoinOffer, vaultInit, vaultStatus, vaultUnlock } from "../api";
import type { VaultStatus } from "../contracts";
import { BrandMark, ErrorBanner } from "./ui";

function passwordScore(password: string): number {
  let score = 0;
  if (password.length >= 10) score += 1;
  if (password.length >= 14) score += 1;
  if (/[a-z]/i.test(password) && /\d/.test(password)) score += 1;
  if (/[^a-zA-Z0-9]/.test(password)) score += 1;
  return score;
}

export function AuthScreen({
  status,
  onReady,
}: {
  status: VaultStatus;
  onReady: (status: VaultStatus) => void;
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
  const [joinedNotice, setJoinedNotice] = useState(false);

  const score = useMemo(() => passwordScore(password), [password]);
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
      setJoinedNotice(true);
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
          <span className="eyebrow">
            <span className="eyebrow-dot" />
            {initializing ? "LOCAL-FIRST VAULT" : "WELCOME BACK"}
          </span>
          <h1>
            零散信息，
            <br />
            随时想得起来。
          </h1>
          <p>
            主机、网址与重要注意事项，都安静地保存在这台电脑上。需要时，一个快捷键就能找到并复制。
          </p>
        </div>

        <div className="auth-feature-grid">
          <div className="auth-feature">
            <span>
              <ShieldCheck size={18} />
            </span>
            <div>
              <strong>整库静态加密</strong>
              <small>SQLCipher + Argon2id，不落明文搜索索引</small>
            </div>
          </div>
          <div className="auth-feature">
            <span>
              <Network size={18} />
            </span>
            <div>
              <strong>局域网自有同步</strong>
              <small>点对点发现，无云端账号与中心服务器</small>
            </div>
          </div>
          <div className="auth-feature">
            <span>
              <KeyRound size={18} />
            </span>
            <div>
              <strong>凭据按需显露</strong>
              <small>默认掩码，敏感字段不会出现在列表缓存</small>
            </div>
          </div>
        </div>

        <p className="auth-footnote">
          <LockKeyhole size={14} />
          数据只属于你。没有恢复码，也没有云端后门。
        </p>
      </section>

      <section className="auth-panel-wrap">
        <form className="auth-panel" onSubmit={handleSubmit} data-testid="auth-form">
          <div className="auth-panel-icon">
            {initializing ? <ShieldCheck size={24} /> : <LockKeyhole size={24} />}
          </div>
          <div className="auth-panel-heading">
            <span>{initializing ? "创建你的隐私保险库" : "保险库已锁定"}</span>
            <h2>
              {initializing
                ? "先设置一把主密码"
                : joinedNotice
                  ? "加入成功，现在解锁"
                  : "输入主密码继续"}
            </h2>
            <p>
              {initializing
                ? "所有电脑共用这套密码。密码本身不会上传或同步，只用于本机加密和解锁。"
                : joinedNotice
                  ? "保险库已从已配对电脑安全接收。请输入两台电脑共用的主密码解锁。"
                  : status.vaultId
                    ? `设备 ${status.deviceName} · ${status.itemCount} 条记录`
                    : "请验证你的身份"}
            </p>
          </div>

          {error && <ErrorBanner message={error} />}
          {!initializing && joinedNotice && (
            <div className="join-success-note" role="status">
              <CheckCircle2 size={17} />
              <p>
                <strong>设备配对完成。</strong>
                加密保险库已保存在本机，尚未解锁；请输入共用主密码继续。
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
            <div className="password-meter" aria-label={`密码强度 ${score}/4`}>
              <div className="password-meter-bars">
                {[0, 1, 2, 3].map((index) => (
                  <span
                    key={index}
                    className={index < score ? "is-filled" : ""}
                    data-strength={score}
                  />
                ))}
              </div>
              <small>
                {score <= 1
                  ? "建议混合大小写、数字与符号"
                  : score === 2
                    ? "可以使用，再长一点会更安全"
                    : score === 3
                      ? "强度良好"
                      : "强度很高"}
              </small>
            </div>
          )}

          {initializing && (
            <>
              <label className="form-label" htmlFor="confirm-password">
                再次输入主密码
              </label>
              <input
                id="confirm-password"
                className="text-input"
                type={showPassword ? "text" : "password"}
                autoComplete="new-password"
                placeholder="确认没有输错"
                value={confirmPassword}
                onChange={(event) => setConfirmPassword(event.target.value)}
              />

              <label className="form-label" htmlFor="device-name">
                这台设备叫什么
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

              <div className="security-note">
                <ShieldAlert size={18} />
                <p>
                  <strong>请记住主密码。</strong>
                  没有任何恢复码；如果所有已配对设备都丢失或无法解锁，数据将永久不可恢复。
                </p>
              </div>
            </>
          )}

          <button className="primary-button auth-submit" type="submit" disabled={busy}>
            <span>{busy ? "正在处理…" : initializing ? "创建加密保险库" : "解锁"}</span>
            {!busy && <ArrowRight size={17} />}
          </button>

          {initializing && (
            <div className="auth-checks" aria-label="初始化行为说明">
              <span>
                <CheckCircle2 size={14} /> 密钥仅保存在本机
              </span>
              <span>
                <CheckCircle2 size={14} /> 可稍后配对局域网设备
              </span>
            </div>
          )}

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
                  <span>
                    <strong>从已配对电脑加入</strong>
                    <small>这台电脑已经有 AnyTips 保险库？输入配对码直接接入</small>
                  </span>
                </span>
                <ArrowRight size={15} className={joinOpen ? "is-rotated" : ""} />
              </button>

              {joinOpen && (
                <div className="join-device-body">
                  <p className="join-device-steps">
                    先在另一台<strong>已解锁</strong>的电脑打开“局域网同步”，生成配对邀请；在新电脑输入对方显示的
                    8 位配对码即可完成安全配对。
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
                  <small className="join-device-hint">
                    配对只交换加密后的保险库与密钥包裹，不会发送主密码。若配对失败，请确认两台电脑位于同一局域网且主机端
                    AnyTips 已解锁运行。
                  </small>
                </div>
              )}
            </div>
          )}
        </form>
      </section>
    </main>
  );
}

