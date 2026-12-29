import { useCallback, useEffect, useId, useState } from "react";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  HandoffConnectionTestResult,
  InstalledPluginView,
  PluginMarketState,
  PluginSchemaField,
  RemoteHandoffSource,
} from "../types/protocol";

interface PluginMarketplaceTabProps {
  api: OmniBridgeApi;
  onToast: (ok: boolean, message: string) => void;
}

const PERMISSION_LABELS: Record<string, string> = {
  network_outbound: "外连网络",
  attention_window: "置顶提醒窗",
  audio_alert: "声音提示",
  browser_launch: "拉起浏览器",
};

function makeEmptyHandoffSource(index: number): RemoteHandoffSource {
  return {
    id: `source-${Date.now().toString(36)}-${index + 1}`,
    name: `远程接力源 ${index + 1}`,
    enabled: true,
    protocol: "omni.handoff.v1",
    endpointUrl: "",
    streamUrl: "",
    ackUrlTemplate: "",
    authHeaderName: "Authorization",
    authToken: "",
    hasAuthToken: false,
    transport: "sse_with_poll_fallback",
    pollIntervalSec: 30,
  };
}

function asSourcesArray(val: unknown): RemoteHandoffSource[] {
  if (!Array.isArray(val)) return [];
  return val
    .filter((item): item is Record<string, unknown> => Boolean(item) && typeof item === "object")
    .map((item, idx) => ({
      id: typeof item.id === "string" && item.id.trim() ? item.id : `source-${idx + 1}`,
      name: typeof item.name === "string" ? item.name : `远程接力源 ${idx + 1}`,
      enabled: item.enabled !== false,
      protocol: typeof item.protocol === "string" ? item.protocol : "omni.handoff.v1",
      endpointUrl: typeof item.endpointUrl === "string" ? item.endpointUrl : "",
      streamUrl: typeof item.streamUrl === "string" ? item.streamUrl : "",
      ackUrlTemplate: typeof item.ackUrlTemplate === "string" ? item.ackUrlTemplate : "",
      authHeaderName:
        typeof item.authHeaderName === "string" && item.authHeaderName.trim()
          ? item.authHeaderName
          : "Authorization",
      authToken: typeof item.authToken === "string" ? item.authToken : "",
      hasAuthToken: Boolean(item.hasAuthToken),
      clearAuthToken: Boolean(item.clearAuthToken),
      transport:
        typeof item.transport === "string" && item.transport.trim()
          ? item.transport
          : "sse_with_poll_fallback",
      pollIntervalSec:
        typeof item.pollIntervalSec === "number" && Number.isFinite(item.pollIntervalSec)
          ? item.pollIntervalSec
          : 30,
    }));
}

export function PluginMarketplaceTab({ api, onToast }: PluginMarketplaceTabProps) {
  const formIdPrefix = useId();
  const [market, setMarket] = useState<PluginMarketState | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [busyPluginId, setBusyPluginId] = useState<string | null>(null);
  const [expandedConfigId, setExpandedConfigId] = useState<string | null>(null);
  const [draftConfigs, setDraftConfigs] = useState<Record<string, Record<string, unknown>>>({});
  const [savingConfigId, setSavingConfigId] = useState<string | null>(null);

  // Uninstall confirmation inline state
  const [uninstallConfirm, setUninstallConfirm] = useState<{
    pluginId: string;
    keepConfig: boolean;
  } | null>(null);

  // Custom extra registry sources editor
  const [showSourcesDrawer, setShowSourcesDrawer] = useState(false);
  const [customSourceInput, setCustomSourceInput] = useState("");

  // Remote-handoff-alert paste JSON & test state
  const [pasteBoxPluginId, setPasteBoxPluginId] = useState<string | null>(null);
  const [pasteJsonText, setPasteJsonText] = useState("");
  const [pasteError, setPasteError] = useState<string | null>(null);
  const [revealedTokenIds, setRevealedTokenIds] = useState<Record<string, boolean>>({});
  const [testingSourceId, setTestingSourceId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<{
    sourceId: string;
    ok: boolean;
    result?: HandoffConnectionTestResult;
    error?: string;
  } | null>(null);

  const syncDraftsFromState = useCallback((next: PluginMarketState) => {
    setMarket(next);
    setDraftConfigs((prev) => {
      const updated: Record<string, Record<string, unknown>> = {};
      for (const inst of next.installed) {
        // Always refresh from backend sanitized snapshot after save/install; preserve untouched drafts
        updated[inst.id] = { ...(inst.config ?? {}) };
      }
      // Keep any open draft only if we did not explicitly reload; here fresh load replaces cleanly
      void prev;
      return updated;
    });
  }, []);

  const loadMarket = useCallback(
    async (forceRefresh = false) => {
      if (forceRefresh) setRefreshing(true);
      else setLoading(true);
      try {
        const state = await api.getPluginMarketState(forceRefresh);
        syncDraftsFromState(state);
        if (forceRefresh) {
          onToast(true, `已刷新插件市场（${state.catalogSourceNote}）`);
        }
      } catch (err) {
        onToast(false, `加载插件市场失败: ${String(err)}`);
      } finally {
        setLoading(false);
        setRefreshing(false);
      }
    },
    [api, onToast, syncDraftsFromState],
  );

  useEffect(() => {
    let active = true;
    void loadMarket(false);
    let unlisten: (() => void) | null = null;
    void api.onPluginsUpdated(() => {
      if (!active) return;
      void api
        .getPluginMarketState(false)
        .then((next) => {
          if (active) setMarket(next);
        })
        .catch(() => {});
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [api, loadMarket]);

  const handleInstallOrUpgrade = async (pluginId: string, isUpgrade: boolean) => {
    setBusyPluginId(pluginId);
    try {
      const next = await api.installPlugin(pluginId);
      syncDraftsFromState(next);
      setExpandedConfigId(pluginId);
      onToast(true, isUpgrade ? `已校验 SHA256 并升级插件 ${pluginId}` : `已校验 SHA256 并安装插件 ${pluginId}`);
    } catch (err) {
      onToast(false, `安装插件失败: ${String(err)}`);
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleToggleEnabled = async (pluginId: string, enabled: boolean) => {
    setBusyPluginId(pluginId);
    try {
      const next = await api.setPluginEnabled(pluginId, enabled);
      syncDraftsFromState(next);
      onToast(true, enabled ? "插件已启用" : "插件已停用（后台监听与网络连接已停止）");
    } catch (err) {
      onToast(false, `切换插件状态失败: ${String(err)}`);
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleConfirmUninstall = async () => {
    if (!uninstallConfirm) return;
    const { pluginId, keepConfig } = uninstallConfirm;
    setBusyPluginId(pluginId);
    try {
      const next = await api.uninstallPlugin(pluginId, keepConfig);
      syncDraftsFromState(next);
      setUninstallConfirm(null);
      if (expandedConfigId === pluginId) setExpandedConfigId(null);
      onToast(
        true,
        keepConfig
          ? `已卸载 ${pluginId}（已保留本地配置以便重装复用）`
          : `已彻底卸载 ${pluginId} 并清理本地配置`,
      );
    } catch (err) {
      onToast(false, `卸载插件失败: ${String(err)}`);
    } finally {
      setBusyPluginId(null);
    }
  };

  const updateDraftField = (pluginId: string, key: string, value: unknown) => {
    setDraftConfigs((prev) => ({
      ...prev,
      [pluginId]: {
        ...(prev[pluginId] ?? {}),
        [key]: value,
      },
    }));
  };

  const handleSaveConfig = async (pluginId: string, e: React.FormEvent) => {
    e.preventDefault();
    const draft = draftConfigs[pluginId] ?? {};
    setSavingConfigId(pluginId);
    try {
      const next = await api.savePluginConfig(pluginId, draft);
      syncDraftsFromState(next);
      onToast(true, "插件配置已保存并生效（凭据仅存本机）");
    } catch (err) {
      onToast(false, `保存插件配置失败: ${String(err)}`);
    } finally {
      setSavingConfigId(null);
    }
  };

  const handleAddCustomSource = async () => {
    const trimmed = customSourceInput.trim();
    if (!trimmed) return;
    if (
      !trimmed.startsWith("https://") &&
      !trimmed.startsWith("http://") &&
      !trimmed.startsWith("file://")
    ) {
      onToast(false, "市场源 URL 必须以 https://、http:// 或 file:// 开头");
      return;
    }
    const existing = market?.customSources ?? [];
    const nextList = Array.from(new Set([...existing, trimmed]));
    setRefreshing(true);
    try {
      const next = await api.updatePluginMarketSources(nextList);
      syncDraftsFromState(next);
      setCustomSourceInput("");
      onToast(true, "已添加自定义市场源并刷新列表");
    } catch (err) {
      onToast(false, `更新市场源失败: ${String(err)}`);
    } finally {
      setRefreshing(false);
    }
  };

  const handleRemoveCustomSource = async (urlToRemove: string) => {
    const nextList = (market?.customSources ?? []).filter((u) => u !== urlToRemove);
    setRefreshing(true);
    try {
      const next = await api.updatePluginMarketSources(nextList);
      syncDraftsFromState(next);
      onToast(true, "已移除自定义市场源");
    } catch (err) {
      onToast(false, `移除市场源失败: ${String(err)}`);
    } finally {
      setRefreshing(false);
    }
  };

  const handleOpenPasteJson = async (pluginId: string) => {
    setPasteError(null);
    setPasteBoxPluginId((cur) => (cur === pluginId ? null : pluginId));
    // Try auto-reading clipboard when available (zero-friction 1-click paste)
    if (typeof navigator !== "undefined" && navigator.clipboard?.readText) {
      try {
        const clip = await navigator.clipboard.readText();
        if (clip && clip.trim().startsWith("{") && clip.includes("endpointUrl")) {
          setPasteJsonText(clip.trim());
        }
      } catch {
        // Ignore clipboard permission errors; user can Ctrl+V in textarea
      }
    }
  };

  const handleApplyPastedJson = async (pluginId: string) => {
    setPasteError(null);
    try {
      const parsed = await api.parseHandoffConfigJson(pasteJsonText);
      const currentDraft = draftConfigs[pluginId] ?? {};
      const sources = asSourcesArray(currentDraft.sources);
      const existingIdx = sources.findIndex(
        (s) => s.endpointUrl.trim() === parsed.endpointUrl.trim(),
      );
      const nextSource: RemoteHandoffSource = {
        id:
          existingIdx >= 0
            ? sources[existingIdx].id
            : `source-${Date.now().toString(36)}`,
        name: parsed.name,
        enabled: true,
        protocol: parsed.protocol,
        endpointUrl: parsed.endpointUrl,
        streamUrl: parsed.streamUrl,
        ackUrlTemplate: parsed.ackUrlTemplate,
        authHeaderName: parsed.authHeaderName || "Authorization",
        authToken: parsed.authToken,
        hasAuthToken: Boolean(parsed.authToken),
        transport: parsed.streamUrl ? "sse_with_poll_fallback" : "poll",
        pollIntervalSec: parsed.pollIntervalSec || 30,
      };
      const nextSources =
        existingIdx >= 0
          ? sources.map((s, idx) => (idx === existingIdx ? nextSource : s))
          : [...sources, nextSource];

      const updatedDraft: Record<string, unknown> = {
        ...currentDraft,
        sources: nextSources,
        minPriority: parsed.minPriority,
        ignoreRateLimited: parsed.ignoreRateLimited,
      };
      setDraftConfigs((prev) => ({
        ...prev,
        [pluginId]: updatedDraft,
      }));
      setPasteBoxPluginId(null);
      setPasteJsonText("");
      onToast(
        true,
        `已自动填入「${parsed.name}」的 9 项协议配置，点击下方「保存配置」即刻生效`,
      );
    } catch (err) {
      setPasteError(String(err));
    }
  };

  const handleTestSource = async (pluginId: string, source: RemoteHandoffSource) => {
    if (!source.endpointUrl.trim()) {
      onToast(false, "请先填写快照端点 URL（endpointUrl）");
      return;
    }
    const draft = draftConfigs[pluginId] ?? {};
    setTestingSourceId(source.id);
    setTestResult(null);
    try {
      const res = await api.testHandoffSource(
        source,
        typeof draft.minPriority === "string" ? draft.minPriority : undefined,
        typeof draft.ignoreRateLimited === "boolean" ? draft.ignoreRateLimited : undefined,
      );
      setTestResult({ sourceId: source.id, ok: true, result: res });
      onToast(true, res.message);
    } catch (err) {
      setTestResult({ sourceId: source.id, ok: false, error: String(err) });
      onToast(false, `测试连接失败: ${String(err)}`);
    } finally {
      setTestingSourceId(null);
    }
  };

  const handleTriggerLocalTestAlert = async () => {
    try {
      await api.triggerLocalTestAttentionAlert();
      onToast(true, "已弹出本地置顶强提醒测试大窗");
    } catch (err) {
      onToast(false, `发送本地测试弹窗失败: ${String(err)}`);
    }
  };

  const installedIds = new Set((market?.installed ?? []).map((p) => p.id));

  const renderHandoffSourcesField = (
    pluginId: string,
    field: PluginSchemaField,
    draft: Record<string, unknown>,
  ) => {
    const sources = asSourcesArray(draft[field.key]);

    const patchSource = (idx: number, patch: Partial<RemoteHandoffSource>) => {
      const next = sources.map((s, i) => (i === idx ? { ...s, ...patch } : s));
      updateDraftField(pluginId, field.key, next);
    };

    const removeSource = (idx: number) => {
      const next = sources.filter((_, i) => i !== idx);
      updateDraftField(pluginId, field.key, next);
    };

    const addEmptySource = () => {
      updateDraftField(pluginId, field.key, [...sources, makeEmptyHandoffSource(sources.length)]);
    };

    return (
      <fieldset key={field.key} className="plugin-fieldset" data-testid="plugin-handoff-sources">
        <legend className="plugin-fieldset-legend">
          <span>{field.label}</span>
          <button
            type="button"
            className="btn-secondary btn-compact"
            data-testid="btn-add-handoff-source"
            onClick={addEmptySource}
          >
            + 新增来源
          </button>
        </legend>
        {field.description && <p className="plugin-field-hint">{field.description}</p>}

        {sources.length === 0 ? (
          <div className="plugin-empty-subcard">
            尚未配置远程来源。可直接点击上方「📋 一键粘贴服务端配置 JSON」或点右侧「+ 新增来源」。
          </div>
        ) : (
          <div className="plugin-source-list">
            {sources.map((src, idx) => {
              const revealed = Boolean(revealedTokenIds[src.id]);
              const isTesting = testingSourceId === src.id;
              const nameId = `${formIdPrefix}-${src.id}-name`;
              const epId = `${formIdPrefix}-${src.id}-ep`;
              const streamId = `${formIdPrefix}-${src.id}-stream`;
              const ackId = `${formIdPrefix}-${src.id}-ack`;
              const hdrId = `${formIdPrefix}-${src.id}-hdr`;
              const tokId = `${formIdPrefix}-${src.id}-tok`;
              const transId = `${formIdPrefix}-${src.id}-trans`;
              const pollId = `${formIdPrefix}-${src.id}-poll`;

              return (
                <div
                  key={src.id}
                  className="plugin-source-card"
                  data-testid={`handoff-source-card-${idx}`}
                >
                  <div className="plugin-source-head">
                    <div className="plugin-source-title-wrap">
                      <label className="toggle-switch is-mini">
                        <input
                          type="checkbox"
                          aria-label={`启用来源 ${src.name || idx + 1}`}
                          checked={src.enabled}
                          onChange={(e) => patchSource(idx, { enabled: e.target.checked })}
                        />
                        <span className="toggle-slider" />
                      </label>
                      <span className="plugin-source-badge">来源 #{idx + 1}</span>
                      <span className="plugin-source-name-preview">{src.name || "未命名来源"}</span>
                    </div>
                    <div className="plugin-source-head-actions">
                      <button
                        type="button"
                        className="btn-secondary btn-compact"
                        data-testid={`btn-test-source-${idx}`}
                        disabled={isTesting}
                        onClick={() => void handleTestSource(pluginId, src)}
                      >
                        {isTesting ? "测试中..." : "🔌 测试连接"}
                      </button>
                      <button
                        type="button"
                        className="btn-danger-ghost btn-compact"
                        data-testid={`btn-remove-source-${idx}`}
                        onClick={() => removeSource(idx)}
                      >
                        删除
                      </button>
                    </div>
                  </div>

                  <div className="plugin-source-grid">
                    <div className="plugin-form-field">
                      <label htmlFor={nameId}>来源名称</label>
                      <input
                        id={nameId}
                        type="text"
                        className="settings-input is-full"
                        value={src.name}
                        placeholder="例如：我的自动化工作台"
                        onChange={(e) => patchSource(idx, { name: e.target.value })}
                      />
                    </div>

                    <div className="plugin-form-field">
                      <label htmlFor={transId}>传输模式</label>
                      <select
                        id={transId}
                        className="settings-select is-full"
                        value={src.transport}
                        onChange={(e) => patchSource(idx, { transport: e.target.value })}
                      >
                        <option value="sse_with_poll_fallback">SSE 实时流＋轮询兜底（推荐）</option>
                        <option value="poll">仅定时轮询</option>
                      </select>
                    </div>

                    <div className="plugin-form-field is-span-2">
                      <label htmlFor={epId}>快照端点 URL (endpointUrl) *</label>
                      <input
                        id={epId}
                        type="url"
                        required
                        className="settings-input is-full"
                        autoCorrect="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        value={src.endpointUrl}
                        placeholder="https://your-service.example.com/api/integrations/handoff-alerts"
                        onChange={(e) => patchSource(idx, { endpointUrl: e.target.value })}
                      />
                    </div>

                    <div className="plugin-form-field is-span-2">
                      <label htmlFor={streamId}>SSE 实时流 URL (streamUrl，可选)</label>
                      <input
                        id={streamId}
                        type="url"
                        className="settings-input is-full"
                        autoCorrect="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        value={src.streamUrl}
                        placeholder="https://your-service.example.com/api/integrations/handoff-alerts/stream"
                        onChange={(e) => patchSource(idx, { streamUrl: e.target.value })}
                      />
                    </div>

                    <div className="plugin-form-field is-span-2">
                      <label htmlFor={ackId}>回执模板 URL (ackUrlTemplate，可选)</label>
                      <input
                        id={ackId}
                        type="text"
                        className="settings-input is-full"
                        autoCorrect="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        value={src.ackUrlTemplate}
                        placeholder="https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack"
                        onChange={(e) => patchSource(idx, { ackUrlTemplate: e.target.value })}
                      />
                    </div>

                    <div className="plugin-form-field">
                      <label htmlFor={hdrId}>鉴权请求头名称</label>
                      <input
                        id={hdrId}
                        type="text"
                        className="settings-input is-full"
                        autoCorrect="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        value={src.authHeaderName}
                        placeholder="Authorization"
                        onChange={(e) => patchSource(idx, { authHeaderName: e.target.value })}
                      />
                    </div>

                    <div className="plugin-form-field">
                      <label htmlFor={pollId}>兜底轮询间隔（秒，≥10）</label>
                      <input
                        id={pollId}
                        type="number"
                        min={10}
                        max={3600}
                        className="settings-input is-full"
                        value={src.pollIntervalSec}
                        onChange={(e) =>
                          patchSource(idx, {
                            pollIntervalSec: Math.max(10, Number(e.target.value) || 30),
                          })
                        }
                      />
                    </div>

                    <div className="plugin-form-field is-span-2">
                      <div className="plugin-label-row">
                        <label htmlFor={tokId}>
                          独立鉴权令牌 (authToken)
                          {src.hasAuthToken && !src.authToken && !src.clearAuthToken && (
                            <span className="plugin-secret-saved-badge">🔒 已安全保存</span>
                          )}
                        </label>
                        <button
                          type="button"
                          className="plugin-inline-link"
                          aria-pressed={revealed}
                          onClick={() =>
                            setRevealedTokenIds((prev) => ({ ...prev, [src.id]: !prev[src.id] }))
                          }
                        >
                          {revealed ? "隐藏输入" : "显示输入"}
                        </button>
                      </div>
                      <input
                        id={tokId}
                        type={revealed ? "text" : "password"}
                        className="settings-input is-full"
                        autoComplete="off"
                        autoCorrect="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        value={src.authToken}
                        placeholder={
                          src.hasAuthToken && !src.clearAuthToken
                            ? "••••••••••••（已安全保存；留空保持原令牌，填入新值则覆盖）"
                            : "粘贴服务端生成的独立 Bearer Token"
                        }
                        onChange={(e) =>
                          patchSource(idx, {
                            authToken: e.target.value,
                            clearAuthToken: false,
                          })
                        }
                      />
                    </div>
                  </div>

                  {testResult && testResult.sourceId === src.id && (
                    <div
                      className={`plugin-test-banner ${testResult.ok ? "is-ok" : "is-err"}`}
                      role="status"
                      aria-live="polite"
                      data-testid="handoff-test-result"
                    >
                      {testResult.ok
                        ? `✓ ${testResult.result?.message ?? "连接成功"}`
                        : `! ${testResult.error}`}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </fieldset>
    );
  };

  const renderGenericSchemaField = (
    pluginId: string,
    field: PluginSchemaField,
    draft: Record<string, unknown>,
  ) => {
    if (field.type === "handoff_sources") {
      return renderHandoffSourcesField(pluginId, field, draft);
    }

    const inputId = `${formIdPrefix}-${pluginId}-${field.key}`;
    const descId = `${inputId}-desc`;
    const curVal = draft[field.key] !== undefined ? draft[field.key] : field.default;

    if (field.type === "boolean") {
      return (
        <div key={field.key} className="setting-row plugin-schema-row">
          <div className="setting-row-info">
            <label className="setting-row-title" htmlFor={inputId}>
              {field.label}
            </label>
            {field.description && (
              <div id={descId} className="setting-row-desc">
                {field.description}
              </div>
            )}
          </div>
          <div className="setting-row-control">
            <label className="toggle-switch">
              <input
                id={inputId}
                type="checkbox"
                aria-describedby={field.description ? descId : undefined}
                data-testid={`plugin-field-${field.key}`}
                checked={Boolean(curVal)}
                onChange={(e) => updateDraftField(pluginId, field.key, e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
          </div>
        </div>
      );
    }

    if (field.type === "select") {
      return (
        <div key={field.key} className="setting-row plugin-schema-row">
          <div className="setting-row-info">
            <label className="setting-row-title" htmlFor={inputId}>
              {field.label}
            </label>
            {field.description && (
              <div id={descId} className="setting-row-desc">
                {field.description}
              </div>
            )}
          </div>
          <div className="setting-row-control">
            <select
              id={inputId}
              className="settings-select is-wide"
              aria-describedby={field.description ? descId : undefined}
              data-testid={`plugin-field-${field.key}`}
              value={String(curVal ?? "")}
              onChange={(e) => updateDraftField(pluginId, field.key, e.target.value)}
            >
              {(field.options ?? []).map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        </div>
      );
    }

    if (field.type === "number") {
      return (
        <div key={field.key} className="setting-row plugin-schema-row">
          <div className="setting-row-info">
            <label className="setting-row-title" htmlFor={inputId}>
              {field.label}
            </label>
            {field.description && (
              <div id={descId} className="setting-row-desc">
                {field.description}
              </div>
            )}
          </div>
          <div className="setting-row-control">
            <input
              id={inputId}
              type="number"
              className="settings-input is-compact-num"
              min={field.min}
              max={field.max}
              aria-describedby={field.description ? descId : undefined}
              data-testid={`plugin-field-${field.key}`}
              value={typeof curVal === "number" ? curVal : Number(curVal ?? field.default ?? 0)}
              onChange={(e) => {
                const n = Number(e.target.value);
                updateDraftField(pluginId, field.key, Number.isFinite(n) ? n : field.default ?? 0);
              }}
            />
          </div>
        </div>
      );
    }

    // Generic text / url / password field
    const isPassword = field.type === "password";
    const hasSecret = isPassword && Boolean(draft[`has_${field.key}`]);
    return (
      <div key={field.key} className="setting-row plugin-schema-row">
        <div className="setting-row-info">
          <label className="setting-row-title" htmlFor={inputId}>
            {field.label}
          </label>
          {field.description && (
            <div id={descId} className="setting-row-desc">
              {field.description}
            </div>
          )}
        </div>
        <div className="setting-row-control">
          <input
            id={inputId}
            type={isPassword ? "password" : field.type === "url" ? "url" : "text"}
            className="settings-input"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="none"
            spellCheck={false}
            aria-describedby={field.description ? descId : undefined}
            data-testid={`plugin-field-${field.key}`}
            value={String(curVal ?? "")}
            placeholder={
              hasSecret ? "••••••••（已保存，留空保留）" : field.placeholder ?? ""
            }
            onChange={(e) => updateDraftField(pluginId, field.key, e.target.value)}
          />
        </div>
      </div>
    );
  };

  const renderInstalledCard = (plugin: InstalledPluginView) => {
    const isExpanded = expandedConfigId === plugin.id;
    const isBusy = busyPluginId === plugin.id;
    const draft = draftConfigs[plugin.id] ?? plugin.config ?? {};
    const isHandoff = plugin.id === "remote-handoff-alert";
    const rt = isHandoff ? market?.handoffRuntime : undefined;

    const statusBadge = !plugin.enabled
      ? { cls: "is-off", text: "○ 已停用（零开销）" }
      : isHandoff && rt?.dndEnabled
        ? { cls: "is-warn", text: "🔕 免打扰已暂停" }
        : isHandoff && rt?.running
          ? rt.connectedSources > 0
            ? { cls: "is-ok", text: `● 实时监听中 (${rt.connectedSources}/${rt.activeSources})` }
            : rt.lastError
              ? { cls: "is-err", text: "⚠ 连接异常" }
              : { cls: "is-info", text: "◌ 连接中..." }
          : isHandoff
            ? { cls: "is-muted", text: "○ 待配置远程来源" }
            : { cls: "is-ok", text: "● 已启用" };

    const sources = isHandoff ? asSourcesArray(draft.sources) : [];

    return (
      <div
        key={plugin.id}
        className={`plugin-card is-installed ${isExpanded ? "is-expanded" : ""}`}
        data-testid={`installed-plugin-card-${plugin.id}`}
      >
        <div className="plugin-card-head">
          <div className="plugin-card-identity">
            <span className="plugin-card-icon" aria-hidden="true">
              {plugin.icon || "🧩"}
            </span>
            <div className="plugin-card-meta">
              <div className="plugin-card-title-row">
                <span className="plugin-card-name">{plugin.name}</span>
                <span className="plugin-ver-pill">v{plugin.version}</span>
                <span className={`plugin-status-pill ${statusBadge.cls}`}>
                  {statusBadge.text}
                </span>
                {plugin.hasUpdate && plugin.latestVersion && (
                  <button
                    type="button"
                    className="btn-primary btn-compact"
                    data-testid={`btn-upgrade-plugin-${plugin.id}`}
                    disabled={isBusy}
                    onClick={() => void handleInstallOrUpgrade(plugin.id, true)}
                  >
                    ⬆ 升级至 v{plugin.latestVersion}
                  </button>
                )}
              </div>
              <p className="plugin-card-desc">{plugin.description}</p>
            </div>
          </div>

          <div className="plugin-card-actions">
            <label className="toggle-switch" title={plugin.enabled ? "停用插件" : "启用插件"}>
              <input
                type="checkbox"
                aria-label={`启用插件 ${plugin.name}`}
                data-testid={`toggle-plugin-enabled-${plugin.id}`}
                checked={plugin.enabled}
                disabled={isBusy}
                onChange={(e) => void handleToggleEnabled(plugin.id, e.target.checked)}
              />
              <span className="toggle-slider" />
            </label>
            <button
              type="button"
              className={`btn-secondary btn-compact ${isExpanded ? "is-active-outline" : ""}`}
              data-testid={`btn-config-plugin-${plugin.id}`}
              aria-expanded={isExpanded}
              onClick={() => setExpandedConfigId(isExpanded ? null : plugin.id)}
            >
              {isExpanded ? "收起配置" : "⚙ 配置"}
            </button>
            <button
              type="button"
              className="btn-danger-ghost btn-compact"
              data-testid={`btn-uninstall-plugin-${plugin.id}`}
              disabled={isBusy}
              onClick={() =>
                setUninstallConfirm({ pluginId: plugin.id, keepConfig: true })
              }
            >
              卸载
            </button>
          </div>
        </div>

        {uninstallConfirm?.pluginId === plugin.id && (
          <div className="plugin-uninstall-confirm" data-testid="plugin-uninstall-confirm">
            <div className="plugin-uninstall-copy">
              <strong>确认卸载「{plugin.name}」？</strong>
              <label className="plugin-keep-cfg-check">
                <input
                  type="checkbox"
                  data-testid="checkbox-keep-plugin-config"
                  checked={uninstallConfirm.keepConfig}
                  onChange={(e) =>
                    setUninstallConfirm({
                      pluginId: plugin.id,
                      keepConfig: e.target.checked,
                    })
                  }
                />
                <span>保留本机配置文件（重装时免重新填写端址与令牌）</span>
              </label>
            </div>
            <div className="plugin-uninstall-btns">
              <button
                type="button"
                className="btn-secondary btn-compact"
                onClick={() => setUninstallConfirm(null)}
              >
                取消
              </button>
              <button
                type="button"
                className="btn-danger btn-compact"
                data-testid="btn-confirm-uninstall"
                disabled={isBusy}
                onClick={() => void handleConfirmUninstall()}
              >
                确认卸载
              </button>
            </div>
          </div>
        )}

        {isExpanded && (
          <form
            className="plugin-config-form"
            aria-label={`${plugin.name} 配置`}
            data-testid={`plugin-config-form-${plugin.id}`}
            onSubmit={(e) => void handleSaveConfig(plugin.id, e)}
          >
            {isHandoff && (
              <div className="plugin-quick-toolbar">
                <button
                  type="button"
                  className="btn-secondary"
                  data-testid="btn-open-paste-handoff-json"
                  onClick={() => void handleOpenPasteJson(plugin.id)}
                >
                  📋 一键粘贴服务端配置 JSON
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  data-testid="btn-quick-test-handoff"
                  disabled={sources.length === 0 || testingSourceId !== null}
                  onClick={() => {
                    const target = sources.find((s) => s.enabled) ?? sources[0];
                    if (target) void handleTestSource(plugin.id, target);
                  }}
                >
                  🔌 测试连接
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  data-testid="btn-local-test-alert"
                  onClick={() => void handleTriggerLocalTestAlert()}
                >
                  🔔 发送本地测试弹窗
                </button>
              </div>
            )}

            {pasteBoxPluginId === plugin.id && (
              <div className="plugin-paste-box" data-testid="handoff-paste-json-box">
                <label htmlFor={`${formIdPrefix}-paste-json`} className="plugin-paste-label">
                  粘贴服务端导出的 9 字段 <code>omni.handoff.v1</code> 配置 JSON：
                </label>
                <textarea
                  id={`${formIdPrefix}-paste-json`}
                  className="plugin-paste-textarea"
                  data-testid="handoff-paste-json-textarea"
                  rows={6}
                  autoCorrect="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  value={pasteJsonText}
                  placeholder={`{\n  "protocol": "omni.handoff.v1",\n  "endpointUrl": "https://your-service.example.com/api/integrations/handoff-alerts",\n  "streamUrl": "https://your-service.example.com/api/integrations/handoff-alerts/stream",\n  "ackUrlTemplate": "https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack",\n  "authHeaderName": "Authorization",\n  "authToken": "<independent-revocable-token>",\n  "pollIntervalSec": 30,\n  "minPriority": "P1",\n  "ignoreRateLimited": true\n}`}
                  onChange={(e) => setPasteJsonText(e.target.value)}
                />
                {pasteError && (
                  <div className="plugin-paste-err" role="alert">
                    {pasteError}
                  </div>
                )}
                <div className="plugin-paste-actions">
                  <button
                    type="button"
                    className="btn-secondary btn-compact"
                    onClick={() => {
                      setPasteBoxPluginId(null);
                      setPasteError(null);
                    }}
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    className="btn-primary btn-compact"
                    data-testid="btn-apply-paste-json"
                    onClick={() => void handleApplyPastedJson(plugin.id)}
                  >
                    解析并自动填入
                  </button>
                </div>
              </div>
            )}

            <div className="plugin-schema-fields">
              {(plugin.schema?.fields ?? []).map((field) =>
                renderGenericSchemaField(plugin.id, field, draft),
              )}
            </div>

            {isHandoff && rt?.lastError && (
              <div className="plugin-test-banner is-err" role="status">
                最近连接诊断：{rt.lastError}
              </div>
            )}

            <div className="plugin-form-footer">
              <span className="plugin-sha-footnote" title={plugin.packageSha256}>
                SHA-256 已校验：{plugin.packageSha256.slice(0, 12)}…
              </span>
              <button
                type="submit"
                className="btn-primary"
                data-testid={`btn-save-plugin-config-${plugin.id}`}
                disabled={savingConfigId === plugin.id}
              >
                {savingConfigId === plugin.id ? "保存中..." : "💾 保存配置并应用"}
              </button>
            </div>
          </form>
        )}
      </div>
    );
  };

  return (
    <div className="settings-page plugin-market-page" data-testid="settings-plugins-page">
      <header className="settings-page-header plugin-market-header">
        <div>
          <h2>插件市场</h2>
          <p>
            薄宿主＋可选插件扩展体系：按需一键安装并 SHA-256 校验，未安装或停用时零后台监听、零网络开销。
          </p>
        </div>
        <div className="plugin-header-actions">
          <button
            type="button"
            className="btn-secondary btn-compact"
            data-testid="btn-toggle-custom-sources"
            aria-expanded={showSourcesDrawer}
            onClick={() => setShowSourcesDrawer((v) => !v)}
          >
            📡 市场源 ({(market?.customSources.length ?? 0) + 1})
          </button>
          <button
            type="button"
            className="btn-secondary btn-compact"
            data-testid="btn-refresh-plugin-market"
            disabled={refreshing || loading}
            onClick={() => void loadMarket(true)}
          >
            {refreshing ? "刷新中..." : "🔄 检查更新"}
          </button>
        </div>
      </header>

      {showSourcesDrawer && (
        <div className="plugin-sources-drawer" data-testid="plugin-custom-sources-drawer">
          <div className="plugin-sources-drawer-title">自定义插件市场源 URL</div>
          <div className="plugin-sources-drawer-desc">
            默认内置官方公有市场源；可附加私有或社区 <code>plugins.json</code> 源地址。
          </div>
          <div className="plugin-sources-add-row">
            <input
              type="url"
              className="settings-input is-full"
              data-testid="input-custom-market-source"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              value={customSourceInput}
              placeholder="https://example.com/omni-registry/plugins.json"
              onChange={(e) => setCustomSourceInput(e.target.value)}
            />
            <button
              type="button"
              className="btn-primary btn-compact"
              data-testid="btn-add-custom-market-source"
              onClick={() => void handleAddCustomSource()}
            >
              添加源
            </button>
          </div>
          {(market?.customSources ?? []).length > 0 && (
            <ul className="plugin-custom-sources-list">
              {(market?.customSources ?? []).map((srcUrl) => (
                <li key={srcUrl} className="plugin-custom-source-item">
                  <code>{srcUrl}</code>
                  <button
                    type="button"
                    className="btn-danger-ghost btn-compact"
                    onClick={() => void handleRemoveCustomSource(srcUrl)}
                  >
                    移除
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* ZONE 1: Installed Plugins (Distinct Framed Region) */}
      <section
        className="plugin-zone-frame is-installed-zone"
        aria-labelledby="zone-installed-heading"
        data-testid="plugins-installed-section"
      >
        <div className="plugin-zone-header">
          <div className="plugin-zone-title-wrap">
            <h3 id="zone-installed-heading">已安装插件</h3>
            <span className="plugin-zone-count">{market?.installed.length ?? 0}</span>
          </div>
          <span className="plugin-zone-sub">
            安装路径：%LOCALAPPDATA%\OmniAssistant\plugins\
          </span>
        </div>

        {loading && !market ? (
          <div className="plugin-empty-state">正在读取已安装插件...</div>
        ) : (market?.installed.length ?? 0) === 0 ? (
          <div className="plugin-empty-state" data-testid="plugins-installed-empty">
            尚未安装任何可选插件。未安装时后台零常驻线程与网络连接；可在下方「在线市场」按需一键安装。
          </div>
        ) : (
          <div className="plugin-card-list">
            {(market?.installed ?? []).map((plugin) => renderInstalledCard(plugin))}
          </div>
        )}
      </section>

      {/* ZONE 2: Online Marketplace Catalog (Distinct Framed Region) */}
      <section
        className="plugin-zone-frame is-catalog-zone"
        aria-labelledby="zone-catalog-heading"
        data-testid="plugins-catalog-section"
      >
        <div className="plugin-zone-header">
          <div className="plugin-zone-title-wrap">
            <h3 id="zone-catalog-heading">在线市场</h3>
            <span className="plugin-zone-count">{market?.catalog.length ?? 0}</span>
          </div>
          <span className="plugin-zone-sub">
            {market?.catalogSourceNote ?? "官方市场"}
          </span>
        </div>

        {loading && !market ? (
          <div className="plugin-empty-state">正在拉取在线市场目录...</div>
        ) : (market?.catalog.length ?? 0) === 0 ? (
          <div className="plugin-empty-state">当前市场暂无可用插件。</div>
        ) : (
          <div className="plugin-card-list">
            {(market?.catalog ?? []).map((item) => {
              const isInstalled = installedIds.has(item.id);
              const instRec = (market?.installed ?? []).find((p) => p.id === item.id);
              const isBusy = busyPluginId === item.id;
              return (
                <div
                  key={item.id}
                  className="plugin-card is-catalog"
                  data-testid={`catalog-plugin-card-${item.id}`}
                >
                  <div className="plugin-card-head">
                    <div className="plugin-card-identity">
                      <span className="plugin-card-icon" aria-hidden="true">
                        {item.icon || "🧩"}
                      </span>
                      <div className="plugin-card-meta">
                        <div className="plugin-card-title-row">
                          <span className="plugin-card-name">{item.name}</span>
                          <span className="plugin-ver-pill">v{item.version}</span>
                          {item.isOfficial && (
                            <span className="plugin-official-badge">官方认证</span>
                          )}
                          {item.protocol && (
                            <span className="plugin-proto-badge">{item.protocol}</span>
                          )}
                        </div>
                        <p className="plugin-card-desc">{item.description}</p>
                        <div className="plugin-meta-chips">
                          {item.permissions.map((perm) => (
                            <span key={perm} className="plugin-perm-chip">
                              {PERMISSION_LABELS[perm] ?? perm}
                            </span>
                          ))}
                          <span className="plugin-perm-chip is-sha">✓ SHA-256</span>
                        </div>
                      </div>
                    </div>

                    <div className="plugin-card-actions">
                      {!isInstalled ? (
                        <button
                          type="button"
                          className="btn-primary"
                          data-testid={`btn-install-plugin-${item.id}`}
                          disabled={isBusy}
                          onClick={() => void handleInstallOrUpgrade(item.id, false)}
                        >
                          {isBusy ? "安装中..." : "⬇ 一键安装"}
                        </button>
                      ) : instRec?.hasUpdate ? (
                        <button
                          type="button"
                          className="btn-primary"
                          data-testid={`btn-catalog-upgrade-${item.id}`}
                          disabled={isBusy}
                          onClick={() => void handleInstallOrUpgrade(item.id, true)}
                        >
                          {isBusy ? "升级中..." : `⬆ 升级 v${item.version}`}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn-secondary"
                          data-testid={`btn-catalog-configure-${item.id}`}
                          onClick={() => setExpandedConfigId(item.id)}
                        >
                          ✓ 已安装 · 去配置
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
