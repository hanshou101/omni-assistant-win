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
    let parsed = Url::parse(raw_url).map_err(|e| format!("无效 URL ({raw_url}): {e}"))?;
    match parsed.scheme() {
        "http" | "https" | "obsidian" => {}
        other => return Err(format!("拒绝打开不受支持的协议: {other}")),
    }
    shell_execute_open(raw_url)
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
