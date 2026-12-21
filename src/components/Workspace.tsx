import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Clipboard,
  Command,
  FileKey2,
  Layers3,
  LockKeyhole,
  MapPin,
  Network,
  Plus,
  Search,
  Settings,
  ShieldCheck,
  StickyNote,
  Tag,
  X,
} from "lucide-react";
import {
  copyText,
  createItem,
  deleteItem,
  getItem,
  listItems,
  searchItems,
  updateItem,
} from "../api";
import type {
  ItemDetail,
  ItemInput,
  ItemSummary,
  ItemType,
  SearchHit,
  VaultStatus,
} from "../contracts";
import { TEMPLATE_LIST, emptyDraft, primaryValue, relativeTime } from "../templates";
import { ConflictDialog } from "./ConflictDialog";
import { EditorPanel } from "./EditorPanel";
import { SettingsPanel } from "./SettingsPanel";
import { SyncPanel } from "./SyncPanel";
import { BrandMark, ErrorBanner, LoadingState, Modal, TypeIcon } from "./ui";

type LibraryFilter = "all" | ItemType | "pinned";
type Page = "library" | "sync" | "settings";
type Notify = (kind: "success" | "error" | "info", message: string) => void;

const FILTER_LABELS: Record<LibraryFilter, string> = {
  all: "全部记录",
  note: "通用记录",
  host: "主机信息",
  url: "网址收藏",
  pinned: "置顶",
};

function applyLibraryFilters(
  hits: SearchHit[],
  filter: LibraryFilter,
  tagFilter: string | null,
): SearchHit[] {
  let visible = hits;
  if (filter === "pinned") visible = visible.filter((hit) => hit.item.pinned);
  else if (filter !== "all") {
    visible = visible.filter((hit) => hit.item.itemType === filter);
  }
  if (tagFilter) visible = visible.filter((hit) => hit.item.tags.includes(tagFilter));
  return visible;
}

export function Workspace({
  status,
  onStatusChange,
  onLocked,
  notify,
}: {
  status: VaultStatus;
  onStatusChange: (status: VaultStatus) => void;
  onLocked: () => void;
  notify: Notify;
}) {
  const [page, setPage] = useState<Page>("library");
  const [filter, setFilter] = useState<LibraryFilter>("all");
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [allItems, setAllItems] = useState<ItemSummary[]>([]);
  const [results, setResults] = useState<SearchHit[]>([]);
  const [loading, setLoading] = useState(true);
  const [libraryError, setLibraryError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedItem, setSelectedItem] = useState<ItemDetail | null>(null);
  const [draftInput, setDraftInput] = useState<ItemInput | null>(null);
  const [draftToken, setDraftToken] = useState(0);
  const [revision, setRevision] = useState(0);
  const [newDialog, setNewDialog] = useState(false);
  const [conflictsOpen, setConflictsOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);

  const refreshAll = useCallback(async () => {
    const next = await listItems();
    setAllItems(next);
    return next;
  }, []);

  useEffect(() => {
    let current = true;
    setLoading(true);
    setLibraryError(null);
    const trimmed = query.trim();
    const request = trimmed
      ? searchItems(trimmed, filter === "note" || filter === "host" || filter === "url" ? filter : null)
      : listItems().then((items) =>
          items.map(
            (item): SearchHit => ({
              item,
              score: 0,
              matchedFields: [],
              secretMatched: false,
            }),
          ),
        );
    const timer = window.setTimeout(
      () => {
        request
          .then((hits) => {
            if (!current) return;
            if (!trimmed) setAllItems(hits.map((hit) => hit.item));
            setResults(applyLibraryFilters(hits, filter, tagFilter));
          })
          .catch((cause) => {
            if (!current) return;
            setLibraryError(cause instanceof Error ? cause.message : "无法加载记录");
          })
          .finally(() => {
            if (current) setLoading(false);
          });
      },
      trimmed ? 160 : 0,
    );
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [filter, query, revision, tagFilter]);

  useEffect(() => {
    if (page !== "library") return;
    const timer = window.setInterval(() => {
      const trimmed = query.trim();
      const request = trimmed
        ? searchItems(
            trimmed,
            filter === "note" || filter === "host" || filter === "url" ? filter : null,
          )
        : listItems().then((items) =>
            items.map(
              (item): SearchHit => ({
                item,
                score: 0,
                matchedFields: [],
                secretMatched: false,
              }),
            ),
          );
      void request
        .then((hits) => {
          if (!trimmed) setAllItems(hits.map((hit) => hit.item));
          setResults(applyLibraryFilters(hits, filter, tagFilter));
        })
        .catch(() => undefined);
    }, 5000);
    return () => window.clearInterval(timer);
  }, [page, filter, query, tagFilter]);

  useEffect(() => {
    if (!selectedId || selectedId === selectedItem?.id) return;
    let current = true;
    getItem(selectedId)
      .then((item) => {
        if (current) setSelectedItem(item);
      })
      .catch((cause) => {
        if (!current) return;
        setLibraryError(cause instanceof Error ? cause.message : "无法打开记录");
      });
    return () => {
      current = false;
    };
  }, [selectedId, revision]);

  useEffect(() => {
    function handleShortcut(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const typing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.isContentEditable;
      if (page !== "library") return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (event.key === "/" && !typing) {
        event.preventDefault();
        searchRef.current?.focus();
      }
    }
    window.addEventListener("keydown", handleShortcut);
    return () => window.removeEventListener("keydown", handleShortcut);
  }, [page]);

  const tagCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of allItems) {
      for (const tag of item.tags) counts.set(tag, (counts.get(tag) ?? 0) + 1);
    }
    return [...counts.entries()].sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]));
  }, [allItems]);

  const navCounts = useMemo(
    () => ({
      all: allItems.length,
      note: allItems.filter((item) => item.itemType === "note").length,
      host: allItems.filter((item) => item.itemType === "host").length,
      url: allItems.filter((item) => item.itemType === "url").length,
      pinned: allItems.filter((item) => item.pinned).length,
    }),
    [allItems],
  );

  const hitByItem = useMemo(
    () => new Map(results.map((hit) => [hit.item.id, hit])),
    [results],
  );

  function chooseFilter(next: LibraryFilter) {
    setFilter(next);
    setTagFilter(null);
    setPage("library");
  }

  function chooseTag(tag: string) {
    setTagFilter(tag);
    setFilter("all");
    setPage("library");
  }

  async function selectItem(id: string) {
    setSelectedId(id);
    setDraftInput(null);
    setLibraryError(null);
    if (selectedItem?.id === id && !draftInput) return;
    try {
      const item = await getItem(id);
      setSelectedItem(item);
    } catch (cause) {
      setLibraryError(cause instanceof Error ? cause.message : "无法打开记录");
    }
  }

  function startDraft(type: ItemType) {
    setPage("library");
    setSelectedId(null);
    setSelectedItem(null);
    setDraftInput(emptyDraft(type));
    setDraftToken((value) => value + 1);
    setNewDialog(false);
  }

  async function handleSave(input: ItemInput, existingId: string | null): Promise<ItemDetail> {
    const saved = existingId ? await updateItem(existingId, input) : await createItem(input);
    setSelectedId(saved.id);
    setSelectedItem(saved);
    setDraftInput(null);
    setRevision((value) => value + 1);
    await refreshAll();
    onStatusChange({ ...status, itemCount: status.itemCount + (existingId ? 0 : 1) });
    notify("success", existingId ? "记录已保存" : "记录已加密保存");
    return saved;
  }

  async function handleDelete(id: string) {
    await deleteItem(id);
    setSelectedId(null);
    setSelectedItem(null);
    setDraftInput(null);
    setRevision((value) => value + 1);
    await refreshAll();
    onStatusChange({ ...status, itemCount: Math.max(0, status.itemCount - 1) });
    notify("success", "记录已删除");
  }

  async function handleCopy(text: string, label: string, secret = false) {
    try {
      const result = await copyText(text, secret);
      notify(
        "success",
        secret && result.clearsAt
          ? `${label}已复制，30 秒后尝试清空剪贴板`
          : `已复制${label}`,
      );
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "复制失败";
      notify("error", message);
      throw new Error(message);
    }
  }

  async function activateRow(hit: SearchHit | undefined, forceOpen = false) {
    if (!hit) return;
    if (forceOpen || hit.secretMatched) {
      await selectItem(hit.item.id);
      return;
    }
    try {
      const item = hit.item.id === selectedItem?.id ? selectedItem : await getItem(hit.item.id);
      const main = primaryValue(item);
      if (!main) {
        await selectItem(hit.item.id);
        return;
      }
      await handleCopy(main.value, main.label, false);
    } catch (cause) {
      setLibraryError(cause instanceof Error ? cause.message : "无法读取记录");
    }
  }

  function handleSearchKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (results.length === 0) return;
    const currentIndex = Math.max(
      0,
      results.findIndex((hit) => hit.item.id === selectedId),
    );
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const next = results[(currentIndex + 1) % results.length];
      void selectItem(next.item.id);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const next = results[(currentIndex - 1 + results.length) % results.length];
      void selectItem(next.item.id);
    } else if (event.key === "Enter") {
      event.preventDefault();
      const target =
        results.find((hit) => hit.item.id === selectedId) ?? results[0];
      void activateRow(target, event.ctrlKey || event.metaKey);
    } else if (event.key === "Escape") {
      if (query) setQuery("");
      else searchRef.current?.blur();
    }
  }

  async function lockNow() {
    onLocked();
  }

  const activeHeading = tagFilter
    ? `#${tagFilter}`
    : query.trim()
      ? "搜索结果"
      : FILTER_LABELS[filter];

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="sidebar-top">
          <BrandMark />
          <button
            type="button"
            className="new-record-button"
            onClick={() => setNewDialog(true)}
          >
            <Plus size={17} />
            <span>新建记录</span>
            <kbd>N</kbd>
          </button>
        </div>

        <nav className="sidebar-nav" aria-label="记录分类">
          <span className="nav-section-label">保险库</span>
          <SidebarItem
            active={page === "library" && filter === "all" && !tagFilter}
            icon={<Layers3 size={16} />}
            label="全部记录"
            count={navCounts.all}
            onClick={() => chooseFilter("all")}
          />
          <SidebarItem
            active={page === "library" && filter === "note" && !tagFilter}
            icon={<StickyNote size={16} />}
            label="通用记录"
            count={navCounts.note}
            onClick={() => chooseFilter("note")}
          />
          <SidebarItem
            active={page === "library" && filter === "host" && !tagFilter}
            icon={<FileKey2 size={16} />}
            label="主机信息"
            count={navCounts.host}
            onClick={() => chooseFilter("host")}
          />
          <SidebarItem
            active={page === "library" && filter === "url" && !tagFilter}
            icon={<Command size={16} />}
            label="网址收藏"
            count={navCounts.url}
            onClick={() => chooseFilter("url")}
          />
          <SidebarItem
            active={page === "library" && filter === "pinned" && !tagFilter}
            icon={<MapPin size={16} />}
            label="置顶"
            count={navCounts.pinned}
            onClick={() => chooseFilter("pinned")}
          />

          {tagCounts.length > 0 && (
            <>
              <span className="nav-section-label tag-section-label">
                <Tag size={12} /> 标签
              </span>
              <div className="sidebar-tags">
                {tagCounts.map(([tag, count]) => (
                  <button
                    type="button"
                    key={tag}
                    className={tagFilter === tag ? "is-active" : ""}
                    onClick={() => chooseTag(tag)}
                  >
                    <span>#{tag}</span>
                    <small>{count}</small>
                  </button>
                ))}
              </div>
            </>
          )}
        </nav>

        <div className="sidebar-bottom">
          <SidebarItem
            active={page === "sync"}
            icon={<Network size={16} />}
            label="局域网同步"
            onClick={() => setPage("sync")}
          />
          <SidebarItem
            active={page === "settings"}
            icon={<Settings size={16} />}
            label="保险库设置"
            onClick={() => setPage("settings")}
          />
          <div className="device-card">
            <span className="device-icon">
              <ShieldCheck size={16} />
            </span>
            <div>
              <strong>{status.deviceName}</strong>
              <small>
                已解锁 · 第 {status.epoch} 代
              </small>
            </div>
            <button
              type="button"
              className="icon-button"
              aria-label="锁定保险库"
              title="锁定保险库"
              onClick={lockNow}
            >
              <LockKeyhole size={16} />
            </button>
          </div>
        </div>
      </aside>

      <main className="app-main">
        {page === "sync" ? (
          <SyncPanel notify={notify} onLock={lockNow} />
        ) : page === "settings" ? (
          <SettingsPanel
            status={status}
            onStatus={onStatusChange}
            onLock={lockNow}
            notify={notify}
          />
        ) : (
          <div className="library-page">
            <section className="library-column">
              <header className="library-header">
                <div className="library-title-row">
                  <div>
                    <span className="eyebrow">ENCRYPTED LIBRARY</span>
                    <h1>{activeHeading}</h1>
                  </div>
                  <button
                    type="button"
                    className="icon-button mobile-new"
                    aria-label="新建记录"
                    onClick={() => setNewDialog(true)}
                  >
                    <Plus size={18} />
                  </button>
                </div>
                <div className="search-box">
                  <Search size={17} />
                  <input
                    ref={searchRef}
                    aria-label="搜索记录"
                    type="search"
                    placeholder="搜索主机、网址、标签或内容…"
                    value={query}
                    onChange={(event) => setQuery(event.target.value)}
                    onKeyDown={handleSearchKeyDown}
                  />
                  {query ? (
                    <button type="button" aria-label="清空搜索" onClick={() => setQuery("")}>
                      <X size={15} />
                    </button>
                  ) : (
                    <kbd>Ctrl K</kbd>
                  )}
                </div>
                <div className="library-meta">
                  <span>{loading ? "正在检索…" : `${results.length} 条记录`}</span>
                  {tagFilter && (
                    <button type="button" onClick={() => setTagFilter(null)}>
                      #{tagFilter} <X size={12} />
                    </button>
                  )}
                  {query && <span>支持中文、IP、URL 与轻微拼写错误</span>}
                </div>
              </header>

              {libraryError && (
                <div className="library-error">
                  <ErrorBanner
                    message={libraryError}
                    onRetry={() => setRevision((value) => value + 1)}
                  />
                </div>
              )}

              <div className="record-list">
                {loading && results.length === 0 ? (
                  <LoadingState label="正在打开加密索引…" />
                ) : results.length === 0 ? (
                  <div className="list-empty">
                    <span>
                      {query ? <Search size={23} /> : <FileKey2 size={23} />}
                    </span>
                    <strong>{query ? "没有找到记录" : "这里还很安静"}</strong>
                    <p>
                      {query
                        ? "试试更短的关键词，或切换左侧分类。"
                        : "新建一条主机信息、网址或注意事项，随时用快捷键找回。"}
                    </p>
                    {!query && (
                      <button
                        type="button"
                        className="secondary-button compact"
                        onClick={() => setNewDialog(true)}
                      >
                        <Plus size={14} /> 新建记录
                      </button>
                    )}
                  </div>
                ) : (
                  results.map((hit) => {
                    const item = hit.item;
                    const active = selectedId === item.id && !draftInput;
                    return (
                      <button
                        type="button"
                        key={item.id}
                        className={`record-row ${active ? "is-active" : ""}`}
                        onClick={() => void selectItem(item.id)}
                      >
                        <span className={`record-type type-${item.itemType}`}>
                          <TypeIcon type={item.itemType} size={18} />
                        </span>
                        <span className="record-copy">
                          <span className="record-title-line">
                            <strong>{item.title || "未命名记录"}</strong>
                            {item.pinned && <MapPin size={12} />}
                            {item.conflictCount > 0 && (
                              <span className="conflict-pill">
                                <AlertTriangle size={11} /> {item.conflictCount}
                              </span>
                            )}
                          </span>
                          <small>{item.preview}</small>
                          <span className="record-tags">
                            {item.tags.slice(0, 3).map((tag) => (
                              <em key={tag}>#{tag}</em>
                            ))}
                            {hit.matchedFields
                              .filter((field) => field !== "凭据")
                              .slice(0, 2)
                              .map((field) => (
                                <em key={field}>匹配：{field}</em>
                              ))}
                            {hit.secretMatched && (
                              <em className="secret-match">
                                <LockKeyhole size={10} /> 凭据值匹配
                              </em>
                            )}
                          </span>
                        </span>
                        <span className="record-side">
                          {item.secretCount > 0 && (
                            <span className="record-secret" title="包含加密凭据">
                              <LockKeyhole size={11} /> {item.secretCount}
                            </span>
                          )}
                          <small>{relativeTime(item.updatedAt)}</small>
                        </span>
                        <span className="record-enter-hint">
                          {hit.secretMatched ? "打开" : "复制"} <kbd>↵</kbd>
                        </span>
                      </button>
                    );
                  })
                )}
              </div>
            </section>

            <EditorPanel
              key={draftInput ? `draft-${draftToken}` : selectedId ?? "empty"}
              item={draftInput ? null : selectedItem}
              draftInput={draftInput}
              draftToken={draftToken}
              onSave={handleSave}
              onDelete={handleDelete}
              onCancelDraft={() => {
                setDraftInput(null);
                setSelectedId(null);
                setSelectedItem(null);
              }}
              onCopy={handleCopy}
              onOpenConflict={() => setConflictsOpen(true)}
              onChooseNewType={startDraft}
            />
          </div>
        )}
      </main>

      <Modal
        open={newDialog}
        title="新建哪一类记录？"
        description="模板只负责填好常用字段，之后仍可自由增删。"
        onClose={() => setNewDialog(false)}
        width="680px"
      >
        <div className="new-template-grid">
          {TEMPLATE_LIST.map((template) => (
            <button
              type="button"
              key={template.type}
              onClick={() => startDraft(template.type)}
              className="new-template-option"
            >
              <span className={`template-icon type-${template.type}`}>
                <TypeIcon type={template.type} size={22} />
              </span>
              <strong>{template.label}</strong>
              <p>{template.description}</p>
              <small>
                {template.fields.length === 0
                  ? "标题 + 标签 + 正文"
                  : `${template.fields.length} 个预置字段 · 凭据自动加密`}
              </small>
            </button>
          ))}
        </div>
      </Modal>

      <ConflictDialog
        open={conflictsOpen}
        itemId={selectedId}
        onClose={() => setConflictsOpen(false)}
        onResolved={() => {
          setRevision((value) => value + 1);
          if (selectedId) {
            getItem(selectedId)
              .then(setSelectedItem)
              .catch(() => undefined);
          }
        }}
      />
    </div>
  );
}

function SidebarItem({
  active,
  icon,
  label,
  count,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  count?: number;
  onClick: () => void;
}) {
  return (
    <button type="button" className={`sidebar-item ${active ? "is-active" : ""}`} onClick={onClick}>
      {icon}
      <span>{label}</span>
      {count !== undefined && <small>{count}</small>}
    </button>
  );
}

