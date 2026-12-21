use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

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
