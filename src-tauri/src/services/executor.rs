use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::actions::{ActionItem, ActionKind, ActionsConfig};
use crate::core::bridge_models::{BuErGuoHit, InboxRequest};
use crate::core::protocol::ContextPayload;
use crate::core::url_template::{expand_url_template, UrlExpansionOutcome};
use crate::platform;
use crate::services::bridge_client::BridgeClient;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteActionRequest {
    pub action_id: String,
    #[serde(default)]
    pub override_text: Option<String>,
    #[serde(default)]
    pub force_truncate_url: bool,
    #[serde(default)]
    pub copy_and_open_base_url: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionExecutionResult {
    OpenedUrls {
        urls: Vec<String>,
        message: String,
    },
    UrlLengthExceeded {
        #[serde(rename = "actionId")]
        action_id: String,
        #[serde(rename = "actionName")]
        action_name: String,
        outcome: UrlExpansionOutcome,
    },
    Message {
        ok: bool,
        message: String,
        #[serde(rename = "copiedText", skip_serializing_if = "Option::is_none")]
        copied_text: Option<String>,
    },
    BuErGuoResults {
        query: String,
        hits: Vec<BuErGuoHit>,
        offline: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    Wave2ExtensionSlot {
        slot: String,
        #[serde(rename = "actionName")]
        action_name: String,
        message: String,
        #[serde(rename = "pixelHex", skip_serializing_if = "Option::is_none")]
        pixel_hex: Option<String>,
    },
}

pub async fn execute_action(
    config: &ActionsConfig,
    context: &ContextPayload,
    req: &ExecuteActionRequest,
    bridge: &BridgeClient,
    fallback_vault_path: Option<&PathBuf>,
    target_window_hwnd: Option<isize>,
) -> ActionExecutionResult {
    let Some(action) = config.actions.iter().find(|a| a.id == req.action_id) else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("未找到动作: {}", req.action_id),
            copied_text: None,
        };
    };

    let effective_text = req
        .override_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            context
                .text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or(context.url.as_deref())
        .unwrap_or("");

    match action.kind {
        ActionKind::Url => execute_single_url(
            action,
            effective_text,
            context.url.as_deref(),
            config.settings.url_max_encoded_chars,
            req.force_truncate_url,
            req.copy_and_open_base_url,
        ),
        ActionKind::UrlMulti => execute_multi_url(
            action,
            effective_text,
            context.url.as_deref(),
            config.settings.url_max_encoded_chars,
            req.force_truncate_url,
            req.copy_and_open_base_url,
        ),
        ActionKind::WinSystem => execute_win_system(action, context, target_window_hwnd),
        ActionKind::ObsidianInbox => {
            execute_obsidian_inbox(effective_text, context, bridge, fallback_vault_path).await
        }
        ActionKind::ObsidianBuerguo => execute_obsidian_buerguo(effective_text, bridge).await,
        ActionKind::ObsidianArchive => execute_obsidian_archive(context, bridge).await,
        ActionKind::ObsidianCockpit => execute_obsidian_cockpit(action, bridge).await,
        ActionKind::ColorPick => {
            if let Some(hex) = context.pixel_hex.as_deref() {
                match platform::write_clipboard_text(hex) {
                    Ok(()) => ActionExecutionResult::Message {
                        ok: true,
                        message: format!("已复制游标像素色值 {hex}"),
                        copied_text: Some(hex.to_string()),
                    },
                    Err(e) => ActionExecutionResult::Message {
                        ok: false,
                        message: format!("复制色值失败: {e}"),
                        copied_text: None,
                    },
                }
            } else {
                ActionExecutionResult::Wave2ExtensionSlot {
                    slot: action
                        .extension_slot
                        .clone()
                        .unwrap_or_else(|| "wave2.color_pick".into()),
                    action_name: action.name.clone(),
                    message: "当前上下文未采集到像素色值（Wave 2 将支持实时放大镜取色）".into(),
                    pixel_hex: None,
                }
            }
        }
        ActionKind::OcrLocal
        | ActionKind::VlmAsk
        | ActionKind::SnipPin
        | ActionKind::QrDecode
        | ActionKind::FileProcess => ActionExecutionResult::Wave2ExtensionSlot {
            slot: action
                .extension_slot
                .clone()
                .unwrap_or_else(|| format!("wave2.{:?}", action.kind).to_ascii_lowercase()),
            action_name: action.name.clone(),
            message: format!(
                "「{}」已接入 Wave 2 多模态扩展槽位，将在 Wave 2 启用完整能力",
                action.name
            ),
            pixel_hex: context.pixel_hex.clone(),
        },
    }
}

fn execute_single_url(
    action: &ActionItem,
    text: &str,
    url_opt: Option<&str>,
    max_encoded_chars: usize,
    force_truncate: bool,
    copy_and_open_base: bool,
) -> ActionExecutionResult {
    let Some(template) = action.template.as_deref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 template 配置", action.id),
            copied_text: None,
        };
    };

    let outcome = expand_url_template(
        template,
        text,
        url_opt,
        max_encoded_chars,
        action.long_text_fallback.as_deref(),
    );

    match outcome {
        UrlExpansionOutcome::Ready { url, .. } => match platform::open_external_url(&url) {
            Ok(()) => ActionExecutionResult::OpenedUrls {
                urls: vec![url],
                message: format!("已打开 {}", action.name),
            },
            Err(e) => ActionExecutionResult::Message {
                ok: false,
                message: format!("打开浏览器失败: {e}"),
                copied_text: None,
            },
        },
        UrlExpansionOutcome::ExceedsLimit {
            ref truncated_url,
            ref base_url,
            ..
        } => {
            if force_truncate {
                match platform::open_external_url(truncated_url) {
                    Ok(()) => ActionExecutionResult::OpenedUrls {
                        urls: vec![truncated_url.clone()],
                        message: format!("已按确认截断打开 {}", action.name),
                    },
                    Err(e) => ActionExecutionResult::Message {
                        ok: false,
                        message: format!("打开浏览器失败: {e}"),
                        copied_text: None,
                    },
                }
            } else if copy_and_open_base {
                let _ = platform::write_clipboard_text(text);
                match platform::open_external_url(base_url) {
                    Ok(()) => ActionExecutionResult::OpenedUrls {
                        urls: vec![base_url.clone()],
                        message: format!("已将完整文本复制到剪贴板，并打开 {}", action.name),
                    },
                    Err(e) => ActionExecutionResult::Message {
                        ok: false,
                        message: format!("打开浏览器失败: {e}"),
                        copied_text: None,
                    },
                }
            } else {
                ActionExecutionResult::UrlLengthExceeded {
                    action_id: action.id.clone(),
                    action_name: action.name.clone(),
                    outcome,
                }
            }
        }
    }
}

fn execute_multi_url(
    action: &ActionItem,
    text: &str,
    url_opt: Option<&str>,
    max_encoded_chars: usize,
    force_truncate: bool,
    copy_and_open_base: bool,
) -> ActionExecutionResult {
    let Some(templates) = action.templates.as_ref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 templates 配置", action.id),
            copied_text: None,
        };
    };

    let mut urls_to_open = Vec::with_capacity(templates.len());
    for tpl in templates {
        let outcome = expand_url_template(
            tpl,
            text,
            url_opt,
            max_encoded_chars,
            action.long_text_fallback.as_deref(),
        );
        match outcome {
            UrlExpansionOutcome::Ready { url, .. } => urls_to_open.push(url),
            UrlExpansionOutcome::ExceedsLimit {
                ref truncated_url,
                ref base_url,
                ..
            } => {
                if force_truncate {
                    urls_to_open.push(truncated_url.clone());
                } else if copy_and_open_base {
                    let _ = platform::write_clipboard_text(text);
                    urls_to_open.push(base_url.clone());
                } else {
                    return ActionExecutionResult::UrlLengthExceeded {
                        action_id: action.id.clone(),
                        action_name: action.name.clone(),
                        outcome,
                    };
                }
            }
        }
    }

    for url in &urls_to_open {
        if let Err(e) = platform::open_external_url(url) {
            return ActionExecutionResult::Message {
                ok: false,
                message: format!("并发打开 URL 失败: {e}"),
                copied_text: None,
            };
        }
    }

    ActionExecutionResult::OpenedUrls {
        message: format!("已并发打开 {} 个页面 ({})", urls_to_open.len(), action.name),
        urls: urls_to_open,
    }
}

fn execute_win_system(
    action: &ActionItem,
    context: &ContextPayload,
    target_window_hwnd: Option<isize>,
) -> ActionExecutionResult {
    match action.system_action.as_deref() {
        Some("toggle_topmost") => match target_window_hwnd {
            Some(hwnd) => match platform::toggle_window_topmost(hwnd) {
                Ok(true) => ActionExecutionResult::Message {
                    ok: true,
                    message: "已置顶当前窗口 (HWND_TOPMOST)".into(),
                    copied_text: None,
                },
                Ok(false) => ActionExecutionResult::Message {
                    ok: true,
                    message: "已取消窗口置顶".into(),
                    copied_text: None,
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("切换窗口置顶失败: {e}"),
                    copied_text: None,
                },
            },
            None => ActionExecutionResult::Message {
                ok: false,
                message: "未捕获到触发前前景窗口句柄".into(),
                copied_text: None,
            },
        },
        Some("clean_clipboard_text") => match platform::clean_clipboard_to_plain_text() {
            Ok(cleaned) => ActionExecutionResult::Message {
                ok: true,
                message: format!("已洗净剪贴板纯文本（{} 字符）", cleaned.chars().count()),
                copied_text: Some(cleaned),
            },
            Err(e) => ActionExecutionResult::Message {
                ok: false,
                message: format!("洗净剪贴板失败: {e}"),
                copied_text: None,
            },
        },
        Some("copy_file_paths") => {
            let paths: Vec<String> = context
                .files
                .as_ref()
                .map(|list| list.iter().map(|f| f.path.clone()).collect())
                .unwrap_or_default();
            if paths.is_empty() {
                return ActionExecutionResult::Message {
                    ok: false,
                    message: "当前未选中文件或文件夹".into(),
                    copied_text: None,
                };
            }
            let joined = paths.join("\r\n");
            match platform::write_clipboard_text(&joined) {
                Ok(()) => ActionExecutionResult::Message {
                    ok: true,
                    message: format!("已复制 {} 条完整路径到剪贴板", paths.len()),
                    copied_text: Some(joined),
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("写入剪贴板失败: {e}"),
                    copied_text: None,
                },
            }
        }
        Some("open_terminal") => {
            let dir = resolve_terminal_dir(context);
            match platform::open_terminal_in_dir(&dir) {
                Ok(()) => ActionExecutionResult::Message {
                    ok: true,
                    message: format!("已在目录打开终端: {}", dir.display()),
                    copied_text: None,
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("打开终端失败: {e}"),
                    copied_text: None,
                },
            }
        }
        other => ActionExecutionResult::Message {
            ok: false,
            message: format!("未知的系统动作类型: {other:?}"),
            copied_text: None,
        },
    }
}

fn resolve_terminal_dir(context: &ContextPayload) -> PathBuf {
    if let Some(first) = context.files.as_ref().and_then(|f| f.first()) {
        let p = PathBuf::from(&first.path);
        if first.is_dir || p.is_dir() {
            return p;
        }
        if let Some(parent) = p.parent() {
            return parent.to_path_buf();
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

async fn execute_obsidian_inbox(
    text: &str,
    context: &ContextPayload,
    bridge: &BridgeClient,
    fallback_vault_path: Option<&PathBuf>,
) -> ActionExecutionResult {
    if text.trim().is_empty() {
        return ActionExecutionResult::Message {
            ok: false,
            message: "没有可收入收件箱的文本或链接".into(),
            copied_text: None,
        };
    }
    let req = InboxRequest {
        text: text.to_string(),
        url: context.url.clone(),
        source_title: context.foreground_app.as_ref().map(|a| a.title.clone()),
        source_app: context.foreground_app.as_ref().map(|a| a.exe.clone()),
        tags: None,
    };
    match bridge
        .send_inbox(&req, fallback_vault_path.map(PathBuf::as_path))
        .await
    {
        Ok(resp) => {
            let path_info = resp.path.unwrap_or_default();
            let mode_label = match resp.mode.as_deref() {
                Some("offline_appended") => "离线直写本地 Vault",
                _ => "Obsidian 桥接写入",
            };
            ActionExecutionResult::Message {
                ok: true,
                message: format!("{mode_label}成功: {path_info}"),
                copied_text: None,
            }
        }
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

async fn execute_obsidian_buerguo(text: &str, bridge: &BridgeClient) -> ActionExecutionResult {
    let query = text.trim().to_string();
    match bridge.search_buerguo(&query, Some(10)).await {
        Ok(resp) if resp.ok => ActionExecutionResult::BuErGuoResults {
            query,
            hits: resp.hits,
            offline: false,
            message: None,
        },
        Ok(resp) => ActionExecutionResult::BuErGuoResults {
            query,
            hits: Vec::new(),
            offline: false,
            message: resp.message.or(Some("检索未返回结果".into())),
        },
        Err(err) => ActionExecutionResult::BuErGuoResults {
            query,
            hits: Vec::new(),
            offline: true,
            message: Some(err),
        },
    }
}

async fn execute_obsidian_archive(
    context: &ContextPayload,
    bridge: &BridgeClient,
) -> ActionExecutionResult {
    let Some(first) = context.files.as_ref().and_then(|list| list.first()) else {
        return ActionExecutionResult::Message {
            ok: false,
            message: "请先在桌面或资源管理器选中要归档的文件".into(),
            copied_text: None,
        };
    };
    match bridge.archive_file(&first.path, None).await {
        Ok(resp) if resp.ok => {
            let wiki_link = resp.wiki_link.clone();
            if let Some(ref link) = wiki_link {
                let _ = platform::write_clipboard_text(link);
            }
            ActionExecutionResult::Message {
                ok: true,
                message: format!(
                    "已归档至 {} 并复制双链",
                    resp.vault_path.as_deref().unwrap_or("Vault")
                ),
                copied_text: wiki_link,
            }
        }
        Ok(resp) => ActionExecutionResult::Message {
            ok: false,
            message: resp.message.unwrap_or_else(|| "归档失败".into()),
            copied_text: None,
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

async fn execute_obsidian_cockpit(
    action: &ActionItem,
    bridge: &BridgeClient,
) -> ActionExecutionResult {
    let Some(cmd_id) = action.command_id.as_deref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 commandId", action.id),
            copied_text: None,
        };
    };
    match bridge.cockpit_action(cmd_id).await {
        Ok(resp) if resp.ok && resp.executed => ActionExecutionResult::Message {
            ok: true,
            message: format!("已执行驾驶舱命令: {cmd_id}"),
            copied_text: None,
        },
        Ok(resp) => ActionExecutionResult::Message {
            ok: false,
            message: resp
                .message
                .or(resp.error)
                .unwrap_or_else(|| format!("驾驶舱命令执行失败: {cmd_id}")),
            copied_text: None,
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}
