import { useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, Eye, EyeOff, GitMerge } from "lucide-react";
import { listConflicts, resolveConflict } from "../api";
import type { ConflictInfo } from "../contracts";
import { Modal } from "./ui";

export function ConflictDialog({
  open,
  itemId,
  onClose,
  onResolved,
}: {
  open: boolean;
  itemId?: string | null;
  onClose: () => void;
  onResolved: () => void;
}) {
  const [conflicts, setConflicts] = useState<ConflictInfo[]>([]);
  const [selected, setSelected] = useState<Record<string, number>>({});
  const [revealed, setRevealed] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(false);
  const [resolving, setResolving] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setLoading(true);
    setError(null);
    listConflicts()
      .then((items) => {
        setConflicts(itemId ? items.filter((conflict) => conflict.itemId === itemId) : items);
        setSelected({});
        setRevealed({});
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : "无法读取冲突"))
      .finally(() => setLoading(false));
  }, [open, itemId]);

  async function resolve(conflict: ConflictInfo) {
    const key = `${conflict.itemId}:${conflict.fieldId}`;
    const index = selected[key];
    if (index === undefined) {
      setError("请先选择一个要保留的版本");
      return;
    }
    setResolving(key);
    setError(null);
    try {
      await resolveConflict(conflict.itemId, conflict.fieldId, index);
      setConflicts((current) =>
        current.filter(
          (candidate) =>
            candidate.itemId !== conflict.itemId || candidate.fieldId !== conflict.fieldId,
        ),
      );
      onResolved();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "冲突处理失败");
    } finally {
      setResolving(null);
    }
  }

  return (
    <Modal
      open={open}
      title="处理设备间冲突"
      description="两块设备在离线时修改了同一字段。所有版本仍被保留，需要你明确决定采用哪一个。"
      onClose={onClose}
      width="720px"
    >
      {error && (
        <div className="inline-error" role="alert">
          <AlertTriangle size={15} />
          <span>{error}</span>
        </div>
      )}
      {loading ? (
        <div className="loading-state">正在查找冲突…</div>
      ) : conflicts.length === 0 ? (
        <div className="conflict-empty">
          <CheckCircle2 size={28} />
          <strong>没有待处理的冲突</strong>
          <p>当前设备上的所有字段都只有一份有效版本。</p>
        </div>
      ) : (
        <div className="conflict-list">
          {conflicts.map((conflict) => {
            const key = `${conflict.itemId}:${conflict.fieldId}`;
            const visible = revealed[key] ?? !conflict.secret;
            return (
              <article className="conflict-card" key={key}>
                <header>
                  <div>
                    <span className="conflict-field">{conflict.fieldLabel}</span>
                    <small>
                      {conflict.values.length} 个并发版本
                      {conflict.secret ? " · 敏感字段需明确选择" : ""}
                    </small>
                  </div>
                  {conflict.secret && (
                    <button
                      type="button"
                      className="secondary-button compact"
                      onClick={() =>
                        setRevealed((current) => ({ ...current, [key]: !visible }))
                      }
                    >
                      {visible ? <EyeOff size={14} /> : <Eye size={14} />}
                      {visible ? "隐藏" : "显示候选值"}
                    </button>
                  )}
                </header>
                <div className="conflict-options">
                  {conflict.values.map((candidate, index) => {
                    const text = visible
                      ? candidate.value || "（空值）"
                      : "••••••••••••••••";
                    return (
                      <label
                        className={`conflict-option ${selected[key] === index ? "is-selected" : ""}`}
                        key={`${candidate.deviceId}:${candidate.updatedAt}:${index}`}
                      >
                        <input
                          type="radio"
                          name={key}
                          checked={selected[key] === index}
                          onChange={() =>
                            setSelected((current) => ({ ...current, [key]: index }))
                          }
                        />
                        <div>
                          <span className="conflict-value">{text}</span>
                          <small>
                            来自 {candidate.deviceId.slice(0, 8)} ·{" "}
                            {new Date(candidate.updatedAt).toLocaleString("zh-CN")}
                          </small>
                        </div>
                      </label>
                    );
                  })}
                </div>
                <div className="conflict-card-actions">
                  <button
                    type="button"
                    className="primary-button compact"
                    disabled={resolving === key}
                    onClick={() => resolve(conflict)}
                  >
                    <GitMerge size={15} />
                    {resolving === key ? "正在保存…" : "采用所选版本"}
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </Modal>
  );
}

