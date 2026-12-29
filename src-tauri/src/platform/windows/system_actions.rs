use std::path::Path;
use std::process::Command;

use url::Url;
use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Safely open an external http(s) or obsidian:// URL using Win32 ShellExecuteW.
pub fn open_external_url(raw_url: &str) -> Result<(), String> {
    open_external_url_with_browser(raw_url, "system", None)
}

/// Safely open an external URL with either the system default browser or a chosen browser
/// (`"system"` | `"chrome"` | `"edge"` | `"firefox"` | `"custom"`).
pub fn open_external_url_with_browser(
    raw_url: &str,
    browser: &str,
    custom_path: Option<&str>,
) -> Result<(), String> {
    let parsed = Url::parse(raw_url).map_err(|e| format!("无效 URL ({raw_url}): {e}"))?;
    match parsed.scheme() {
        "http" | "https" | "obsidian" => {}
        other => return Err(format!("拒绝打开不受支持的协议: {other}")),
    }

    let normalized = browser.trim().to_ascii_lowercase();
    if parsed.scheme() == "obsidian" || normalized.is_empty() || normalized == "system" {
        return shell_execute_open(raw_url);
    }

    if let Some(exe) = resolve_browser_executable(&normalized, custom_path) {
        Command::new(&exe)
            .arg(raw_url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("使用指定浏览器 ({}) 打开失败: {e}", exe.display()))
    } else if normalized == "custom" {
        Err("未找到自定义浏览器可执行文件，请在「设置 → 搜索与网页」检查路径".to_string())
    } else {
        // Fallback cleanly to system default browser if chosen browser is not installed
        shell_execute_open(raw_url)
    }
}

fn resolve_browser_executable(
    browser: &str,
    custom_path: Option<&str>,
) -> Option<std::path::PathBuf> {
    if browser == "custom" {
        let p = custom_path?.trim().trim_matches('"');
        if p.is_empty() {
            return None;
        }
        let pb = std::path::PathBuf::from(p);
        return pb.is_file().then_some(pb);
    }

    let rel_candidates: &[&str] = match browser {
        "chrome" => &[r"Google\Chrome\Application\chrome.exe"],
        "edge" => &[r"Microsoft\Edge\Application\msedge.exe"],
        "firefox" => &[r"Mozilla Firefox\firefox.exe"],
        _ => return None,
    };

    for env_key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            for rel in rel_candidates {
                let candidate = std::path::Path::new(&base).join(rel);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Open a local file (such as `actions.yaml`) with the user's default editor.
pub fn open_path_in_shell(path: &Path) -> Result<(), String> {
    let s = path.to_string_lossy();
    shell_execute_open(&s)
}

fn shell_execute_open(target: &str) -> Result<(), String> {
    let wide = to_wide_null(target);
    let hinst = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) <= 32 {
        return Err(format!(
            "ShellExecuteW 打开失败 (code={})",
            hinst.0 as isize
        ));
    }
    Ok(())
}

/// Launch a terminal in `dir`: prefers Windows Terminal (`wt.exe -d`), falling back to `pwsh`,
/// `powershell`, or `cmd.exe`.
pub fn open_terminal_in_dir(dir: &Path) -> Result<(), String> {
    let dir_str = dir.to_string_lossy().into_owned();

    if Command::new("wt.exe")
        .args(["-d", &dir_str])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }

    if Command::new("pwsh.exe")
        .current_dir(dir)
        .args(["-NoExit"])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }

    if Command::new("powershell.exe")
        .current_dir(dir)
        .args(["-NoExit"])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }

    Command::new("cmd.exe")
        .current_dir(dir)
        .args(["/K"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("未能启动任何终端程序 (wt/pwsh/powershell/cmd): {e}"))
}

#[link(name = "user32")]
extern "system" {
    fn MessageBeep(utype: u32) -> i32;
}

/// Play a crisp standard Windows notification tone (MB_ICONASTERISK) without blocking the UI thread.
pub fn play_attention_alert_sound() {
    const MB_ICONASTERISK: u32 = 0x0000_0040;
    unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}
