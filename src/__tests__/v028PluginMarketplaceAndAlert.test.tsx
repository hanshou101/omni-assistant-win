import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AttentionAlertWindow } from "../components/AttentionAlertWindow";
import { SettingsWindow } from "../components/SettingsWindow";
import { parseSettingsTab, SETTINGS_TABS, VALID_SETTINGS_TABS } from "../lib/settingsTabs";
import { resolveRootView } from "../main";
import type { AttentionAlertPayload, PluginMarketState } from "../types/protocol";
import { makeMockApi } from "./mockApi";

const MOCK_HANDOFF_SCHEMA = {
  schemaVersion: 1,
  pluginId: "remote-handoff-alert",
  title: "远程人工接力强提醒配置",
  fields: [
    { key: "sources", type: "handoff_sources", label: "远程接力来源（支持多来源）", default: [] },
    {
      key: "minPriority",
      type: "select",
      label: "最低提醒优先级",
      default: "P1",
      options: [
        { value: "P0", label: "仅 P0" },
        { value: "P1", label: "P0 + P1" },
        { value: "P2", label: "全部" },
      ],
    },
    { key: "ignoreRateLimited", type: "boolean", label: "忽略限流任务", default: true },
    { key: "snoozeMinutes", type: "number", label: "暂缓时长（分钟）", default: 15, min: 1, max: 1440 },
    {
      key: "launchContainer",
      type: "select",
      label: "点确定后的启动容器",
      default: "browser_app",
      options: [
        { value: "browser_app", label: "独立浏览器应用窗" },
        { value: "browser_tab", label: "系统默认浏览器标签页" },
        { value: "builtin_webview", label: "内置 WebView2 窗口" },
      ],
    },
    { key: "enableSound", type: "boolean", label: "强提醒提示音", default: true },
    { key: "dndEnabled", type: "boolean", label: "免打扰模式", default: false },
  ],
};

function makeInitialMarketState(installed = false): PluginMarketState {
  const catalogEntry = {
    id: "remote-handoff-alert",
    name: "远程人工接力强提醒",
    version: "1.0.0",
    protocol: "omni.handoff.v1",
    runtimeKind: "remote_handoff_v1",
    author: "OmniAssistant Official",
    category: "automation",
    icon: "🚨",
    description: "对接通用 omni.handoff.v1 协议（SSE 实时流＋轮询兜底）的桌面置顶强提醒插件。",
    homepage: "https://github.com/hanshou101/omni-assistant-win/blob/main/docs/PLUGIN-PROTOCOL-HANDOFF-V1.md",
    minAppVersion: "0.2.8",
    permissions: ["network_outbound", "attention_window", "audio_alert", "browser_launch"],
    tags: ["强提醒", "SSE"],
    manifestUrl: "https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/registry/plugins/remote-handoff-alert/manifest.json",
    manifestSha256: "a".repeat(64),
    schemaUrl: "https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/registry/plugins/remote-handoff-alert/schema.json",
    schemaSha256: "b".repeat(64),
    packageSha256: "c".repeat(64),
    sourceUrl: "https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/registry/plugins.json",
    isOfficial: true,
  };
  return {
    catalog: [catalogEntry],
    installed: installed
      ? [
          {
            id: catalogEntry.id,
            name: catalogEntry.name,
            version: catalogEntry.version,
            runtimeKind: catalogEntry.runtimeKind,
            icon: catalogEntry.icon,
            description: catalogEntry.description,
            enabled: true,
            installedAt: "2026-12-29T09:00:00Z",
            updatedAt: "2026-12-29T09:00:00Z",
            sourceUrl: catalogEntry.sourceUrl,
            packageSha256: catalogEntry.packageSha256,
            hasUpdate: false,
            latestVersion: "1.0.0",
            manifest: { id: catalogEntry.id, version: "1.0.0" },
            schema: MOCK_HANDOFF_SCHEMA,
            config: {
              sources: [],
              minPriority: "P1",
              ignoreRateLimited: true,
              snoozeMinutes: 15,
              launchContainer: "browser_app",
              enableSound: true,
              dndEnabled: false,
            },
          },
        ]
      : [],
    customSources: [],
    catalogSourceNote: "官方在线市场（实时）",
    warnings: [],
    lastRefreshedAt: "2026-12-29T09:00:00Z",
    handoffRuntime: {
      running: false,
      dndEnabled: false,
      activeSources: 0,
      connectedSources: 0,
      pendingAlerts: 0,
      sourceStates: [],
    },
  };
}

describe("v0.2.8 Single-Source 8-Tab Registry & View Routing", () => {
  afterEach(() => {
    delete window.__OMNI_VIEW__;
    delete window.__OMNI_SETTINGS_TAB__;
    window.history.replaceState({}, "", "/");
  });

  it("includes 'plugins' tab in single-source SETTINGS_TABS and routes attention-alert view cleanly", () => {
    expect(VALID_SETTINGS_TABS).toContain("plugins");
    expect(SETTINGS_TABS).toHaveLength(8);
    expect(parseSettingsTab("  PLUGINS ")).toBe("plugins");

    window.__OMNI_VIEW__ = "attention-alert";
    const alertEl = resolveRootView();
    expect(alertEl.type).toBe(AttentionAlertWindow);

    window.__OMNI_VIEW__ = "settings";
    window.__OMNI_SETTINGS_TAB__ = "plugins";
    const settingsEl = resolveRootView();
    expect(settingsEl.type).toBe(SettingsWindow);
    expect((settingsEl.props as { initialTab?: string }).initialTab).toBe("plugins");
  });
});

describe("v0.2.8 Plugin Marketplace Tab: Install, 9-Field Paste, Test, Toggle & Uninstall", () => {
  it("separates Installed vs Online Catalog, installs plugin, imports 9-field JSON, tests connection, triggers local preview & uninstalls", async () => {
    const user = userEvent.setup();
    let marketState = makeInitialMarketState(false);

    const api = makeMockApi({
      getPluginMarketState: vi.fn().mockImplementation(async () => marketState),
      installPlugin: vi.fn().mockImplementation(async () => {
        marketState = makeInitialMarketState(true);
        return marketState;
      }),
      savePluginConfig: vi.fn().mockImplementation(async (_id, cfg) => {
        marketState = {
          ...marketState,
          installed: marketState.installed.map((p) => ({
            ...p,
            config: {
              ...cfg,
              sources: Array.isArray(cfg.sources)
                ? cfg.sources.map((s: Record<string, unknown>) => ({
                    ...s,
                    authToken: "",
                    hasAuthToken: Boolean(s.authToken || s.hasAuthToken),
                  }))
                : [],
            },
          })),
          handoffRuntime: {
            running: true,
            dndEnabled: false,
            activeSources: 1,
            connectedSources: 1,
            pendingAlerts: 0,
            sourceStates: [],
          },
        };
        return marketState;
      }),
      setPluginEnabled: vi.fn().mockImplementation(async (_id, enabled) => {
        marketState = {
          ...marketState,
          installed: marketState.installed.map((p) => ({ ...p, enabled })),
        };
        return marketState;
      }),
      uninstallPlugin: vi.fn().mockImplementation(async () => {
        marketState = makeInitialMarketState(false);
        return marketState;
      }),
    });

    render(<SettingsWindow api={api} initialTab="plugins" />);

    await screen.findByTestId("settings-plugins-page");
    expect(screen.getByTestId("plugins-installed-section")).toBeInTheDocument();
    expect(screen.getByTestId("plugins-catalog-section")).toBeInTheDocument();
    expect(screen.getByTestId("plugins-installed-empty")).toBeInTheDocument();

    // 1. One-click install from online catalog
    await user.click(screen.getByTestId("btn-install-plugin-remote-handoff-alert"));
    expect(api.installPlugin).toHaveBeenCalledWith("remote-handoff-alert");
    await screen.findByTestId("installed-plugin-card-remote-handoff-alert");
    // Config form expands automatically after first install
    expect(screen.getByTestId("plugin-config-form-remote-handoff-alert")).toBeInTheDocument();

    // 2. Paste 9-field standard omni.handoff.v1 JSON config
    await user.click(screen.getByTestId("btn-open-paste-handoff-json"));
    const pasteBox = screen.getByTestId("handoff-paste-json-textarea");
    const sampleNineField = JSON.stringify({
      protocol: "omni.handoff.v1",
      endpointUrl: "https://your-service.example.com/api/integrations/handoff-alerts",
      streamUrl: "https://your-service.example.com/api/integrations/handoff-alerts/stream",
      ackUrlTemplate: "https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack",
      authHeaderName: "Authorization",
      authToken: "omh_v1_example_test_token",
      pollIntervalSec: 25,
      minPriority: "P0",
      ignoreRateLimited: false,
    });
    fireEvent.change(pasteBox, { target: { value: sampleNineField } });
    await user.click(screen.getByTestId("btn-apply-paste-json"));

    expect(api.parseHandoffConfigJson).toHaveBeenCalledWith(sampleNineField);
    await screen.findByTestId("handoff-source-card-0");
    expect(screen.getByTestId("plugin-field-minPriority")).toHaveValue("P0");

    // 3. Test connection + Local test alert button
    await user.click(screen.getByTestId("btn-test-source-0"));
    expect(api.testHandoffSource).toHaveBeenCalledTimes(1);
    await screen.findByTestId("handoff-test-result");
    expect(screen.getByTestId("handoff-test-result")).toHaveTextContent("当前待处理强提醒 2 条");

    await user.click(screen.getByTestId("btn-local-test-alert"));
    expect(api.triggerLocalTestAttentionAlert).toHaveBeenCalledTimes(1);

    // 4. Save config
    await user.click(screen.getByTestId("btn-save-plugin-config-remote-handoff-alert"));
    expect(api.savePluginConfig).toHaveBeenCalledWith(
      "remote-handoff-alert",
      expect.objectContaining({ minPriority: "P0" }),
    );

    // 5. Disable plugin switch
    await user.click(screen.getByTestId("toggle-plugin-enabled-remote-handoff-alert"));
    expect(api.setPluginEnabled).toHaveBeenCalledWith("remote-handoff-alert", false);

    // 6. Uninstall with keep-config checkbox unchecked
    await user.click(screen.getByTestId("btn-uninstall-plugin-remote-handoff-alert"));
    const keepCheck = screen.getByTestId("checkbox-keep-plugin-config");
    expect(keepCheck).toBeChecked();
    await user.click(keepCheck);
    await user.click(screen.getByTestId("btn-confirm-uninstall"));
    expect(api.uninstallPlugin).toHaveBeenCalledWith("remote-handoff-alert", false);
    await screen.findByTestId("plugins-installed-empty");
  });
});

describe("v0.2.8 AttentionAlertWindow: 4-Zone UI, Global Esc, Actions & DND Sync", () => {
  const samplePayload: AttentionAlertPayload = {
    sourceId: "src-1",
    sourceName: "Example Console",
    item: {
      id: "task-captcha-01",
      title: "需要人工完成一次验证码滑块",
      summary: "完成后点击交回自动化流程即可继续执行。",
      value_badge: "P0 / 高价值",
      priority: "P0",
      mode: "live_session",
      status: "queued",
      steps: [
        "点击「确定，马上操作」前置拉起浏览器应用窗口",
        "完成滑块验证并提交表单",
        "确认页面返回成功后关闭即可",
      ],
      action_url: "https://your-service.example.com/?tab=sandbox&handoff=task-captcha-01&autolaunch=1",
      launch_mode: "browser_app",
      expires_at: new Date(Date.now() + 180_000).toISOString(),
      created_at: "2026-12-29T08:00:00Z",
      updated_at: "2026-12-29T08:00:00Z",
      rate_limited: false,
      snoozed_until: null,
      ack_url: "https://your-service.example.com/api/integrations/handoff-alerts/task-captcha-01/ack",
    },
    ackUrl: "https://your-service.example.com/api/integrations/handoff-alerts/task-captcha-01/ack",
    snoozeMinutes: 20,
    launchContainer: "browser_app",
    enableSound: false,
    dndEnabled: false,
    isLocalTest: false,
    queueTotal: 2,
    theme: "dark",
    sequence: 1,
  };

  it("renders all 4 zones, responds to Confirm/Snooze/Dismiss/DND, and handles global window Esc", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();

    render(<AttentionAlertWindow api={api} initialPayload={samplePayload} />);

    expect(screen.getByTestId("attention-source-name")).toHaveTextContent("Example Console");
    expect(screen.getByTestId("attention-value-badge")).toHaveTextContent("P0 / 高价值");
    expect(screen.getByTestId("attention-countdown")).toHaveTextContent("剩余");
    expect(screen.getByTestId("attention-title")).toHaveTextContent("需要人工完成一次验证码滑块");
    expect(screen.getByTestId("attention-steps-box")).toHaveTextContent("完成滑块验证并提交表单");
    expect(screen.getByTestId("attention-btn-snooze")).toHaveTextContent("20 分钟后再提醒");

    // Primary Confirm button receives initial focus
    expect(screen.getByTestId("attention-btn-confirm")).toHaveFocus();

    // Global window Escape works even when focus drops to document.body (C-20261222-bfdc698d)
    (document.activeElement as HTMLElement | null)?.blur();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(api.respondAttentionAlert).toHaveBeenCalledWith("hide_only", undefined);
    });

    await user.click(screen.getByTestId("attention-btn-confirm"));
    expect(api.respondAttentionAlert).toHaveBeenCalledWith("opened", undefined);

    await user.click(screen.getByTestId("attention-btn-snooze"));
    expect(api.respondAttentionAlert).toHaveBeenCalledWith("snooze", 20);

    await user.click(screen.getByTestId("attention-btn-dismiss"));
    expect(api.respondAttentionAlert).toHaveBeenCalledWith("dismiss", undefined);

    await user.click(screen.getByTestId("attention-toggle-dnd"));
    expect(api.setHandoffDnd).toHaveBeenCalledWith(true);
  });
});
