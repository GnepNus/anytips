import { FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowDown,
  ArrowUp,
  Check,
  Clipboard,
  Clock3,
  Copy,
  Eye,
  EyeOff,
  Globe2,
  KeyRound,
  LockKeyhole,
  MapPin,
  Plus,
  Search,
  Server,
  ShieldCheck,
  StickyNote,
  X,
} from "lucide-react";
import {
  copyText,
  createItem,
  getItem,
  listItems,
  revealSecret,
  searchItems,
  vaultLock,
} from "../api";
import type {
  FieldInput,
  ItemDetail,
  ItemSummary,
  ItemType,
  SearchHit,
  VaultStatus,
} from "../contracts";
import {
  ITEM_TEMPLATES,
  TEMPLATE_LIST,
  emptyDraft,
  maskSecret,
  primaryValue,
  relativeTime,
  typeLabel,
} from "../templates";
import { BrandMark, TypeIcon } from "./ui";

interface ResultRow {
  item: ItemSummary;
  matchedFields: string[];
  secretMatched: boolean;
}

export function QuickPalette({
  status,
  onLocked,
  onClose,
}: {
  status: VaultStatus;
  onLocked: () => void;
  onClose?: () => void;
}) {
  const [query, setQuery] = useState("");
  const [rows, setRows] = useState<ResultRow[]>([]);
  const [selected, setSelected] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [detail, setDetail] = useState<ItemDetail | null>(null);
  const [creating, setCreating] = useState(false);
  const [visibleSecrets, setVisibleSecrets] = useState<Record<string, string>>({});
  const searchRef = useRef<HTMLInputElement>(null);
  const detailTimers = useRef<Record<string, number>>({});
  const requestSequence = useRef(0);

  const flash = useCallback((message: string) => {
    setNotice(message);
    window.setTimeout(() => setNotice((current) => (current === message ? null : current)), 2200);
  }, []);

  useEffect(() => {
    searchRef.current?.focus();
  }, []);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
    const unlisten = listen<boolean>("quick-open", ({ payload }) => {
      setDetail(null);
      setVisibleSecrets({});
      setQuery("");
      setError(null);
      setNotice(null);
      setCreating(Boolean(payload));
      if (!payload) {
        window.setTimeout(() => searchRef.current?.focus(), 0);
      }
    });
    return () => {
      void unlisten.then((dispose) => dispose());
    };
  }, []);

  useEffect(() => {
    const sequence = ++requestSequence.current;
    setLoading(true);
    setError(null);
    const timer = window.setTimeout(() => {
      const request = query.trim()
        ? searchItems(query.trim()).then((hits: SearchHit[]) =>
            hits.map((hit) => ({
              item: hit.item,
              matchedFields: hit.matchedFields,
              secretMatched: hit.secretMatched,
            })),
          )
        : listItems().then((items) =>
            items.slice(0, 9).map((item) => ({
              item,
              matchedFields: [],
              secretMatched: false,
            })),
          );
      request
        .then((next) => {
          if (sequence !== requestSequence.current) return;
          setRows(next);
          setSelected(0);
        })
        .catch((cause) => {
          if (sequence !== requestSequence.current) return;
          setError(cause instanceof Error ? cause.message : "搜索失败");
          setRows([]);
        })
        .finally(() => {
          if (sequence === requestSequence.current) setLoading(false);
        });
    }, query.trim() ? 150 : 0);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(
    () => () => {
      for (const timer of Object.values(detailTimers.current)) window.clearTimeout(timer);
    },
    [],
  );

  async function copyAndDismiss(text: string, secret: boolean, label: string) {
    try {
      await copyText(text, secret);
      flash(secret ? `${label}已复制，30 秒后尝试清空剪贴板` : `已复制${label}`);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "复制失败");
    }
  }

  async function openSelected(index = selected) {
    const row = rows[index];
    if (!row) return;
    try {
      const next = await getItem(row.item.id);
      setDetail(next);
      setVisibleSecrets({});
      setError(null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法打开记录");
    }
  }

  async function activateSelected(index = selected, forceOpen = false) {
    const row = rows[index];
    if (!row) return;
    if (forceOpen || row.secretMatched) {
      await openSelected(index);
      return;
    }
    try {
      const item = await getItem(row.item.id);
      const main = primaryValue(item);
      if (!main) {
        setDetail(item);
        return;
      }
      await copyAndDismiss(main.value, false, main.label);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法打开记录");
    }
  }

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (creating) return;
      if (detail) {
        if (event.key === "Escape") {
          event.preventDefault();
          setDetail(null);
        }
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        if (query) {
          setQuery("");
        } else {
          onClose?.();
        }
        return;
      }
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSelected((current) => (rows.length ? (current + 1) % rows.length : 0));
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        setSelected((current) => (rows.length ? (current - 1 + rows.length) % rows.length : 0));
      } else if (event.key === "Enter") {
        event.preventDefault();
        void activateSelected(selected, event.ctrlKey || event.metaKey);
      } else if (event.key.toLowerCase() === "n" && event.ctrlKey) {
        event.preventDefault();
        setCreating(true);
        setDetail(null);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [rows, selected, query, detail, creating]);

  async function revealField(fieldId: string) {
    if (!detail) return;
    const field = detail.fields.find((candidate) => candidate.id === fieldId);
    if (!field?.secret) return;
    if (visibleSecrets[fieldId]) {
      setVisibleSecrets((current) => {
        const next = { ...current };
        delete next[fieldId];
        return next;
      });
      return;
    }
    try {
      const value = await revealSecret(detail.id, fieldId);
      setVisibleSecrets((current) => ({ ...current, [fieldId]: value }));
      if (detailTimers.current[fieldId]) window.clearTimeout(detailTimers.current[fieldId]);
      detailTimers.current[fieldId] = window.setTimeout(() => {
        setVisibleSecrets((current) => {
          const next = { ...current };
          delete next[fieldId];
          return next;
        });
      }, 10_000);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法显示凭据");
    }
  }

  async function copyDetailField(fieldId: string) {
    if (!detail) return;
    const field = detail.fields.find((candidate) => candidate.id === fieldId);
    if (!field) return;
    try {
      let value = field.secret ? visibleSecrets[fieldId] : field.value;
      if (field.secret && !value) value = await revealSecret(detail.id, fieldId);
      if (!value) throw new Error("该字段还没有内容");
      await copyAndDismiss(value, field.secret, field.label);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "复制失败");
    }
  }

  async function lockVault() {
    try {
      await vaultLock();
      onLocked();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "锁定失败");
    }
  }

  if (creating) {
    return (
      <main className="quick-window quick-create-page">
        <QuickCapture
          onCancel={() => {
            setCreating(false);
            searchRef.current?.focus();
          }}
          onCreated={(item) => {
            setCreating(false);
            setDetail(item);
            flash("记录已加密保存");
          }}
        />
      </main>
    );
  }

  if (detail) {
    const main = primaryValue(detail);
    return (
      <main className="quick-window quick-detail-page">
        <header className="quick-topbar">
          <BrandMark />
          <div className="quick-topbar-actions">
            <span className="vault-online-dot">
              <span /> {status.deviceName}
            </span>
            <button
              type="button"
              className="icon-button"
              aria-label="返回搜索"
              onClick={() => setDetail(null)}
            >
              <X size={18} />
            </button>
          </div>
        </header>
        <div className="quick-detail-scroll">
          <div className="quick-detail-heading">
            <span className={`type-badge type-${detail.itemType}`}>
              <TypeIcon type={detail.itemType} size={14} />
              {typeLabel(detail.itemType)}
            </span>
            <h1>{detail.title}</h1>
            <div className="quick-detail-meta">
              {detail.tags.map((tag) => (
                <span key={tag}>#{tag}</span>
              ))}
              <small>更新于 {relativeTime(detail.updatedAt)}</small>
            </div>
          </div>
          {error && (
            <div className="inline-error" role="alert">
              {error}
            </div>
          )}
          {main && (
            <button
              type="button"
              className="quick-primary-copy"
              onClick={() => void copyAndDismiss(main.value, false, main.label)}
            >
              <div>
                <small>{main.label}</small>
                <strong>{main.value}</strong>
              </div>
              <span>
                <Copy size={16} /> 复制
              </span>
            </button>
          )}
          <div className="quick-detail-fields">
            {detail.fields.map((field) => {
              const revealed = visibleSecrets[field.id];
              if (!field.hasValue) return null;
              return (
                <div className={`quick-detail-field ${field.secret ? "is-secret" : ""}`} key={field.id}>
                  <div>
                    <small>
                      {field.label}
                      {field.secret && <KeyRound size={12} />}
                    </small>
                    <strong>
                      {field.secret
                        ? revealed
                          ? revealed
                          : maskSecret("")
                        : field.value || "—"}
                    </strong>
                  </div>
                  <div className="quick-field-actions">
                    {field.secret && (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={revealed ? "隐藏凭据" : "显示凭据"}
                        onClick={() => void revealField(field.id)}
                      >
                        {revealed ? <EyeOff size={16} /> : <Eye size={16} />}
                      </button>
                    )}
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`复制${field.label}`}
                      onClick={() => void copyDetailField(field.id)}
                    >
                      <Copy size={16} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
          {detail.body && (
            <div className="quick-detail-body">
              <small>补充说明</small>
              <p>{detail.body}</p>
            </div>
          )}
        </div>
        {notice && (
          <div className="quick-notice">
            <Check size={14} /> {notice}
          </div>
        )}
      </main>
    );
  }

  return (
    <main className="quick-window">
      <header className="quick-topbar">
        <BrandMark />
        <div className="quick-topbar-actions">
          <span className="vault-online-dot">
            <span /> {status.deviceName} · {status.itemCount} 条
          </span>
          <button
            type="button"
            className="quick-capture-button"
            onClick={() => setCreating(true)}
          >
            <Plus size={15} /> 记一条
          </button>
          <button
            type="button"
            className="icon-button"
            title="锁定保险库"
            aria-label="锁定保险库"
            onClick={() => void lockVault()}
          >
            <LockKeyhole size={17} />
          </button>
        </div>
      </header>

      <div className="quick-search-shell">
        <Search size={22} />
        <input
          ref={searchRef}
          autoFocus
          aria-label="快捷搜索"
          placeholder="搜索主机、网址、标签或注意事项…"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {query && (
          <button
            type="button"
            className="quick-clear"
            aria-label="清空搜索"
            onClick={() => setQuery("")}
          >
            <X size={16} />
          </button>
        )}
        <span className="quick-search-hint">Esc 关闭</span>
      </div>

      {error && (
        <div className="quick-error" role="alert">
          {error}
        </div>
      )}

      <div className="quick-section-label">
        <span>{query.trim() ? "匹配结果" : "最近使用"}</span>
        <span>{loading ? "正在查找…" : `${rows.length} 项`}</span>
      </div>

      <div className="quick-results" role="listbox" aria-label="搜索结果">
        {!loading && rows.length === 0 ? (
          <div className="quick-empty">
            <span>
              <Search size={24} />
            </span>
            <strong>{query.trim() ? "没有找到匹配记录" : "还没有记录"}</strong>
            <p>
              {query.trim()
                ? "试试更短的关键词，或直接按 Ctrl+N 记下新信息。"
                : "按 Ctrl+N 快速记下一条，它会被加密保存并同步到其他设备。"}
            </p>
            <button type="button" className="primary-button" onClick={() => setCreating(true)}>
              <Plus size={15} /> 新建第一条记录
            </button>
          </div>
        ) : (
          rows.map((row, index) => {
            const active = selected === index;
            return (
              <button
                type="button"
                role="option"
                aria-selected={active}
                key={row.item.id}
                className={`quick-result ${active ? "is-selected" : ""}`}
                onMouseEnter={() => setSelected(index)}
                onClick={() => void activateSelected(index, false)}
                onDoubleClick={() => void activateSelected(index, true)}
              >
                <span className={`result-type type-${row.item.itemType}`}>
                  <TypeIcon type={row.item.itemType} size={18} />
                </span>
                <span className="quick-result-copy">
                  <strong>
                    {row.item.title}
                    {row.item.pinned && <MapPin size={12} />}
                  </strong>
                  <small>{row.item.preview}</small>
                  <span className="quick-result-tags">
                    {row.item.tags.slice(0, 3).map((tag) => (
                      <em key={tag}>#{tag}</em>
                    ))}
                    {row.secretMatched && (
                      <em className="secret-match">
                        <KeyRound size={11} /> 凭据值匹配 · 打开查看
                      </em>
                    )}
                    {row.matchedFields
                      .filter((field) => field !== "凭据")
                      .slice(0, 2)
                      .map((field) => (
                        <em key={field}>匹配：{field}</em>
                      ))}
                  </span>
                </span>
                <span className="quick-result-side">
                  {row.item.secretCount > 0 && (
                    <span className="secret-count" title="包含加密凭据">
                      <KeyRound size={12} /> {row.item.secretCount}
                    </span>
                  )}
                  <small>
                    <Clock3 size={11} /> {relativeTime(row.item.updatedAt)}
                  </small>
                </span>
                {active && (
                  <span className="quick-result-action">
                    {row.secretMatched ? "打开" : "复制"} <kbd>Enter</kbd>
                  </span>
                )}
              </button>
            );
          })
        )}
      </div>

      <footer className="quick-footer">
        <div className="quick-keys">
          <span>
            <kbd>
              <ArrowUp size={11} />
            </kbd>
            <kbd>
              <ArrowDown size={11} />
            </kbd>
            选择
          </span>
          <span>
            <kbd>Enter</kbd> 复制或打开
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 查看详情
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>N</kbd> 快速记录
          </span>
        </div>
        <div className="quick-local-note">
          <ShieldCheck size={13} /> 内存搜索 · 无明文索引
        </div>
      </footer>
      {notice && (
        <div className="quick-notice">
          <Check size={14} /> {notice}
        </div>
      )}
    </main>
  );
}

function QuickCapture({
  onCancel,
  onCreated,
}: {
  onCancel: () => void;
  onCreated: (item: ItemDetail) => void;
}) {
  const [type, setType] = useState<ItemType>("note");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [tags, setTags] = useState("");
  const [fields, setFields] = useState<FieldInput[]>([]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function chooseType(next: ItemType) {
    setType(next);
    setFields(emptyDraft(next).fields);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!title.trim()) {
      setError("请填写标题");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const item = await createItem({
        itemType: type,
        title: title.trim(),
        body,
        tags: tags
          .split(/[,，]/)
          .map((tag) => tag.trim())
          .filter(Boolean),
        pinned: false,
        fields: fields.filter(
          (field) =>
            field.label.trim() && (!field.secret || Boolean(field.value?.trim())),
        ),
      });
      onCreated(item);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "保存失败");
    } finally {
      setSaving(false);
    }
  }

  return (
    <form className="quick-capture-form" onSubmit={submit}>
      <header className="quick-capture-header">
        <div>
          <span className="eyebrow">QUICK CAPTURE</span>
          <h1>快速记一条</h1>
        </div>
        <button type="button" className="icon-button" aria-label="取消" onClick={onCancel}>
          <X size={18} />
        </button>
      </header>
      {error && <div className="inline-error">{error}</div>}
      <div className="capture-type-switch">
        {TEMPLATE_LIST.map((template) => (
          <button
            type="button"
            key={template.type}
            className={type === template.type ? "is-active" : ""}
            onClick={() => chooseType(template.type)}
          >
            {template.type === "note" ? (
              <StickyNote size={15} />
            ) : template.type === "host" ? (
              <Server size={15} />
            ) : (
              <Globe2 size={15} />
            )}
            {template.label}
          </button>
        ))}
      </div>
      <label>
        <span>标题</span>
        <input
          autoFocus
          className="text-input prominent"
          type="text"
          placeholder={`给这条${ITEM_TEMPLATES[type].shortLabel}起个标题`}
          value={title}
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      {fields.length > 0 && (
        <div className="capture-fields">
          {fields.map((field, index) => (
            <label key={`${field.label}-${index}`}>
              <span>
                {field.label}
                {field.secret && <KeyRound size={12} />}
              </span>
              <input
                className="text-input"
                type={field.secret ? "password" : "text"}
                autoComplete="new-password"
                placeholder={field.secret ? "加密保存，可留空" : field.label}
                value={field.value ?? ""}
                onChange={(event) =>
                  setFields((current) =>
                    current.map((candidate, candidateIndex) =>
                      candidateIndex === index
                        ? { ...candidate, value: event.target.value }
                        : candidate,
                    ),
                  )
                }
              />
            </label>
          ))}
        </div>
      )}
      <label>
        <span>标签</span>
        <input
          className="text-input"
          type="text"
          placeholder="用逗号分隔，例如 内网，生产"
          value={tags}
          onChange={(event) => setTags(event.target.value)}
        />
      </label>
      <label>
        <span>补充说明</span>
        <textarea
          className="text-input"
          rows={5}
          placeholder="写下令你日后少走弯路的上下文…"
          value={body}
          onChange={(event) => setBody(event.target.value)}
        />
      </label>
      <div className="quick-capture-actions">
        <span>
          <ShieldCheck size={14} /> 保存后立即整库加密
        </span>
        <div>
          <button type="button" className="secondary-button" onClick={onCancel}>
            取消
          </button>
          <button type="submit" className="primary-button" disabled={saving}>
            <Clipboard size={15} />
            {saving ? "加密保存中…" : "保存记录"}
          </button>
        </div>
      </div>
    </form>
  );
}

export type { ItemType };

