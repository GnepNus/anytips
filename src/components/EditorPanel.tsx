import { FormEvent, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  Clipboard,
  Eye,
  EyeOff,
  FileKey2,
  Globe2,
  KeyRound,
  Lock,
  MapPin,
  Pencil,
  Plus,
  Save,
  Server,
  StickyNote,
  Trash2,
  X,
} from "lucide-react";
import type { FieldInput, ItemDetail, ItemInput, ItemType } from "../contracts";
import { revealSecret } from "../api";
import {
  ITEM_TEMPLATES,
  TEMPLATE_LIST,
  formatTags,
  normalizeInput,
  parseTags,
  primaryValue,
  typeLabel,
} from "../templates";
import { Modal, TypeIcon } from "./ui";

interface DraftField {
  key: string;
  id?: string;
  label: string;
  value: string;
  secret: boolean;
  hasValue: boolean;
}

interface Draft {
  itemType: ItemType;
  title: string;
  body: string;
  tagsText: string;
  pinned: boolean;
  fields: DraftField[];
}

function makeKey(): string {
  return `draft-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

function fromItem(item: ItemDetail): Draft {
  return {
    itemType: item.itemType,
    title: item.title,
    body: item.body,
    tagsText: formatTags(item.tags),
    pinned: item.pinned,
    fields: item.fields.map((field) => ({
      key: field.id,
      id: field.id,
      label: field.label,
      value: field.secret ? "" : (field.value ?? ""),
      secret: field.secret,
      hasValue: field.hasValue,
    })),
  };
}

function fromInput(input: ItemInput): Draft {
  return {
    itemType: input.itemType,
    title: input.title,
    body: input.body,
    tagsText: formatTags(input.tags),
    pinned: input.pinned,
    fields: input.fields.map((field) => ({
      key: field.id ?? makeKey(),
      id: field.id,
      label: field.label,
      value: field.value ?? "",
      secret: field.secret,
      hasValue: Boolean(field.value),
    })),
  };
}

function toInput(draft: Draft): ItemInput {
  const fields: FieldInput[] = draft.fields.map((field) => ({
    id: field.id,
    label: field.label,
    value:
      field.secret && field.id && field.hasValue && field.value === ""
        ? undefined
        : field.value,
    secret: field.secret,
  }));
  return normalizeInput({
    itemType: draft.itemType,
    title: draft.title,
    body: draft.body,
    tags: parseTags(draft.tagsText),
    pinned: draft.pinned,
    fields,
  });
}

interface EditorPanelProps {
  item: ItemDetail | null;
  draftInput?: ItemInput | null;
  draftToken: number;
  onSave: (input: ItemInput, existingId: string | null) => Promise<ItemDetail>;
  onDelete: (id: string) => Promise<void>;
  onCancelDraft: () => void;
  onCopy: (text: string, label: string, secret?: boolean) => Promise<void>;
  onOpenConflict: () => void;
  onChooseNewType: (type: ItemType) => void;
}

export function EditorPanel({
  item,
  draftInput,
  draftToken,
  onSave,
  onDelete,
  onCancelDraft,
  onCopy,
  onOpenConflict,
  onChooseNewType,
}: EditorPanelProps) {
  const isNew = !item && Boolean(draftInput);
  const [draft, setDraft] = useState<Draft>(() =>
    item ? fromItem(item) : draftInput ? fromInput(draftInput) : fromInput(toBlankNote()),
  );
  const [editing, setEditing] = useState(!item);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [visibleFields, setVisibleFields] = useState<Record<string, boolean>>({});
  const [revealedSecrets, setRevealedSecrets] = useState<Record<string, string>>({});
  const [saveDialog, setSaveDialog] = useState(false);
  const [deleteDialog, setDeleteDialog] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const revealTimers = useRef<Record<string, number>>({});

  useEffect(() => {
    setDraft(
      item ? fromItem(item) : draftInput ? fromInput(draftInput) : fromInput(toBlankNote()),
    );
    setEditing(!item);
    setDirty(false);
    setError(null);
    setSaveDialog(false);
    setVisibleFields({});
    setRevealedSecrets({});
    for (const timer of Object.values(revealTimers.current)) window.clearTimeout(timer);
    revealTimers.current = {};
  }, [item?.id, item?.version, draftToken]);

  useEffect(
    () => () => {
      for (const timer of Object.values(revealTimers.current)) window.clearTimeout(timer);
    },
    [],
  );

  const activeId = item?.id ?? null;
  const readOnly = Boolean(item) && !editing;
  const primary = useMemo(() => {
    const candidate: Pick<ItemDetail, "itemType" | "fields"> = {
      itemType: draft.itemType,
      fields: draft.fields.map((field) => ({
        id: field.key,
        label: field.label,
        value: field.secret ? null : field.value,
        secret: field.secret,
        hasValue: field.hasValue || field.value.length > 0,
      })),
    };
    return primaryValue(candidate);
  }, [draft]);

  function patch(patchValue: Partial<Draft>) {
    if (readOnly) return;
    setDraft((current) => ({ ...current, ...patchValue }));
    setDirty(true);
  }

  function patchField(key: string, patchValue: Partial<DraftField>) {
    if (readOnly) return;
    setDraft((current) => ({
      ...current,
      fields: current.fields.map((field) =>
        field.key === key ? { ...field, ...patchValue } : field,
      ),
    }));
    setDirty(true);
  }

  function beginEdit() {
    if (!item) return;
    setDraft(fromItem(item));
    setDirty(false);
    setError(null);
    setEditing(true);
  }

  function cancelEdit() {
    if (!item) return;
    setDraft(fromItem(item));
    setDirty(false);
    setError(null);
    setEditing(false);
  }

  function addField() {
    patch({
      fields: [
        ...draft.fields,
        {
          key: makeKey(),
          label: "",
          value: "",
          secret: false,
          hasValue: false,
        },
      ],
    });
  }

  function removeField(key: string) {
    patch({ fields: draft.fields.filter((field) => field.key !== key) });
  }

  async function revealExisting(field: DraftField) {
    if (visibleFields[field.key]) {
      setVisibleFields((current) => ({ ...current, [field.key]: false }));
      return;
    }
    if (!field.secret || field.value) {
      setVisibleFields((current) => ({ ...current, [field.key]: true }));
      return;
    }
    if (!field.id || !activeId) return;
    try {
      const value =
        revealedSecrets[field.key] || (await revealSecret(activeId, field.id));
      setRevealedSecrets((current) => ({ ...current, [field.key]: value }));
      setVisibleFields((current) => ({ ...current, [field.key]: true }));
      if (revealTimers.current[field.key]) {
        window.clearTimeout(revealTimers.current[field.key]);
      }
      revealTimers.current[field.key] = window.setTimeout(() => {
        setVisibleFields((current) => ({ ...current, [field.key]: false }));
      }, 10_000);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法显示凭据");
    }
  }

  async function copyField(field: DraftField) {
    if (field.secret) {
      try {
        let value = revealedSecrets[field.key];
        if (!value && field.value) value = field.value;
        if (!value && field.id && activeId) {
          value = await revealSecret(activeId, field.id);
          setRevealedSecrets((current) => ({ ...current, [field.key]: value }));
        }
        if (!value) throw new Error("该凭据尚未填写");
        await onCopy(value, field.label || "凭据", true);
      } catch (cause) {
        setError(cause instanceof Error ? cause.message : "复制凭据失败");
      }
      return;
    }
    if (!field.value.trim()) return;
    await onCopy(field.value.trim(), field.label || "内容", false);
  }

  async function saveDraft() {
    setSaving(true);
    try {
      const saved = await onSave(toInput(draft), activeId);
      setDraft(fromItem(saved));
      setDirty(false);
      setEditing(false);
      setSaveDialog(false);
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "保存失败");
      setSaveDialog(false);
      return false;
    } finally {
      setSaving(false);
    }
  }

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (readOnly) return;
    if (!draft.title.trim()) {
      setError("给这条记录起一个容易搜索的标题");
      return;
    }
    setError(null);
    if (!isNew) {
      setSaveDialog(true);
      return;
    }
    void saveDraft();
  }

  async function confirmDelete() {
    if (!activeId) return;
    setDeleting(true);
    try {
      await onDelete(activeId);
      setDeleteDialog(false);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "删除失败");
    } finally {
      setDeleting(false);
    }
  }

  if (!item && !draftInput) {
    return (
      <section className="editor-empty">
        <div className="empty-illustration">
          <span className="empty-ring empty-ring-one" />
          <span className="empty-ring empty-ring-two" />
          <FileKey2 size={38} />
        </div>
        <span className="eyebrow">READY WHEN YOU ARE</span>
        <h2>想记下点什么？</h2>
        <p>选择一种模板开始。记录只在解锁后的当前窗口中可读。</p>
        <div className="template-cards">
          {TEMPLATE_LIST.map((template) => (
            <button
              type="button"
              className="template-card"
              key={template.type}
              onClick={() => onChooseNewType(template.type)}
            >
              <span className={`template-icon type-${template.type}`}>
                <TypeIcon type={template.type} size={20} />
              </span>
              <strong>{template.label}</strong>
              <small>{template.description}</small>
            </button>
          ))}
        </div>
        <div className="empty-shortcut"><kbd>Ctrl</kbd><kbd>Alt</kbd><kbd>N</kbd> 随时快速记录</div>
      </section>
    );
  }

  const template = ITEM_TEMPLATES[draft.itemType];
  return (
    <section className={`editor-panel ${readOnly ? "is-read-only" : ""}`}>
      <form onSubmit={handleSubmit} className="editor-form">
        <header className="editor-toolbar">
          <div className="editor-identity">
            <span className={`type-badge type-${draft.itemType}`}>
              <TypeIcon type={draft.itemType} size={14} />
              {typeLabel(draft.itemType)}
            </span>
            {isNew ? (
              <span className="save-state is-new">尚未保存</span>
            ) : !editing ? (
              <span className="save-state is-saved">
                <Check size={13} /> 已保存
              </span>
            ) : dirty ? (
              <span className="save-state">有未保存更改</span>
            ) : (
              <span className="save-state">编辑模式</span>
            )}
          </div>
          <div className="editor-actions">
            {primary && (
              <button
                type="button"
                className="secondary-button compact"
                onClick={() => onCopy(primary.value, primary.label, false)}
              >
                <Clipboard size={15} />
                复制{primary.label}
              </button>
            )}
            {item && !editing && (
              <button
                type="button"
                className="secondary-button compact"
                onClick={beginEdit}
              >
                <Pencil size={15} />
                修改
              </button>
            )}
            {(isNew || editing) && (
              <>
                <button
                  type="button"
                  className={`icon-button ${draft.pinned ? "is-active" : ""}`}
                  aria-label={draft.pinned ? "取消置顶" : "置顶"}
                  title={draft.pinned ? "取消置顶" : "置顶"}
                  onClick={() => patch({ pinned: !draft.pinned })}
                >
                  <MapPin size={17} />
                </button>
                {activeId && (
                  <button
                    type="button"
                    className="icon-button danger-hover"
                    aria-label="删除记录"
                    title="删除记录"
                    onClick={() => setDeleteDialog(true)}
                  >
                    <Trash2 size={17} />
                  </button>
                )}
                {item && (
                  <button
                    type="button"
                    className="secondary-button compact"
                    onClick={cancelEdit}
                  >
                    <X size={15} />
                    取消修改
                  </button>
                )}
                <button
                  type="submit"
                  className="primary-button compact"
                  disabled={saving || (!dirty && !isNew)}
                >
                  <Save size={15} />
                  {saving ? "保存中…" : isNew ? "创建记录" : "保存"}
                </button>
              </>
            )}
          </div>
        </header>

        {item && item.conflictCount > 0 && (
          <button type="button" className="conflict-banner" onClick={onOpenConflict}>
            <AlertTriangle size={17} />
            <span>
              这条记录有 <strong>{item.conflictCount}</strong> 处设备间冲突，处理前不会自动覆盖。
            </span>
            <span className="conflict-action">立即处理 →</span>
          </button>
        )}

        {error && (
          <div className="inline-error" role="alert">
            <AlertTriangle size={15} />
            <span>{error}</span>
            <button type="button" aria-label="关闭错误" onClick={() => setError(null)}>
              <X size={14} />
            </button>
          </div>
        )}

        <div className="editor-scroll">
          <div className="title-block">
            <input
              className="title-input"
              aria-label="记录标题"
              type="text"
              maxLength={120}
              placeholder={`给这条${template.shortLabel}起个标题`}
              value={draft.title}
              readOnly={readOnly}
              onChange={(event) => patch({ title: event.target.value })}
            />
            <div className="title-meta">
              <div className="tag-editor">
                <span className="tag-hash">#</span>
                <input
                  aria-label="标签"
                  type="text"
                  placeholder="用逗号分隔标签，如 内网，生产"
                  value={draft.tagsText}
                  readOnly={readOnly}
                  onChange={(event) => patch({ tagsText: event.target.value })}
                />
              </div>
              {item && (
                <span className="updated-time">
                  更新于 {new Date(item.updatedAt).toLocaleString("zh-CN", {
                    month: "short",
                    day: "numeric",
                    hour: "2-digit",
                    minute: "2-digit",
                  })}
                </span>
              )}
            </div>
          </div>

          <div className="section-heading">
            <div>
              <h3>结构化字段</h3>
              <p>{template.description}</p>
            </div>
            {!readOnly && (
              <button type="button" className="text-button" onClick={addField}>
                <Plus size={14} /> 添加字段
              </button>
            )}
          </div>

          {draft.fields.length === 0 ? (
            <div className="fields-empty">
              <StickyNote size={18} />
              <span>这条记录暂时没有结构化字段，可以直接写在下方正文里。</span>
            </div>
          ) : (
            <div className="field-list">
              {draft.fields.map((field, index) => {
                const shown = visibleFields[field.key] ?? false;
                const displayedSecret = field.value || revealedSecrets[field.key] || "";
                const hasStoredSecret = field.secret && Boolean(field.id) && field.hasValue;
                return (
                  <div
                    className={`field-row ${field.secret ? "is-secret" : ""}`}
                    key={field.key}
                  >
                    <div className="field-label-cell">
                      <span className="field-index">{String(index + 1).padStart(2, "0")}</span>
                      <input
                        aria-label={`字段 ${index + 1} 名称`}
                        type="text"
                        placeholder="字段名称"
                        value={field.label}
                        readOnly={readOnly}
                        onChange={(event) =>
                          patchField(field.key, { label: event.target.value })
                        }
                      />
                      {field.secret && (
                        <span className="secret-pill" title="此字段已加密保存">
                          <Lock size={11} /> 凭据
                        </span>
                      )}
                    </div>
                    <div className="field-value-cell">
                      {field.secret ? (
                        <>
                          <input
                            aria-label={`字段 ${field.label || index + 1} 的值`}
                            type={shown ? "text" : "password"}
                            autoComplete="new-password"
                            placeholder={
                              readOnly
                                ? hasStoredSecret
                                  ? "已安全保存"
                                  : "未填写"
                                : hasStoredSecret
                                  ? "已安全保存，留空保持不变"
                                  : "输入凭据，默认隐藏"
                            }
                            value={shown ? displayedSecret : field.value}
                            readOnly={readOnly}
                            onChange={(event) =>
                              patchField(field.key, {
                                value: event.target.value,
                                hasValue: Boolean(event.target.value),
                              })
                            }
                          />
                          {(hasStoredSecret || field.value) && (
                            <>
                              <button
                                type="button"
                                className="field-action"
                                aria-label={shown ? "隐藏凭据" : "显示凭据"}
                                title={shown ? "10 秒后自动隐藏" : "显示凭据"}
                                onClick={() => revealExisting(field)}
                              >
                                {shown ? <EyeOff size={16} /> : <Eye size={16} />}
                              </button>
                              <button
                                type="button"
                                className="field-action"
                                aria-label="复制凭据"
                                title="复制凭据"
                                onClick={() => copyField(field)}
                              >
                                <Clipboard size={16} />
                              </button>
                            </>
                          )}
                        </>
                      ) : (
                        <>
                          <input
                            aria-label={`字段 ${field.label || index + 1} 的值`}
                            type="text"
                            placeholder={
                              readOnly ? "未填写" : `填写${field.label || "字段值"}`
                            }
                            value={field.value}
                            readOnly={readOnly}
                            onChange={(event) =>
                              patchField(field.key, { value: event.target.value })
                            }
                          />
                          {field.value && (
                            <button
                              type="button"
                              className="field-action"
                              aria-label={`复制${field.label || "字段值"}`}
                              onClick={() => copyField(field)}
                            >
                              <Clipboard size={16} />
                            </button>
                          )}
                        </>
                      )}
                      {!readOnly && (
                        <button
                          type="button"
                          className="field-action remove-field"
                          aria-label={`删除字段 ${field.label || index + 1}`}
                          title="移除字段"
                          onClick={() => removeField(field.key)}
                        >
                          <Trash2 size={15} />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          <div className="section-heading body-heading">
            <div>
              <h3>补充说明</h3>
              <p>写下令你日后少走弯路的上下文、步骤或注意事项。</p>
            </div>
          </div>
          <textarea
            className="body-editor"
            aria-label="正文"
            rows={8}
            placeholder="例如：这台机器只在公司 VPN 下可访问；重启前先通知值班同事…"
            value={draft.body}
            readOnly={readOnly}
            onChange={(event) => patch({ body: event.target.value })}
          />
          <div className="editor-security-footnote">
            <KeyRound size={14} />
            所有字段都在整库加密范围内。凭据值不会进入列表、搜索结果摘要或日志。
          </div>
        </div>
      </form>

      <Modal
        open={saveDialog}
        title="确认保存修改？"
        description="保存后会立即生效并同步到其他已配对设备。"
        onClose={() => {
          if (!saving) setSaveDialog(false);
        }}
        width="440px"
      >
        <div className="save-callout">
          <Save size={18} />
          <p>
            <strong>{draft.title || "未命名记录"}</strong>
            的现有内容将被本次修改覆盖。请确认内容无误后再保存。
          </p>
        </div>
        <div className="modal-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={saving}
            onClick={() => setSaveDialog(false)}
          >
            取消
          </button>
          <button
            type="button"
            className="primary-button"
            disabled={saving}
            onClick={() => void saveDraft()}
          >
            <Check size={15} />
            {saving ? "正在保存…" : "确认保存"}
          </button>
        </div>
      </Modal>

      <Modal
        open={deleteDialog}
        title="删除这条记录？"
        description="删除会同步到其他设备。已经存在于其他设备上的旧副本无法远程擦除。"
        onClose={() => setDeleteDialog(false)}
        width="440px"
      >
        <div className="danger-callout">
          <AlertTriangle size={18} />
          <p>
            <strong>{draft.title || "未命名记录"}</strong>
            将被移除。若其中包含需要彻底清除的凭据，请删除后执行“压缩并轮换密钥”。
          </p>
        </div>
        <div className="modal-actions">
          <button
            type="button"
            className="secondary-button"
            onClick={() => setDeleteDialog(false)}
          >
            取消
          </button>
          <button
            type="button"
            className="danger-button"
            disabled={deleting}
            onClick={confirmDelete}
          >
            <Trash2 size={15} />
            {deleting ? "正在删除…" : "确认删除"}
          </button>
        </div>
      </Modal>
    </section>
  );
}

function toBlankNote(): ItemInput {
  return {
    itemType: "note",
    title: "",
    body: "",
    tags: [],
    pinned: false,
    fields: [],
  };
}

