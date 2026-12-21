use serde::{Deserialize, Serialize};

/// Exact HKCU root keys for Windows 10 native cascading context menus (no administrator privileges required).
pub const HKCU_CONTEXT_MENU_ROOTS: &[&str] = &[
    r"Software\Classes\*\shell\OmniAssistant",
    r"Software\Classes\Directory\shell\OmniAssistant",
    r"Software\Classes\Directory\Background\shell\OmniAssistant",
    r"Software\Classes\DesktopBackground\shell\OmniAssistant",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryStringEntry {
    /// Subkey path relative to HKEY_CURRENT_USER.
    pub subkey: String,
    /// Value name (`""` represents the `(Default)` REG_SZ value).
    pub value_name: String,
    /// String data to write as REG_SZ.
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuStatus {
    pub installed: bool,
    pub installed_roots: Vec<String>,
    pub missing_roots: Vec<String>,
}

/// Build the complete declarative HKCU registry write plan for cascading Win10 context menus.
pub fn build_hkcu_install_plan(exe_path: &str) -> Vec<RegistryStringEntry> {
    let clean_exe = exe_path.trim().trim_matches('"');
    let icon_val = format!("{clean_exe},0");
    let mut entries = Vec::new();

    // 1) Any file (`*`)
    add_root_menu(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[0],
        "万能助手 (OmniAssistant)",
        &icon_val,
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[0],
        "01_panel",
        "打开超级面板",
        &icon_val,
        &format!(r#""{clean_exe}" --context-file "%1""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[0],
        "02_copy_path",
        "复制完整路径",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-copy-path --context-file "%1""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[0],
        "03_archive",
        "归档到 Obsidian 附件库",
        &icon_val,
        &format!(r#""{clean_exe}" --action obsidian-archive --context-file "%1""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[0],
        "04_terminal",
        "在所在目录打开终端",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-open-terminal --context-file "%1""#),
    );

    // 2) Directory item (`Directory`)
    add_root_menu(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[1],
        "万能助手 (OmniAssistant)",
        &icon_val,
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[1],
        "01_panel",
        "打开超级面板",
        &icon_val,
        &format!(r#""{clean_exe}" --context-file "%1""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[1],
        "02_copy_path",
        "复制目录完整路径",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-copy-path --context-file "%1""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[1],
        "03_terminal",
        "在此目录打开终端",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-open-terminal --context-file "%1""#),
    );

    // 3) Directory Background (`Directory\Background`)
    add_root_menu(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[2],
        "万能助手 (OmniAssistant)",
        &icon_val,
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[2],
        "01_panel",
        "在此打开超级面板",
        &icon_val,
        &format!(r#""{clean_exe}" --context-file "%V""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[2],
        "02_terminal",
        "在此目录打开终端",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-open-terminal --context-file "%V""#),
    );

    // 4) Desktop Background (`DesktopBackground`)
    add_root_menu(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[3],
        "万能助手 (OmniAssistant)",
        &icon_val,
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[3],
        "01_panel",
        "打开超级面板",
        &icon_val,
        &format!(r#""{clean_exe}" --context-file "%V""#),
    );
    add_subcommand(
        &mut entries,
        HKCU_CONTEXT_MENU_ROOTS[3],
        "02_terminal",
        "在桌面打开终端",
        &icon_val,
        &format!(r#""{clean_exe}" --action win-open-terminal --context-file "%V""#),
    );

    entries
}

fn add_root_menu(entries: &mut Vec<RegistryStringEntry>, root: &str, label: &str, icon: &str) {
    entries.push(RegistryStringEntry {
        subkey: root.to_string(),
        value_name: "MUIVerb".to_string(),
        data: label.to_string(),
    });
    entries.push(RegistryStringEntry {
        subkey: root.to_string(),
        value_name: "Icon".to_string(),
        data: icon.to_string(),
    });
    // Empty SubCommands value instructs Explorer to enumerate `<root>\shell\*` cascading items.
    entries.push(RegistryStringEntry {
        subkey: root.to_string(),
        value_name: "SubCommands".to_string(),
        data: String::new(),
    });
}

fn add_subcommand(
    entries: &mut Vec<RegistryStringEntry>,
    root: &str,
    key_id: &str,
    label: &str,
    icon: &str,
    command: &str,
) {
    let item_key = format!(r"{root}\shell\{key_id}");
    entries.push(RegistryStringEntry {
        subkey: item_key.clone(),
        value_name: "MUIVerb".to_string(),
        data: label.to_string(),
    });
    entries.push(RegistryStringEntry {
        subkey: item_key.clone(),
        value_name: "Icon".to_string(),
        data: icon.to_string(),
    });
    entries.push(RegistryStringEntry {
        subkey: format!(r"{item_key}\command"),
        value_name: String::new(),
        data: command.to_string(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_plan_covers_all_four_hkcu_roots_with_subcommands() {
        let plan = build_hkcu_install_plan(r"C:\Program Files\OmniAssistant\omni-assistant.exe");
        for root in HKCU_CONTEXT_MENU_ROOTS {
            assert!(
                plan.iter().any(|e| e.subkey == *root
                    && e.value_name == "SubCommands"
                    && e.data.is_empty()),
                "root {root} must declare SubCommands for cascading menu"
            );
            assert!(
                plan.iter()
                    .any(|e| e.subkey.starts_with(&format!(r"{root}\shell\"))
                        && e.subkey.ends_with(r"\command")),
                "root {root} must include cascading command subkeys"
            );
        }

        // Every entry must strictly live under Software\Classes (HKCU), never HKLM
        for entry in &plan {
            assert!(entry.subkey.starts_with(r"Software\Classes\"));
            if entry.subkey.ends_with(r"\command") {
                assert!(entry
                    .data
                    .starts_with(r#""C:\Program Files\OmniAssistant\omni-assistant.exe""#));
            }
        }
    }
}
