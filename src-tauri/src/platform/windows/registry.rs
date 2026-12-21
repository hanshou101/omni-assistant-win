use std::path::{Path, PathBuf};

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

use crate::core::registry_spec::{
    build_hkcu_install_plan, ContextMenuStatus, HKCU_CONTEXT_MENU_ROOTS,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Install Windows 10 native HKCU cascading context menu (no admin privileges needed).
pub fn install_hkcu_context_menu(exe_path: &str) -> Result<ContextMenuStatus, String> {
    let plan = build_hkcu_install_plan(exe_path);

    for entry in &plan {
        let subkey_w = to_wide_null(&entry.subkey);
        let mut hkey = HKEY::default();
        let create_status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
        };
        if create_status != ERROR_SUCCESS {
            return Err(format!(
                "创建 HKCU 注册表键失败 ({}): code {}",
                entry.subkey, create_status.0
            ));
        }

        let data_w = to_wide_null(&entry.data);
        let data_bytes =
            unsafe { std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2) };
        let value_name_w = to_wide_null(&entry.value_name);
        let value_name_ptr = if entry.value_name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(value_name_w.as_ptr())
        };

        let set_status =
            unsafe { RegSetValueExW(hkey, value_name_ptr, None, REG_SZ, Some(data_bytes)) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }

        if set_status != ERROR_SUCCESS {
            return Err(format!(
                "写入 HKCU 注册表值失败 ({} -> {}): code {}",
                entry.subkey, entry.value_name, set_status.0
            ));
        }
    }

    Ok(check_hkcu_context_menu_status())
}

/// Cleanly uninstall all 4 HKCU context menu trees without leaving residue.
pub fn uninstall_hkcu_context_menu() -> Result<ContextMenuStatus, String> {
    for root in HKCU_CONTEXT_MENU_ROOTS {
        let root_w = to_wide_null(root);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr())) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(format!(
                "卸载 HKCU 注册表键失败 ({root}): code {}",
                status.0
            ));
        }
    }
    Ok(check_hkcu_context_menu_status())
}

pub fn check_hkcu_context_menu_status() -> ContextMenuStatus {
    let mut installed_roots = Vec::new();
    let mut missing_roots = Vec::new();

    for root in HKCU_CONTEXT_MENU_ROOTS {
        let root_w = to_wide_null(root);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(root_w.as_ptr()),
                None,
                KEY_READ,
                &mut hkey,
            )
        };
        if status == ERROR_SUCCESS {
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            installed_roots.push((*root).to_string());
        } else {
            missing_roots.push((*root).to_string());
        }
    }

    ContextMenuStatus {
        installed: missing_roots.is_empty(),
        installed_roots,
        missing_roots,
    }
}

const AUTOSTART_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE_NAME: &str = "OmniAssistant";

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("万能助手")
            .join("万能助手 OmniAssistant.lnk"),
    )
}

pub fn start_menu_shortcut_exists() -> bool {
    start_menu_shortcut_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

/// Create (or refresh) the Start Menu shortcut under `%APPDATA%\Microsoft\Windows\Start Menu\Programs\万能助手\`
/// so Windows Start Menu Search indexes both `万能助手` and `OmniAssistant` without admin privileges
/// and even if the user deletes the Desktop shortcut.
pub fn create_start_menu_shortcut(exe_path: &str) -> Result<String, String> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| "无法读取 APPDATA 环境变量，无法定位开始菜单目录".to_string())?;
    let dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("万能助手");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建开始菜单目录失败 ({}): {e}", dir.display()))?;

    let lnk_path = dir.join("万能助手 OmniAssistant.lnk");
    let work_dir = Path::new(exe_path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let exe_w = to_wide_null(exe_path);
    let work_w = to_wide_null(&work_dir);
    let desc_w = to_wide_null("万能助手 (OmniAssistant) — Windows 超级面板与多模态效率引擎");
    let lnk_w = to_wide_null(&lnk_path.to_string_lossy());

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();

        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("创建 ShellLink COM 对象失败: {e}"))?;
            link.SetPath(PCWSTR(exe_w.as_ptr()))
                .map_err(|e| format!("SetPath 失败: {e}"))?;
            if !work_dir.is_empty() {
                link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
                    .map_err(|e| format!("SetWorkingDirectory 失败: {e}"))?;
            }
            link.SetDescription(PCWSTR(desc_w.as_ptr()))
                .map_err(|e| format!("SetDescription 失败: {e}"))?;
            link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)
                .map_err(|e| format!("SetIconLocation 失败: {e}"))?;

            let persist: IPersistFile = link
                .cast()
                .map_err(|e| format!("查询 IPersistFile 接口失败: {e}"))?;
            persist
                .Save(PCWSTR(lnk_w.as_ptr()), true)
                .map_err(|e| format!("保存开始菜单快捷方式失败: {e}"))?;
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
        res?;
    }

    Ok(lnk_path.to_string_lossy().into_owned())
}

/// Check whether `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\OmniAssistant` is configured.
pub fn check_autostart_enabled() -> bool {
    let subkey_w = to_wide_null(AUTOSTART_RUN_SUBKEY);
    let value_w = to_wide_null(AUTOSTART_VALUE_NAME);
    let mut hkey = HKEY::default();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if open_status != ERROR_SUCCESS {
        return false;
    }
    let query_status =
        unsafe { RegQueryValueExW(hkey, PCWSTR(value_w.as_ptr()), None, None, None, None) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    query_status == ERROR_SUCCESS
}

/// Toggle per-user Windows login autostart under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_autostart_enabled(exe_path: &str, enabled: bool) -> Result<bool, String> {
    let subkey_w = to_wide_null(AUTOSTART_RUN_SUBKEY);
    let value_w = to_wide_null(AUTOSTART_VALUE_NAME);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("打开开机自启注册表键失败: code {}", status.0));
    }

    let op_res = if enabled {
        let cmd = format!("\"{exe_path}\"");
        let data_w = to_wide_null(&cmd);
        let bytes =
            unsafe { std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2) };
        let set_status =
            unsafe { RegSetValueExW(hkey, PCWSTR(value_w.as_ptr()), None, REG_SZ, Some(bytes)) };
        if set_status == ERROR_SUCCESS {
            Ok(true)
        } else {
            Err(format!("写入开机自启注册表失败: code {}", set_status.0))
        }
    } else {
        let del_status = unsafe { RegDeleteValueW(hkey, PCWSTR(value_w.as_ptr())) };
        if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
            Ok(false)
        } else {
            Err(format!("移除开机自启注册表失败: code {}", del_status.0))
        }
    };

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    op_res
}
