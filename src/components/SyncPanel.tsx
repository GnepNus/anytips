import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowDownToLine,
  Clock3,
  Copy,
  KeyRound,
  Laptop,
  Link2,
  LoaderCircle,
  Network,
  RefreshCw,
  Unplug,
} from "lucide-react";
import {
  copyText,
  syncJoinOffer,
  syncNow,
  syncPairOffer,
  syncRevokePeer,
  syncStatus,
  syncUpdatePeerAddress,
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

const ADDRESS_PATTERN = /^(\[[0-9a-fA-F:]+\]|[^:\s]+):\d{1,5}$/;
const PAIRING_CODE_PATTERN = /^[2-9A-HJ-NP-Z]{8}$/i;

export function SyncPanel({
  notify,
  onJoined,
  itemCount,
}: {
  notify: Notify;
  onJoined: () => void;
  itemCount: number;
}) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hostOffer, setHostOffer] = useState<PairingOffer | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [revokePeer, setRevokePeer] = useState<PeerView | null>(null);
  const [revoking, setRevoking] = useState(false);
  const [editPeer, setEditPeer] = useState<PeerView | null>(null);
  const [editAddress, setEditAddress] = useState("");
  const [editError, setEditError] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [joinAddress, setJoinAddress] = useState("");
  const [joinCode, setJoinCode] = useState("");
  const [joinConfirm, setJoinConfirm] = useState(false);
  const [joinBusy, setJoinBusy] = useState(false);
  const [joinError, setJoinError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());

  async function refresh() {
    try {
      const next = await syncStatus();
      setStatus(next);
      setError(next.lastError);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法读取同步状态");
    }
  }

  useEffect(() => {
    void refresh();
    const poll = window.setInterval(() => void refresh(), 3000);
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
      await refresh();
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

  function openAddressEditor(peer: PeerView) {
    setEditPeer(peer);
    setEditAddress(peer.address ?? "");
    setEditError(null);
  }

  async function confirmAddressUpdate() {
    if (!editPeer) return;
    setEditError(null);
    const address = editAddress.trim();
    if (!address) {
      setEditError("请输入另一台电脑显示的监听地址，例如 192.168.1.20:48765");
      return;
    }
    if (!/^(\[[0-9a-fA-F:]+\]|[^:\s]+):\d{1,5}$/.test(address)) {
      setEditError("地址格式应为 IP:端口，例如 192.168.1.20:48765");
      return;
    }
    setConnecting(true);
    try {
      await syncUpdatePeerAddress(editPeer.deviceId, address);
      notify("success", `已重新连接 ${editPeer.deviceName || "设备"} 并完成同步`);
      setEditPeer(null);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "更新地址失败";
      setEditError(message);
      notify("error", message);
    } finally {
      setConnecting(false);
      // The backend keeps the entered address even when the attempt failed,
      // so refresh either way to show the latest peer state.
      await refresh();
    }
  }

  function submitJoinForm() {
    setJoinError(null);
    const address = joinAddress.trim();
    if (!address) {
      setJoinError("请输入另一台电脑显示的地址，例如 192.168.1.20:48765");
      return;
    }
    if (!ADDRESS_PATTERN.test(address)) {
      setJoinError("地址格式应为 IP:端口，例如 192.168.1.20:48765");
      return;
    }
    if (!PAIRING_CODE_PATTERN.test(joinCode.trim())) {
      setJoinError("配对码应为 8 位字母数字（不含 0、1、I、O）");
      return;
    }
    setJoinConfirm(true);
  }

  async function confirmJoin() {
    setJoinError(null);
    setJoinBusy(true);
    try {
      await syncJoinOffer(joinAddress.trim(), joinCode.trim());
      setJoinConfirm(false);
      setJoinAddress("");
      setJoinCode("");
      notify("success", "已加入另一台电脑的保险库，请输入对方的主密码解锁");
      onJoined();
    } catch (cause) {
      setJoinError(cause instanceof Error ? cause.message : "加入另一台电脑失败");
    } finally {
      setJoinBusy(false);
    }
  }

  async function confirmRevoke() {
    if (!revokePeer) return;
    setRevoking(true);
    try {
      await syncRevokePeer(revokePeer.deviceId);
      notify("success", `已撤销 ${revokePeer.deviceName || "设备"}；旧副本不会被远程删除`);
      setRevokePeer(null);
      await refresh();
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
        <h1>局域网同步</h1>
        <div className="page-heading-actions">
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

      <p className="sync-status-line">
        本机监听：{status?.listenAddress || "未监听"} · 已配对 {summary.paired} 台 · 在线{" "}
        {summary.online} 台
      </p>

      {error && (
        <div className="inline-error" role="alert">
          <AlertTriangle size={16} />
          <span>{error}</span>
        </div>
      )}

      <div className="sync-primary-column">
        <article className="surface-card pairing-card">
          <header className="card-heading">
            <span className="card-icon">
              <KeyRound size={19} />
            </span>
            <h2>配对设备</h2>
          </header>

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

          <div className="pairing-divider">
            <span>或者，从另一台电脑加入</span>
          </div>

          <p className="pairing-join-note">合并本机 {itemCount} 条记录后加入对方保险库</p>
          <form
            className="join-grid"
            onSubmit={(event) => {
              event.preventDefault();
              submitJoinForm();
            }}
          >
            <label>
              <span>主机地址</span>
              <input
                className="text-input"
                type="text"
                inputMode="url"
                autoComplete="off"
                placeholder="192.168.1.20:48765"
                value={joinAddress}
                disabled={joinBusy}
                onChange={(event) => setJoinAddress(event.target.value)}
              />
            </label>
            <label>
              <span>8 位配对码</span>
              <input
                className="text-input code-input"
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
              />
            </label>
            <button
              type="submit"
              className="secondary-button join-button"
              disabled={joinBusy}
            >
              <ArrowDownToLine size={15} /> 加入并合并
            </button>
          </form>
          {joinError && !joinConfirm && (
            <div className="inline-error" role="alert">
              <AlertTriangle size={15} />
              <span>{joinError}</span>
            </div>
          )}
        </article>

        <article className="surface-card">
          <header className="card-heading">
            <span className="card-icon">
              <Network size={19} />
            </span>
            <h2>已配对设备</h2>
          </header>
          {!status || status.peers.length === 0 ? (
            <div className="peer-empty">
              <span>
                <Laptop size={24} />
              </span>
              <strong>还没有其他设备</strong>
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
                    className="text-button peer-address-button"
                    aria-label={`修改 ${peer.deviceName || "设备"} 的连接地址`}
                    title="手动更新监听地址并重连"
                    disabled={!peer.paired || peer.state === "revoked"}
                    onClick={() => openAddressEditor(peer)}
                  >
                    <Link2 size={13} /> 改地址
                  </button>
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

      <Modal
        open={joinConfirm}
        title="加入另一台电脑的保险库？"
        onClose={() => {
          if (joinBusy) return;
          setJoinConfirm(false);
          setJoinError(null);
        }}
        width="460px"
      >
        <div className="danger-callout">
          <AlertTriangle size={18} />
          <p>
            <strong>确认要合并本机记录吗？</strong>
            本机现有的 {itemCount} 条记录会合并到对方保险库；加入后需要用对方的主密码解锁，本机原主密码作废；本机原先配对的设备会失效，需要重新配对。
          </p>
        </div>
        {joinError && (
          <div className="inline-error" role="alert">
            <AlertTriangle size={15} />
            <span>{joinError}</span>
          </div>
        )}
        <div className="modal-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={joinBusy}
            onClick={() => {
              setJoinConfirm(false);
              setJoinError(null);
            }}
          >
            取消
          </button>
          <button
            type="button"
            className="primary-button"
            disabled={joinBusy}
            onClick={() => void confirmJoin()}
          >
            {joinBusy ? (
              <LoaderCircle size={15} className="spin" />
            ) : (
              <ArrowDownToLine size={15} />
            )}
            {joinBusy ? "正在加入…" : "确认加入"}
          </button>
        </div>
      </Modal>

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

      <Modal
        open={Boolean(editPeer)}
        title="更新连接地址"
        description="填写对方“局域网同步”页显示的监听地址，保存后立即重连。"
        onClose={() => !connecting && setEditPeer(null)}
        width="420px"
      >
        <form
          className="settings-form"
          onSubmit={(event) => {
            event.preventDefault();
            void confirmAddressUpdate();
          }}
        >
          {editError && (
            <div className="inline-error" role="alert">
              <AlertTriangle size={15} />
              <span>{editError}</span>
            </div>
          )}
          <label>
            <span>{editPeer?.deviceName || "对方设备"} · 监听地址</span>
            <input
              className="text-input"
              type="text"
              placeholder="192.168.1.20:48765"
              aria-label="监听地址"
              value={editAddress}
              disabled={connecting}
              autoFocus
              onChange={(event) => setEditAddress(event.target.value)}
            />
          </label>
          <div className="modal-actions">
            <button
              type="submit"
              className="primary-button"
              disabled={connecting || !editAddress.trim()}
            >
              {connecting ? <LoaderCircle size={16} className="spin" /> : <Link2 size={15} />}
              {connecting ? "正在连接…" : "保存并重连"}
            </button>
          </div>
        </form>
      </Modal>
    </section>
  );
}

