/// Default terminal process blacklist strictly aligned with docs/PROTOCOL.md §2.1.
/// NEVER simulate Ctrl+C when the foreground process matches this list (prevents SIGINT).
pub const DEFAULT_TERMINAL_BLACKLIST: &[&str] = &[
    "wt.exe",
    "windowsterminal.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "bash.exe",
    "mintty.exe",
    "conhost.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "kitty.exe",
    "putty.exe",
    "xshell.exe",
    "tabby.exe",
    "hyper.exe",
    "ssh.exe",
];

/// Extract normalized lowercase executable filename from a raw process name or full path.
pub fn normalize_exe_name(exe_or_path: &str) -> String {
    let trimmed = exe_or_path.trim().trim_matches('"');
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    base.to_ascii_lowercase()
}

pub fn is_terminal_process(exe_or_path: &str) -> bool {
    is_terminal_process_with_extra(exe_or_path, &[])
}

pub fn is_terminal_process_with_extra(exe_or_path: &str, extra_blacklist: &[String]) -> bool {
    let normalized = normalize_exe_name(exe_or_path);
    if normalized.is_empty() {
        return false;
    }
    if DEFAULT_TERMINAL_BLACKLIST
        .iter()
        .any(|item| *item == normalized)
    {
        return true;
    }
    extra_blacklist
        .iter()
        .any(|extra| normalize_exe_name(extra) == normalized)
}

/// Hard safety gate before any Win32 simulated Ctrl+C copy fallback.
pub fn can_simulate_ctrl_c(exe_or_path: &str, extra_blacklist: &[String]) -> bool {
    !is_terminal_process_with_extra(exe_or_path, extra_blacklist)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn all_protocol_terminals_block_ctrl_c_case_insensitively() {
        for exe in DEFAULT_TERMINAL_BLACKLIST {
            assert!(is_terminal_process(exe), "{exe} must be blocked");
            assert!(
                is_terminal_process(&exe.to_ascii_uppercase()),
                "uppercase {exe} must be blocked"
            );
            let win_path = format!(r"C:\Program Files\Term\{}", exe.to_ascii_uppercase());
            assert!(
                !can_simulate_ctrl_c(&win_path, &[]),
                "full path {win_path} must block simulated Ctrl+C"
            );
        }
    }

    #[test]
    fn ordinary_gui_apps_allow_safe_copy_fallback() {
        for app in [
            "chrome.exe",
            "msedge.exe",
            "Code.exe",
            "notepad.exe",
            "WeChat.exe",
            "Obsidian.exe",
            "WINWORD.EXE",
        ] {
            assert!(!is_terminal_process(app), "{app} should not be terminal");
            assert!(can_simulate_ctrl_c(app, &[]));
        }
    }

    #[test]
    fn extra_blacklist_extends_protection() {
        let extra = vec!["my-custom-term.exe".to_string()];
        assert!(!can_simulate_ctrl_c("MY-CUSTOM-TERM.EXE", &extra));
        assert!(can_simulate_ctrl_c("chrome.exe", &extra));
    }

    proptest! {
        #[test]
        fn any_path_prefix_preserves_terminal_detection(
            idx in 0usize..DEFAULT_TERMINAL_BLACKLIST.len(),
            dir in "[A-Za-z0-9_]{1,12}",
            drive in "[A-Z]",
            use_upper in any::<bool>(),
        ) {
            let base = DEFAULT_TERMINAL_BLACKLIST[idx];
            let name = if use_upper { base.to_ascii_uppercase() } else { base.to_string() };
            let full = format!("{drive}:\\{dir}\\{name}");
            prop_assert!(is_terminal_process(&full));
            prop_assert!(!can_simulate_ctrl_c(&full, &[]));
        }
    }
}
