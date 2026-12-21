import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowDownToLine,
  ArrowUpFromLine,
  CheckCircle2,
  Clock3,
  Copy,
  KeyRound,
  Laptop,
  LoaderCircle,
  Network,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Unplug,
  Wifi,
  WifiOff,
} from "lucide-react";
import {
  copyText,
  syncNow,
  syncPairOffer,
  syncRevokePeer,
  syncStatus,
} from "../api";
import type { PairingOffer, PeerView, SyncStatus } from "../contracts";
import { Modal } from "./ui";

type Notify = (kind: "success" | "error" | "info", message: string) => void;

const STATE_LABELS: Record<PeerView["state"], string> = {
  offline: "离线",
  discovered: "已发现",
  pairing: "配对中",
  syncing: "同步中",
  online: "在线",
  revoked: "已撤销",
};

export function SyncPanel({ notify, onLock }: { notify: Notify; onLock: () => void }) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [hostOffer, setHostOffer] = useState<PairingOffer | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [revokePeer, setRevokePeer] = useState<PeerView | null>(null);
  const [revoking, setRevoking] = useState(false);
  const [now, setNow] = useState(Date.now());

  async function refresh(silent = false) {
    if (!silent) setLoading(true);
    try {
      const next = await syncStatus();
      setStatus(next);
      setError(next.lastError);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法读取同步状态");
    } finally {
      if (!silent) setLoading(false);
    }
  }

  useEffect(() => {
    void refresh();
    const poll = window.setInterval(() => void refresh(true), 3000);
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => {
      window.clearInterval(poll);
      window.clearInterval(tick);
    };
  }, []);

  useEffect(() => {
    if (hostOffer && now >= hostOffer.expiresAt) {
      setHostOffer(null);
      notify("info", "本次配对码已过期，请重新生成");
    }
  }, [hostOffer, now, notify]);

  const secondsLeft = hostOffer
    ? Math.max(0, Math.ceil((hostOffer.expiresAt - now) / 1000))
    : 0;

  const summary = useMemo(() => {
    const peers = status?.peers ?? [];
    return {
      online: peers.filter((peer) => peer.state === "online" || peer.state === "syncing").length,
      paired: peers.filter((peer) => peer.paired && peer.state !== "revoked").length,
    };
  }, [status]);

  async function createOffer() {
    setError(null);
    setHostOffer(null);
    try {
      const offer = await syncPairOffer();
      setHostOffer(offer);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法生成配对码");
    }
  }

  async function runSync() {
    setSyncing(true);
    setError(null);
    try {
      const reports = await syncNow();
      await refresh(true);
      if (reports.length === 0) {
        notify("info", "当前没有在线的已配对设备");
      } else {
        notify("success", `已完成 ${reports.length} 台设备的同步`);
      }
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "同步失败";
      setError(message);
      notify("error", message);
    } finally {
      setSyncing(false);
    }
  }

  async function confirmRevoke() {
    if (!revokePeer) return;
    setRevoking(true);
    try {
      await syncRevokePeer(revokePeer.deviceId);
      notify("success", `已撤销 ${revokePeer.deviceName || "设备"}；旧副本不会被远程删除`);
      setRevokePeer(null);
      await refresh(true);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "撤销设备失败";
      setError(message);
      notify("error", message);
    } finally {
      setRevoking(false);
    }
  }

  async function copyPairingAddress() {
    const value = hostOffer?.address || status?.listenAddress;
    if (!value) return;
    try {
      await copyText(value, false);
      notify("success", "监听地址已复制");
    } catch (cause) {
      notify("error", cause instanceof Error ? cause.message : "复制失败");
    }
  }

  return (
    <section className="page-panel sync-page">
      <header className="page-heading">
        <div>
          <span className="eyebrow">
            <span className="eyebrow-dot" /> LAN MESH SYNC
          </span>
          <h1>局域网同步</h1>
          <p>设备直接发现并交换加密变更。没有云端账号，也不依赖中心服务器。</p>
        </div>
        <div className="page-heading-actions">
          <button
            type="button"
            className="secondary-button"
            onClick={() => void refresh()}
            disabled={loading}
          >
            <RefreshCw size={15} className={loading ? "spin" : ""} />
            刷新状态
          </button>
          <button
            type="button"
            className="primary-button"
            onClick={runSync}
            disabled={syncing}
          >
            {syncing ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />}
            {syncing ? "正在同步…" : "立即同步"}
          </button>
        </div>
      </header>

      {error && (
        <div className="inline-error" role="alert">
          <AlertTriangle size={16} />
          <span>{error}</span>
        </div>
      )}

      <div className="sync-stat-grid">
        <article className="sync-stat-card">
          <span className="stat-icon is-green">
            {status?.running ? <Wifi size={19} /> : <WifiOff size={19} />}
          </span>
          <div>
            <small>同步服务</small>
            <strong>{status?.running ? "正在监听" : "未启动"}</strong>
            <span>{status?.discovering ? "mDNS 局域网发现已开启" : "仅可手动连接"}</span>
          </div>
        </article>
        <article className="sync-stat-card">
          <span className="stat-icon is-blue">
            <Laptop size={19} />
          </span>
          <div>
            <small>已配对设备</small>
            <strong>{summary.paired} 台</strong>
            <span>{summary.online} 台当前在线</span>
          </div>
        </article>
        <article className="sync-stat-card">
          <span className="stat-icon is-amber">
            <ShieldCheck size={19} />
          </span>
          <div>
            <small>密钥代际</small>
            <strong>第 {status?.vaultEpoch ?? "—"} 代</strong>
            <span>同步帧使用当前代际 AEAD 加密</span>
          </div>
        </article>
      </div>

      <div className="sync-layout">
        <div className="sync-primary-column">
          <article className="surface-card pairing-card">
            <header className="card-heading">
              <span className="card-icon">
                <KeyRound size={19} />
              </span>
              <div>
                <h2>配对一台新电脑</h2>
                <p>
                  已解锁的主机生成邀请，新设备在欢迎页加入；两端同时确认相同的 8
                  位配对码，随后输入共用主密码。
                </p>
              </div>
            </header>
            <div className="join-new-device-guide">
              <span className="guide-icon">
                <ArrowDownToLine size={17} />
              </span>
              <div>
                <strong>加入新设备：先在这里生成邀请</strong>
                <p>
                  在另一台<strong>尚未初始化</strong>的电脑打开 AnyTips，展开欢迎页的“从已配对电脑加入”，输入此页显示的监听地址与
                  8 位配对码。连接建立在新设备的 Noise 安全通道上，新设备随后输入共用主密码。
                </p>
              </div>
            </div>

            <div className="pairing-methods">
              <div className="pairing-method">
                <span className="step-number">1</span>
                <div className="pairing-method-content">
                  <h3>在这台设备上生成邀请</h3>
                  <p>适用于当前设备已经解锁、另一台设备尚未加入保险库。</p>
                  {hostOffer ? (
                    <div className="pairing-code-panel">
                      <div>
                        <small>把以下配对码输入新设备</small>
                        <strong>{hostOffer.code.replace(/^(.{4})(.{4})$/, "$1 $2")}</strong>
                      </div>
                      <div className="pairing-meta">
                        <button
                          type="button"
                          className="copyable-address"
                          onClick={copyPairingAddress}
                          title="复制监听地址"
                        >
                          <span>{hostOffer.address}</span>
                          <Copy size={14} />
                        </button>
                        <span className="expiry">
                          <Clock3 size={13} /> {secondsLeft} 秒后失效
                        </span>
                      </div>
                    </div>
                  ) : (
                    <button type="button" className="secondary-button" onClick={createOffer}>
                      <KeyRound size={15} /> 生成配对邀请
                    </button>
                  )}
                </div>
              </div>

              <div className="pairing-security-note">
                <ShieldAlert size={16} />
                <span>
                  加入另一台电脑只能在<strong>尚未初始化</strong>的欢迎页中操作。已初始化设备不能覆盖本地保险库。
                </span>
              </div>
            </div>

            <div className="pairing-security-note">
              <ShieldAlert size={16} />
              <span>
                监听地址：{status?.listenAddress || "尚未开始监听"}。仅接受已认证的 Noise
                连接；配对码 5 分钟后失效，仅可使用一次。
              </span>
            </div>
          </article>

          <article className="surface-card">
            <header className="card-heading">
              <span className="card-icon">
                <Network size={19} />
              </span>
              <div>
                <h2>已配对设备</h2>
                <p>同一局域网内的已配对设备会自动发现并交换加密快照，由 CRDT 合并并发修改。</p>
              </div>
            </header>
            {!status || status.peers.length === 0 ? (
              <div className="peer-empty">
                <span>
                  <Laptop size={24} />
                </span>
                <strong>还没有其他设备</strong>
                <p>在上方生成配对邀请，然后在另一台电脑输入地址和配对码。</p>
              </div>
            ) : (
              <div className="peer-list">
                {status.peers.map((peer) => (
                  <div className="peer-row" key={peer.deviceId}>
                    <span className={`peer-device-icon state-${peer.state}`}>
                      <Laptop size={19} />
                    </span>
                    <div className="peer-main">
                      <strong>{peer.deviceName || "未命名设备"}</strong>
                      <span>
                        {peer.address || "等待局域网发现"} · {peer.deviceId.slice(0, 8)}
                      </span>
                      {peer.error && <em>{peer.error}</em>}
                    </div>
                    <div className="peer-state">
                      <span className={`state-dot state-${peer.state}`} />
                      {STATE_LABELS[peer.state]}
                    </div>
                    <div className="peer-sync-time">
                      {peer.lastSyncAt
                        ? new Date(peer.lastSyncAt).toLocaleTimeString("zh-CN", {
                            hour: "2-digit",
                            minute: "2-digit",
                          })
                        : "从未同步"}
                    </div>
                    <button
                      type="button"
                      className="icon-button danger-hover"
                      aria-label={`撤销 ${peer.deviceName || "设备"}`}
                      title="撤销设备"
                      disabled={!peer.paired || peer.state === "revoked"}
                      onClick={() => setRevokePeer(peer)}
                    >
                      <Unplug size={16} />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </article>
        </div>

        <aside className="sync-side-column">
          <article className="surface-card security-card">
            <div className="security-card-top">
              <ShieldCheck size={24} />
              <span>SYNC SAFETY</span>
            </div>
            <h2>同步前后，密钥都不离机</h2>
            <ul>
              <li>
                <CheckCircle2 size={15} /> 连接先经过 Noise XX 握手与双向密钥固定
              </li>
              <li>
                <CheckCircle2 size={15} /> 同步帧使用当前代际密钥独立加密
              </li>
              <li>
                <CheckCircle2 size={15} /> 同一字段的并发修改不会静默覆盖
              </li>
              <li>
                <CheckCircle2 size={15} /> 锁库后立即停止监听并清除内存密钥
              </li>
            </ul>
            <div className="security-card-warning">
              <AlertTriangle size={16} />
              <p>
                撤销设备后，它已有的旧副本无法被远程擦除。请同时轮换其中保存过的凭据，或使用“压缩并轮换密钥”清理历史。
              </p>
            </div>
          </article>

          <article className="surface-card quick-facts">
            <h3>当前同步边界</h3>
            <dl>
              <div>
                <dt>传输方式</dt>
                <dd>TCP · Noise XX</dd>
              </div>
              <div>
                <dt>数据合并</dt>
                <dd>Automerge CRDT</dd>
              </div>
              <div>
                <dt>运行条件</dt>
                <dd>设备解锁并运行</dd>
              </div>
              <div>
                <dt>网络范围</dt>
                <dd>专用网络 / 同网段</dd>
              </div>
            </dl>
            <button type="button" className="text-button" onClick={onLock}>
              <ArrowUpFromLine size={14} /> 返回并锁定保险库
            </button>
          </article>
        </aside>
      </div>

      <Modal
        open={Boolean(revokePeer)}
        title="撤销这台设备？"
        description="撤销后，此设备无法再与本机建立新的同步连接。"
        onClose={() => !revoking && setRevokePeer(null)}
        width="460px"
      >
        <div className="danger-callout">
          <AlertTriangle size={18} />
          <p>
            <strong>{revokePeer?.deviceName || "该设备"}</strong>
            已经持有的旧数据不会被远程删除。请在撤销后到“保险库设置”中压缩并轮换密钥，或直接修改主密码；
            若有凭据只保存在那里，也应尽快更换。
          </p>
        </div>
        <div className="modal-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={revoking}
            onClick={() => setRevokePeer(null)}
          >
            取消
          </button>
          <button
            type="button"
            className="danger-button"
            disabled={revoking}
            onClick={confirmRevoke}
          >
            <Unplug size={15} />
            {revoking ? "正在撤销…" : "确认撤销设备"}
          </button>
        </div>
      </Modal>
    </section>
  );
}

