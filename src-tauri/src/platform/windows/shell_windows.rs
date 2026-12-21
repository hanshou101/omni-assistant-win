use std::path::Path;

use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItemArray, IShellWindows, IWebBrowserApp,
    SID_STopLevelBrowser, ShellWindows, CSIDL_DESKTOP, SIGDN_FILESYSPATH, SVGIO_SELECTION,
    SWC_DESKTOP, SWFO_NEEDDISPATCH,
};

use crate::core::protocol::FileEntry;

pub fn is_desktop_or_explorer_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman" | "WorkerW" | "CabinetWClass" | "ExploreWClass"
    )
}

struct ComStaGuard {
    should_uninit: bool,
}

impl ComStaGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Zero-clipboard file selection reader via COM `IShellWindows` (supports both Explorer windows
/// and Desktop `SWC_DESKTOP = 8`).
pub fn get_selected_files_for_window(fg_hwnd_raw: isize, class_name: &str) -> Vec<FileEntry> {
    let _com = ComStaGuard::init();

    unsafe {
        let Ok(shell_windows): windows::core::Result<IShellWindows> =
            CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };

        if matches!(class_name, "Progman" | "WorkerW") {
            let loc = VARIANT::from(CSIDL_DESKTOP as i32);
            let empty = VARIANT::default();
            let mut hwnd_out: i32 = 0;
            if let Ok(disp) = shell_windows.FindWindowSW(
                &loc,
                &empty,
                SWC_DESKTOP,
                &mut hwnd_out,
                SWFO_NEEDDISPATCH,
            ) {
                if let Ok(browser_app) = disp.cast::<IWebBrowserApp>() {
                    return extract_selection_from_web_browser(&browser_app);
                }
            }
            return Vec::new();
        }

        let Ok(count) = shell_windows.Count() else {
            return Vec::new();
        };
        for i in 0..count {
            let idx = VARIANT::from(i);
            let Ok(disp) = shell_windows.Item(&idx) else {
                continue;
            };
            let Ok(browser_app) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let Ok(hwnd) = browser_app.HWND() else {
                continue;
            };
            if hwnd.0 == fg_hwnd_raw {
                return extract_selection_from_web_browser(&browser_app);
            }
        }
    }

    Vec::new()
}

unsafe fn extract_selection_from_web_browser(browser_app: &IWebBrowserApp) -> Vec<FileEntry> {
    let Ok(service_provider) = browser_app.cast::<IServiceProvider>() else {
        return Vec::new();
    };
    let Ok(shell_browser): windows::core::Result<IShellBrowser> =
        service_provider.QueryService(&SID_STopLevelBrowser)
    else {
        return Vec::new();
    };
    let Ok(shell_view) = shell_browser.QueryActiveShellView() else {
        return Vec::new();
    };
    let Ok(folder_view) = shell_view.cast::<IFolderView>() else {
        return Vec::new();
    };
    let Ok(items): windows::core::Result<IShellItemArray> = folder_view.Items(SVGIO_SELECTION)
    else {
        return Vec::new();
    };
    let Ok(count) = items.GetCount() else {
        return Vec::new();
    };

    let mut result = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let Ok(item) = items.GetItemAt(idx) else {
            continue;
        };
        let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
            continue;
        };
        if let Ok(path_str) = pwstr.to_string() {
            let is_dir = Path::new(&path_str).is_dir();
            result.push(FileEntry::from_path_str(&path_str, is_dir));
        }
        CoTaskMemFree(Some(pwstr.0 as *const _));
    }
    result
}
