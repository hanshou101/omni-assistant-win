import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  composeAskPayload,
  createQuickPrompt,
  deleteQuickPrompt,
  moveQuickPrompt,
  resolveInitialAskTarget,
  updateQuickPrompt,
} from "../lib/askPrompts";
import type {
  ActionItem,
  AskQuickPrompt,
  UpdateAskPreferencesRequest,
} from "../types/protocol";

const PREFERRED_TARGET_IDS = [
  "google-ai-search",
  "dual-ai-compare",
  "perplexity-search",
  "chatgpt-search",
  "claude-search",
  "grok-search",
];

interface AskComposePanelProps {
  quotedText: string;
  initialTargetActionId?: string;
  actions: ActionItem[];
  urlMaxEncodedChars: number;
  urlOverflowPolicy: string;
  quickPrompts: AskQuickPrompt[];
  chipClickMode: "send" | "fill";
  defaultTarget: string;
  lastTargetActionId?: string;
  defaultOpenContainer?: "tab" | "popup";
  onUpdateAskPreferences: (request: UpdateAskPreferencesRequest) => Promise<void> | void;
  onOpenAskSettings?: () => void;
  onSubmit: (
    targetActionId: string,
    combinedText: string,
    openContainerOverride?: "tab" | "popup",
  ) => void;
  onCancel: () => void;
}

type EditorState =
  | { mode: "add"; label: string; prompt: string }
  | { mode: "edit"; id: string; label: string; prompt: string };

interface ChipContextMenuState {
  chip: AskQuickPrompt;
  index: number;
  x: number;
  y: number;
}

export function AskComposePanel({
  quotedText,
  initialTargetActionId,
  actions,
  urlMaxEncodedChars,
  urlOverflowPolicy,
  quickPrompts,
  chipClickMode,
  defaultTarget,
  lastTargetActionId,
  defaultOpenContainer = "tab",
  onUpdateAskPreferences,
  onOpenAskSettings,
  onSubmit,
  onCancel,
}: AskComposePanelProps) {
  const targetOptions = useMemo(() => {
    const enabledUrlActions = actions.filter(
      (a) => a.enabled !== false && (a.kind === "url" || a.kind === "url_multi"),
    );
    const ordered: ActionItem[] = [];
    for (const id of PREFERRED_TARGET_IDS) {
      const hit = enabledUrlActions.find((a) => a.id === id);
      if (hit) ordered.push(hit);
    }
    for (const a of enabledUrlActions) {
      if (!ordered.some((x) => x.id === a.id)) ordered.push(a);
    }
    return ordered.slice(0, 6);
  }, [actions]);

  const resolvedDefaultTarget = useMemo(
    () =>
      resolveInitialAskTarget(
        targetOptions,
        initialTargetActionId,
        defaultTarget,
        lastTargetActionId,
      ),
    [defaultTarget, initialTargetActionId, lastTargetActionId, targetOptions],
  );

  const [targetId, setTargetId] = useState(resolvedDefaultTarget);
  const [openContainer, setOpenContainer] = useState<"tab" | "popup">(defaultOpenContainer);
  const [question, setQuestion] = useState("");
  const [quote, setQuote] = useState(quotedText);
  const [showQuoteEditor, setShowQuoteEditor] = useState(false);
  const [managing, setManaging] = useState(false);
  const [editor, setEditor] = useState<EditorState | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const [chipMenu, setChipMenu] = useState<ChipContextMenuState | null>(null);

  const inputRef = useRef<HTMLTextAreaElement>(null);
  const editorLabelRef = useRef<HTMLInputElement>(null);
  const editorBoxRef = useRef<HTMLDivElement>(null);
  const managePanelRef = useRef<HTMLDivElement>(null);
  const subEditorOpenRef = useRef(false);
  subEditorOpenRef.current = Boolean(editor || showQuoteEditor);

  useEffect(() => {
    setTargetId(resolvedDefaultTarget);
  }, [resolvedDefaultTarget]);

  useEffect(() => {
    setOpenContainer(defaultOpenContainer);
  }, [defaultOpenContainer]);

  useEffect(() => {
    setQuote(quotedText);
    setQuestion("");
    setEditor(null);
    setManaging(false);
    setChipMenu(null);
    setConfirmReset(false);
    const focusMainInput = () => {
      if (subEditorOpenRef.current) return;
      inputRef.current?.focus();
    };
    focusMainInput();
    const timer = window.setTimeout(focusMainInput, 60);
    window.addEventListener("focus", focusMainInput);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", focusMainInput);
    };
  }, [quotedText]);

  const editorOpenKey = editor
    ? editor.mode === "edit"
      ? `edit:${editor.id}`
      : "add"
    : null;

  useEffect(() => {
    if (editorOpenKey) {
      window.setTimeout(() => {
        editorBoxRef.current?.scrollIntoView?.({ behavior: "smooth", block: "nearest" });
        editorLabelRef.current?.focus();
      }, 0);
    }
  }, [editorOpenKey]);

  useEffect(() => {
    if (managing) {
      window.setTimeout(() => {
        managePanelRef.current?.scrollIntoView?.({ behavior: "smooth", block: "nearest" });
      }, 0);
    }
  }, [managing]);

  useEffect(() => {
    if (!confirmReset) return;
    const t = window.setTimeout(() => setConfirmReset(false), 4000);
    return () => window.clearTimeout(t);
  }, [confirmReset]);

  useEffect(() => {
    if (!chipMenu) return;
    const dismiss = () => setChipMenu(null);
    window.addEventListener("click", dismiss);
    window.addEventListener("blur", dismiss);
    return () => {
      window.removeEventListener("click", dismiss);
      window.removeEventListener("blur", dismiss);
    };
  }, [chipMenu]);

  const combinedText = useMemo(
    () => composeAskPayload(question, quote),
    [question, quote],
  );

  const encodedLen = useMemo(
    () => encodeURIComponent(combinedText).length,
    [combinedText],
  );
  const willOverflow = encodedLen > urlMaxEncodedChars;

  const handleSend = useCallback(
    (overrideQuestion?: string) => {
      const finalPayload = composeAskPayload(overrideQuestion ?? question, quote);
      if (!finalPayload) return;
      if (targetId && targetId !== lastTargetActionId) {
        void onUpdateAskPreferences({ lastTargetActionId: targetId });
      }
      const override = openContainer !== defaultOpenContainer ? openContainer : undefined;
      onSubmit(targetId, finalPayload, override);
    },
    [
      defaultOpenContainer,
      lastTargetActionId,
      onSubmit,
      onUpdateAskPreferences,
      openContainer,
      question,
      quote,
      targetId,
    ],
  );

  const fillPromptIntoInput = useCallback((promptText: string) => {
    setQuestion(promptText);
    window.setTimeout(() => {
      const el = inputRef.current;
      if (!el) return;
      el.focus();
      const len = promptText.length;
      el.setSelectionRange(len, len);
    }, 0);
  }, []);

  const triggerQuickPrompt = useCallback(
    (chip: AskQuickPrompt, invertBehavior = false) => {
      const shouldSend = (chipClickMode === "send") !== invertBehavior;
      if (shouldSend) {
        handleSend(chip.prompt);
      } else {
        fillPromptIntoInput(chip.prompt);
      }
    },
    [chipClickMode, fillPromptIntoInput, handleSend],
  );

  // Capture-phase keyboard handler:
  // 1) Layered Escape: closes chip context menu or inline editor first before dismissing AskComposePanel
  // 2) Alt+1..Alt+9 (and Alt+Shift+1..9): instant trigger/fill of 1st-9th quick prompt from anywhere
  useEffect(() => {
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (chipMenu) {
          e.preventDefault();
          e.stopPropagation();
          setChipMenu(null);
          return;
        }
        if (editor) {
          e.preventDefault();
          e.stopPropagation();
          setEditor(null);
          window.setTimeout(() => inputRef.current?.focus(), 0);
          return;
        }
        if (managing) {
          e.preventDefault();
          e.stopPropagation();
          setManaging(false);
          window.setTimeout(() => inputRef.current?.focus(), 0);
          return;
        }
        return;
      }

      if (e.altKey && !e.ctrlKey && !e.metaKey && /^[1-9]$/.test(e.key) && !editor) {
        const idx = Number(e.key) - 1;
        const hit = quickPrompts[idx];
        if (hit) {
          e.preventDefault();
          e.stopPropagation();
          triggerQuickPrompt(hit, e.shiftKey);
        }
      }
    };

    window.addEventListener("keydown", onCaptureKeyDown, true);
    return () => window.removeEventListener("keydown", onCaptureKeyDown, true);
  }, [chipMenu, editor, managing, quickPrompts, triggerQuickPrompt]);

  const handleSelectTarget = (id: string) => {
    setTargetId(id);
    if (id !== lastTargetActionId) {
      void onUpdateAskPreferences({ lastTargetActionId: id });
    }
    inputRef.current?.focus();
  };

  const handleOpenAddEditor = () => {
    const draft = question.trim();
    const suggestedLabel = draft ? Array.from(draft).slice(0, 8).join("") : "";
    setChipMenu(null);
    setEditor({
      mode: "add",
      label: suggestedLabel,
      prompt: draft,
    });
  };

  const handleOpenEditEditor = (chip: AskQuickPrompt) => {
    setChipMenu(null);
    setEditor({
      mode: "edit",
      id: chip.id,
      label: chip.label,
      prompt: chip.prompt,
    });
  };

  const handleSaveEditor = () => {
    if (!editor) return;
    if (!editor.label.trim() && !editor.prompt.trim()) return;
    const nextList =
      editor.mode === "add"
        ? createQuickPrompt(quickPrompts, editor.label, editor.prompt)
        : updateQuickPrompt(quickPrompts, editor.id, editor.label, editor.prompt);
    void onUpdateAskPreferences({ quickPrompts: nextList });
    setEditor(null);
    window.setTimeout(() => inputRef.current?.focus(), 0);
  };

  const handleDeleteChip = (id: string) => {
    setChipMenu(null);
    if (editor?.mode === "edit" && editor.id === id) {
      setEditor(null);
    }
    const nextList = deleteQuickPrompt(quickPrompts, id);
    void onUpdateAskPreferences({ quickPrompts: nextList });
  };

  const handleMoveChip = (id: string, dir: "up" | "down") => {
    setChipMenu(null);
    const nextList = moveQuickPrompt(quickPrompts, id, dir);
    void onUpdateAskPreferences({ quickPrompts: nextList });
  };

  const handleResetDefaults = () => {
    if (!confirmReset) {
      setConfirmReset(true);
      return;
    }
    setConfirmReset(false);
    setEditor(null);
    void onUpdateAskPreferences({ resetDefaults: true });
  };

  const handleToggleClickMode = (mode: "send" | "fill") => {
    if (mode !== chipClickMode) {
      void onUpdateAskPreferences({ chipClickMode: mode });
    }
    inputRef.current?.focus();
  };

  const quoteCharCount = Array.from(quote.trim()).length;
  const hasDraftQuestion = question.trim().length > 0;

  return (
    <section
      className="subpanel ask-compose-panel"
      role="dialog"
      aria-label="围绕选中内容补充提问"
      data-testid="ask-compose-panel"
    >
      <div className="subpanel-header">
        <div>
          <h2 className="subpanel-title">💬 围绕选中内容补充提问</h2>
          <p className="subpanel-subtitle">
            Enter 直发 · Shift+Enter 换行 · Alt+1~9 速发快捷项 · 右键或点 ✎ 可改任意快捷项
          </p>
        </div>
        <button type="button" className="btn-ghost" onClick={onCancel}>
          关闭 (Esc)
        </button>
      </div>

      {/* Quoted selected text summary / optional inline edit */}
      <div className="ask-quote-box">
        <div className="ask-quote-head">
          <span className="pill">已引用选中内容 · {quoteCharCount} 字</span>
          <button
            type="button"
            className="btn-link"
            onClick={() => setShowQuoteEditor((v) => !v)}
          >
            {showQuoteEditor ? "收起原文编辑" : "编辑引用内容"}
          </button>
        </div>
        {showQuoteEditor ? (
          <textarea
            className="ask-quote-textarea"
            rows={3}
            value={quote}
            onChange={(e) => setQuote(e.target.value)}
            aria-label="编辑引用内容"
          />
        ) : (
          <div className="ask-quote-preview" title={quote}>
            {quote.trim() || "（当前无选中文本，可直接输入完整问题）"}
          </div>
        )}
      </div>

      {/* Target engine chips */}
      <div className="ask-target-row" role="radiogroup" aria-label="目标 AI 引擎">
        {targetOptions.map((opt) => (
          <button
            key={opt.id}
            type="button"
            className={`ask-target-chip ${targetId === opt.id ? "is-selected" : ""}`}
            data-testid={`ask-target-${opt.id}`}
            onClick={() => handleSelectTarget(opt.id)}
          >
            {opt.id === "google-ai-search"
              ? "Google AI (udm=50)"
              : opt.id === "dual-ai-compare"
                ? "双引擎对比"
                : opt.id === "perplexity-search"
                  ? "Perplexity"
                  : opt.id === "chatgpt-search"
                    ? "ChatGPT"
                    : opt.id === "claude-search"
                      ? "Claude"
                      : opt.id === "grok-search"
                        ? "Grok"
                        : opt.name}
          </button>
        ))}
      </div>

      {/* Main auto-focused question input */}
      <textarea
        ref={inputRef}
        autoFocus
        className="ask-question-input"
        data-testid="ask-question-input"
        rows={2}
        placeholder="输入你的疑问或指令（Enter 立即发送，Shift+Enter 换行，Alt+1~9 速发快捷项）..."
        value={question}
        onChange={(e) => setQuestion(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            handleSend();
          }
        }}
      />

      {/* Customizable Quick Prompts Section */}
      <div className="ask-quick-section" data-testid="ask-quick-section">
        <div className="ask-quick-head">
          <div className="ask-quick-head-left">
            <span className="ask-quick-title">快捷提问 ({quickPrompts.length})</span>
            <div className="ask-mode-switch" role="group" aria-label="快捷项点击方式">
              <button
                type="button"
                data-testid="ask-mode-send"
                className={`ask-mode-btn ${chipClickMode === "send" ? "is-active" : ""}`}
                title="单击快捷项直接拼合发送（按住 Shift+点击可改为填入微调）"
                onClick={() => handleToggleClickMode("send")}
              >
                ⚡ 点即直发
              </button>
              <button
                type="button"
                data-testid="ask-mode-fill"
                className={`ask-mode-btn ${chipClickMode === "fill" ? "is-active" : ""}`}
                title="单击快捷项先填入输入框微调（按住 Shift+点击可直接发送）"
                onClick={() => handleToggleClickMode("fill")}
              >
                📝 点即填入
              </button>
            </div>
          </div>

          <div className="ask-quick-tools">
            <button
              type="button"
              className="ask-tool-btn is-accent"
              data-testid="ask-add-prompt-btn"
              onClick={handleOpenAddEditor}
              title={
                hasDraftQuestion
                  ? "将当前输入框内容保存为新的快捷提问项"
                  : "新增一条自定义快捷提问项"
              }
            >
              {hasDraftQuestion ? "+ 存当前输入" : "+ 新增"}
            </button>
            <button
              type="button"
              className={`ask-tool-btn ${managing ? "is-active" : ""}`}
              data-testid="ask-manage-toggle"
              onClick={() => {
                setChipMenu(null);
                setManaging((v) => !v);
              }}
              title="管理全部快捷项（编辑、排序、删除、恢复默认）"
            >
              {managing ? "完成" : "管理"}
            </button>
            {onOpenAskSettings && (
              <button
                type="button"
                className="ask-tool-btn"
                data-testid="ask-open-settings-btn"
                onClick={onOpenAskSettings}
                title="在独立设置窗口中系统化管理快捷提问"
              >
                ⚙
              </button>
            )}
          </div>
        </div>

        {/* Inline Add / Edit Form */}
        {editor && (
          <div ref={editorBoxRef} className="ask-inline-editor" data-testid="ask-inline-editor">
            <div className="ask-inline-editor-row">
              <input
                ref={editorLabelRef}
                type="text"
                className="ask-editor-input"
                data-testid="ask-editor-label"
                placeholder="快捷名称（如：架构评审 / 翻译润色）"
                value={editor.label}
                onChange={(e) => setEditor({ ...editor, label: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                    e.preventDefault();
                    handleSaveEditor();
                  }
                }}
              />
              <button
                type="button"
                className="ask-tool-btn"
                title="在模板中插入 {{text}} 以自定义引用文字出现的位置"
                onClick={() =>
                  setEditor({
                    ...editor,
                    prompt: editor.prompt.includes("{{text}}")
                      ? editor.prompt
                      : `${editor.prompt}${editor.prompt ? " " : ""}{{text}}`,
                  })
                }
              >
                + {"{{text}}"}
              </button>
            </div>
            <textarea
              className="ask-editor-textarea"
              data-testid="ask-editor-prompt"
              rows={2}
              placeholder="提问模板或前缀（可用 {{text}} 指定引用内容插入位置，留空默认附在末尾）"
              value={editor.prompt}
              onChange={(e) => setEditor({ ...editor, prompt: e.target.value })}
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                  e.preventDefault();
                  handleSaveEditor();
                }
              }}
            />
            <div className="ask-inline-editor-actions">
              <span className="ask-editor-hint">
                {editor.mode === "add" ? "新增后立即持久化并同步至设置" : "修改后立即生效并同步至设置"}
              </span>
              <div className="ask-footer-btns">
                <button
                  type="button"
                  className="btn-ghost"
                  data-testid="ask-editor-cancel"
                  onClick={() => {
                    setEditor(null);
                    inputRef.current?.focus();
                  }}
                >
                  取消
                </button>
                <button
                  type="button"
                  className="btn-primary"
                  data-testid="ask-editor-save"
                  disabled={!editor.label.trim() && !editor.prompt.trim()}
                  onClick={handleSaveEditor}
                >
                  保存
                </button>
              </div>
            </div>
          </div>
        )}

        {/* Quick Prompts Display: Normal Chip Row vs Inline Manage List */}
        {managing ? (
          <div ref={managePanelRef} className="ask-manage-panel" data-testid="ask-manage-panel">
            {quickPrompts.length === 0 ? (
              <div className="ask-empty-chips">
                <span>暂无快捷提问项</span>
                <button type="button" className="btn-link" onClick={handleOpenAddEditor}>
                  + 新增一条
                </button>
              </div>
            ) : (
              <div className="ask-manage-list">
                {quickPrompts.map((chip, idx) => (
                  <div
                    key={chip.id}
                    className="ask-manage-row"
                    data-testid={`ask-manage-row-${chip.id}`}
                  >
                    <span className="ask-manage-idx">{idx < 9 ? `Alt+${idx + 1}` : `#${idx + 1}`}</span>
                    <div className="ask-manage-info">
                      <span className="ask-manage-label">{chip.label}</span>
                      <span className="ask-manage-prompt" title={chip.prompt}>
                        {chip.prompt}
                      </span>
                    </div>
                    <div className="ask-manage-btns">
                      <button
                        type="button"
                        className="ask-icon-btn"
                        data-testid={`ask-move-up-${chip.id}`}
                        disabled={idx === 0}
                        title="上移"
                        onClick={() => handleMoveChip(chip.id, "up")}
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        className="ask-icon-btn"
                        data-testid={`ask-move-down-${chip.id}`}
                        disabled={idx === quickPrompts.length - 1}
                        title="下移"
                        onClick={() => handleMoveChip(chip.id, "down")}
                      >
                        ↓
                      </button>
                      <button
                        type="button"
                        className="ask-icon-btn"
                        data-testid={`ask-manage-edit-${chip.id}`}
                        title="编辑"
                        onClick={() => handleOpenEditEditor(chip)}
                      >
                        ✎
                      </button>
                      <button
                        type="button"
                        className="ask-icon-btn is-danger"
                        data-testid={`ask-manage-del-${chip.id}`}
                        title="删除"
                        onClick={() => handleDeleteChip(chip.id)}
                      >
                        ✕
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
            <div className="ask-manage-footer">
              <button
                type="button"
                className={`ask-tool-btn ${confirmReset ? "is-danger-confirm" : ""}`}
                data-testid="ask-reset-defaults-btn"
                onClick={handleResetDefaults}
              >
                {confirmReset ? "再次点击确认恢复默认 6 项" : "↺ 恢复默认 6 项"}
              </button>
              <span className="ask-editor-hint">所有内置与自定义项均可自由编辑、排序或删除</span>
            </div>
          </div>
        ) : quickPrompts.length === 0 ? (
          <div className="ask-empty-chips" data-testid="ask-empty-chips">
            <span>当前没有快捷提问项</span>
            <button type="button" className="btn-link" onClick={handleOpenAddEditor}>
              + 添加第一条
            </button>
            <button
              type="button"
              className="btn-link"
              onClick={() => void onUpdateAskPreferences({ resetDefaults: true })}
            >
              ↺ 恢复默认 6 项
            </button>
          </div>
        ) : (
          <div className="ask-chip-row" data-testid="ask-chip-row">
            {quickPrompts.map((chip, idx) => (
              <div key={chip.id} className="ask-prompt-chip-wrap">
                <button
                  type="button"
                  className="ask-prompt-chip"
                  data-testid={`ask-chip-${chip.label}`}
                  data-prompt-id={chip.id}
                  onClick={(e) => triggerQuickPrompt(chip, e.shiftKey)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setChipMenu({
                      chip,
                      index: idx,
                      x: Math.min(e.clientX, window.innerWidth - 170),
                      y: Math.min(e.clientY, window.innerHeight - 190),
                    });
                  }}
                  title={
                    chipClickMode === "send"
                      ? `${idx < 9 ? `[Alt+${idx + 1}] ` : ""}左键直接发送「${chip.prompt}」（Shift+点击填入微调，右键编辑/删除）`
                      : `${idx < 9 ? `[Alt+${idx + 1}] ` : ""}左键填入输入框「${chip.prompt}」（Shift+点击直接发送，右键编辑/删除）`
                  }
                >
                  {idx < 9 && <span className="ask-chip-idx">{idx + 1}</span>}
                  <span>{chip.label}</span>
                </button>
                <button
                  type="button"
                  className="ask-chip-edit-btn"
                  data-testid={`ask-chip-edit-${chip.id}`}
                  aria-label={`编辑快捷项 ${chip.label}`}
                  title={`编辑「${chip.label}」`}
                  onClick={() => handleOpenEditEditor(chip)}
                >
                  ✎
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Right-click context menu on a quick prompt chip */}
      {chipMenu && (
        <div
          className="ask-chip-context-menu"
          data-testid="ask-chip-context-menu"
          style={{ left: chipMenu.x, top: chipMenu.y }}
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            className="ask-ctx-item"
            onClick={() => {
              const target = chipMenu.chip;
              setChipMenu(null);
              fillPromptIntoInput(target.prompt);
            }}
          >
            📝 填入输入框微调
          </button>
          <button
            type="button"
            className="ask-ctx-item"
            onClick={() => {
              const target = chipMenu.chip;
              setChipMenu(null);
              handleSend(target.prompt);
            }}
          >
            ⚡ 直接拼合发送
          </button>
          <div className="ask-ctx-sep" />
          <button
            type="button"
            className="ask-ctx-item"
            onClick={() => handleOpenEditEditor(chipMenu.chip)}
          >
            ✎ 编辑此快捷项
          </button>
          <button
            type="button"
            className="ask-ctx-item"
            disabled={chipMenu.index === 0}
            onClick={() => handleMoveChip(chipMenu.chip.id, "up")}
          >
            ← 向前移一位
          </button>
          <button
            type="button"
            className="ask-ctx-item"
            disabled={chipMenu.index === quickPrompts.length - 1}
            onClick={() => handleMoveChip(chipMenu.chip.id, "down")}
          >
            → 向后移一位
          </button>
          <button
            type="button"
            className="ask-ctx-item is-danger"
            onClick={() => handleDeleteChip(chipMenu.chip.id)}
          >
            ✕ 删除此快捷项
          </button>
        </div>
      )}

      <div className="ask-footer-row">
        <span className="ask-len-hint">
          {willOverflow
            ? urlOverflowPolicy === "copy_and_open_base"
              ? `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}：将按偏好复制全文并直开空白页`
              : urlOverflowPolicy === "truncate"
                ? `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}：将按偏好自动截断直搜`
                : `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}（超出 URL 上限）`
            : `合并长度 ${encodedLen} / ${urlMaxEncodedChars} 字节 · 可直发 URL`}
        </span>
        <div className="ask-footer-btns">
          <button
            type="button"
            className={`ask-container-pill ${openContainer === "popup" ? "is-popup" : ""}`}
            data-testid="ask-container-toggle"
            title="临时切换本次打开方式（不影响全局默认设置）"
            onClick={() => {
              setOpenContainer((prev) => (prev === "popup" ? "tab" : "popup"));
              inputRef.current?.focus();
            }}
          >
            {openContainer === "popup" ? "🪟 小弹窗打开" : "🗂 标签页打开"}
          </button>
          <button type="button" className="btn-ghost" onClick={onCancel}>
            取消 (Esc)
          </button>
          <button
            type="button"
            className="btn-primary"
            data-testid="ask-submit-btn"
            disabled={!combinedText}
            onClick={() => handleSend()}
          >
            发送提问 (Enter)
          </button>
        </div>
      </div>
    </section>
  );
}
