use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use chrono::Utc;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const GITHUB_REPO: &str = "hanshou101/omni-assistant-win";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portable_asset_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portable_download_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_asset_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_download_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checksums_url: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub message: String,
    pub downloaded_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateApplyResult {
    pub updated: bool,
    pub restarting: bool,
    pub target_version: String,
    pub mode: String,
    pub sha256: String,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseApi {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAssetApi>,
}

#[derive(Debug, Deserialize)]
struct GithubAssetApi {
    name: String,
    browser_download_url: String,
}

/// Parse a `vX.Y.Z` or `X.Y.Z` semver string into `(major, minor, patch, pre_release)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch, pre))
}

/// Returns `true` iff `candidate` is strictly newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let Some((c_maj, c_min, c_pat, c_pre)) = parse_semver(current) else {
        return false;
    };
    let Some((n_maj, n_min, n_pat, n_pre)) = parse_semver(candidate) else {
        return false;
    };
    match (n_maj, n_min, n_pat).cmp(&(c_maj, c_min, c_pat)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => match (c_pre, n_pre) {
            (Some(_), None) => true,  // stable beats pre-release of same x.y.z
            (None, Some(_)) => false, // pre-release does not beat stable
            (Some(cp), Some(np)) => np > cp,
            (None, None) => false,
        },
    }
}

/// Parse `SHA256SUMS.txt` (`<64-hex>  <filename>`) and look up the expected lowercase SHA256 hash.
pub fn lookup_sha256_in_sums(sums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    for line in sums_text.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if name.eq_ignore_ascii_case(target)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("无法读取下载文件计算校验值: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取下载文件失败: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OmniAssistant/{CURRENT_VERSION}"))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

/// Query GitHub Releases (`releases/latest`) for the newest official Windows release.
pub async fn check_latest_release() -> Result<UpdateCheckResult, String> {
    let client = build_http_client()?;
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("连接 GitHub Releases 失败（请检查网络/代理）: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases API 返回异常状态 {}",
            resp.status()
        ));
    }

    let release: GithubReleaseApi = resp
        .json()
        .await
        .map_err(|e| format!("解析 Release 元数据失败: {e}"))?;

    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let has_update = is_newer_version(CURRENT_VERSION, &latest_version);

    let portable = release
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with("-x64-portable.exe"));
    let setup = release
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"));
    let checksums = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        has_update,
        release_url: release.html_url,
        release_notes: release.body,
        portable_asset_name: portable.map(|a| a.name.clone()),
        portable_download_url: portable.map(|a| a.browser_download_url.clone()),
        setup_asset_name: setup.map(|a| a.name.clone()),
        setup_download_url: setup.map(|a| a.browser_download_url.clone()),
        checksums_url: checksums.map(|a| a.browser_download_url.clone()),
        checked_at: Utc::now().to_rfc3339(),
    })
}

/// Returns true if the directory containing `exe_path` is writable by the current user
/// (typical for portable installs under `%LOCALAPPDATA%\OmniAssistant\app\`).
fn can_write_alongside(exe_path: &Path) -> bool {
    let Some(dir) = exe_path.parent() else {
        return false;
    };
    let probe = dir.join(format!(".omni-write-probe-{}.tmp", std::process::id()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Perform atomic NTFS executable self-replacement with retry (handles transient Defender scan locks).
pub fn replace_executable_atomically(
    current_exe: &Path,
    verified_new_exe: &Path,
) -> Result<PathBuf, String> {
    let parent = current_exe
        .parent()
        .ok_or_else(|| "无法确定当前程序所在目录".to_string())?;
    let file_name = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("omni-assistant.exe");

    // Stage on the exact same volume/directory so NTFS rename is an O(1) metadata swap.
    let staged_new = parent.join(format!("{file_name}.new"));
    let backup_old = parent.join(format!("{file_name}.old"));

    if staged_new.exists() {
        let _ = fs::remove_file(&staged_new);
    }
    fs::copy(verified_new_exe, &staged_new)
        .map_err(|e| format!("复制新版本到安装目录失败: {e}"))?;

    if backup_old.exists() {
        let _ = fs::remove_file(&backup_old);
    }

    let mut last_err = String::new();
    for attempt in 0..5 {
        match fs::rename(current_exe, &backup_old) {
            Ok(()) => {
                match fs::rename(&staged_new, current_exe) {
                    Ok(()) => return Ok(backup_old),
                    Err(e) => {
                        // Rollback immediately so the installation is never left missing!
                        let _ = fs::rename(&backup_old, current_exe);
                        last_err = format!("写入新版本失败（已自动回滚）: {e}");
                    }
                }
            }
            Err(e) => {
                last_err = format!("重命名旧程序失败: {e}");
            }
        }
        if attempt < 4 {
            std::thread::sleep(Duration::from_millis(140 * (attempt + 1)));
        }
    }

    let _ = fs::remove_file(&staged_new);
    Err(last_err)
}

/// Remove a leftover `.old` executable renamed during a previous self-update.
pub fn spawn_cleanup_old_exe(old_path: PathBuf) {
    std::thread::Builder::new()
        .name("omni-cleanup-old".to_string())
        .spawn(move || {
            for attempt in 0..8 {
                if !old_path.exists() {
                    return;
                }
                if fs::remove_file(&old_path).is_ok() {
                    tracing::info!("cleaned up previous executable: {}", old_path.display());
                    return;
                }
                std::thread::sleep(Duration::from_millis(350 * (attempt + 1)));
            }
        })
        .ok();
}

/// Download latest Release, verify SHA256 against `SHA256SUMS.txt`, atomically swap the running
/// executable (portable mode) or launch silent NSIS installer (Program Files mode), and spawn
/// the updated instance.
pub async fn download_verify_and_apply_update<F>(
    home_dir: &Path,
    on_progress: F,
) -> Result<UpdateApplyResult, String>
where
    F: Fn(UpdateProgressEvent) + Send + Sync,
{
    on_progress(UpdateProgressEvent {
        stage: "checking".into(),
        message: "正在检查最新正式版本...".into(),
        downloaded_bytes: 0,
        total_bytes: None,
        percent: 5,
    });

    let info = check_latest_release().await?;
    if !info.has_update {
        return Ok(UpdateApplyResult {
            updated: false,
            restarting: false,
            target_version: info.current_version.clone(),
            mode: "up_to_date".into(),
            sha256: String::new(),
            message: format!("当前已是最新版本 v{}", info.current_version),
        });
    }

    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let writable_portable = can_write_alongside(&current_exe);

    let (asset_name, download_url, mode) = if writable_portable {
        let name = info
            .portable_asset_name
            .clone()
            .ok_or_else(|| "最新 Release 缺少便携版 .exe 资产".to_string())?;
        let url = info
            .portable_download_url
            .clone()
            .ok_or_else(|| "最新 Release 缺少便携版下载链接".to_string())?;
        (name, url, "portable")
    } else {
        let name = info
            .setup_asset_name
            .clone()
            .ok_or_else(|| "最新 Release 缺少安装版 setup.exe 资产".to_string())?;
        let url = info
            .setup_download_url
            .clone()
            .ok_or_else(|| "最新 Release 缺少安装版下载链接".to_string())?;
        (name, url, "setup")
    };

    let checksums_url = info
        .checksums_url
        .clone()
        .ok_or_else(|| "最新 Release 缺少 SHA256SUMS.txt，为安全起见已拒绝更新".to_string())?;

    let client = build_http_client()?;

    on_progress(UpdateProgressEvent {
        stage: "checksums".into(),
        message: "正在获取官方 SHA256SUMS.txt 校验清单...".into(),
        downloaded_bytes: 0,
        total_bytes: None,
        percent: 12,
    });

    let sums_text = client
        .get(&checksums_url)
        .send()
        .await
        .map_err(|e| format!("下载 SHA256SUMS.txt 失败: {e}"))?
        .error_for_status()
        .map_err(|e| format!("获取 SHA256SUMS.txt 异常: {e}"))?
        .text()
        .await
        .map_err(|e| format!("读取 SHA256SUMS.txt 失败: {e}"))?;

    let expected_sha = lookup_sha256_in_sums(&sums_text, &asset_name)
        .ok_or_else(|| format!("SHA256SUMS.txt 中未找到 {asset_name} 的校验值，已拒绝更新"))?;

    let updates_dir = home_dir.join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| format!("创建 updates 目录失败: {e}"))?;
    let download_path = updates_dir.join(&asset_name);
    let part_path = updates_dir.join(format!("{asset_name}.part"));

    on_progress(UpdateProgressEvent {
        stage: "downloading".into(),
        message: format!("正在下载 v{} ({asset_name})...", info.latest_version),
        downloaded_bytes: 0,
        total_bytes: None,
        percent: 15,
    });

    let resp = client
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("下载新版安装包失败: {e}"))?
        .error_for_status()
        .map_err(|e| format!("下载新版安装包返回异常: {e}"))?;

    let total_bytes = resp.content_length();
    let mut stream = resp.bytes_stream();
    let mut out = File::create(&part_path).map_err(|e| format!("创建临时下载文件失败: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 15;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("下载中断: {e}"))?;
        out.write_all(&chunk)
            .map_err(|e| format!("写入临时下载文件失败: {e}"))?;
        hasher.update(&chunk);
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        let pct = match total_bytes {
            Some(total) if total > 0 => {
                let ratio = ((downloaded.saturating_mul(75)) / total).min(75) as u8;
                15u8.saturating_add(ratio)
            }
            _ => 50,
        };
        if pct >= last_pct.saturating_add(4) {
            last_pct = pct;
            on_progress(UpdateProgressEvent {
                stage: "downloading".into(),
                message: format!(
                    "正在下载 v{} ({:.1} MB)...",
                    info.latest_version,
                    (downloaded as f64) / (1024.0 * 1024.0)
                ),
                downloaded_bytes: downloaded,
                total_bytes,
                percent: pct,
            });
        }
    }
    out.flush()
        .map_err(|e| format!("刷新临时下载文件失败: {e}"))?;
    drop(out);

    on_progress(UpdateProgressEvent {
        stage: "verifying".into(),
        message: "正在校验 SHA256 完整性...".into(),
        downloaded_bytes: downloaded,
        total_bytes,
        percent: 92,
    });

    let digest = hasher.finalize();
    let actual_sha: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != expected_sha {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "SHA256 校验不匹配（期望 {}，实测 {}），已删除损坏文件",
            &expected_sha[..12],
            &actual_sha[..12]
        ));
    }

    if download_path.exists() {
        let _ = fs::remove_file(&download_path);
    }
    fs::rename(&part_path, &download_path).map_err(|e| format!("保存已校验的新版文件失败: {e}"))?;

    on_progress(UpdateProgressEvent {
        stage: "applying".into(),
        message: format!(
            "SHA256 校验通过，正在切换至 v{} 并重启...",
            info.latest_version
        ),
        downloaded_bytes: downloaded,
        total_bytes,
        percent: 96,
    });

    if mode == "portable" {
        let old_backup = replace_executable_atomically(&current_exe, &download_path)?;
        if let Some(parent) = current_exe.parent() {
            let _ = fs::write(
                parent.join("version.txt"),
                format!("{}\n", info.latest_version),
            );
        }
        let _ = crate::platform::create_start_menu_shortcut(&current_exe.to_string_lossy());
        let _ = fs::remove_file(&download_path);
        Command::new(&current_exe)
            .arg("--wait-pid")
            .arg(std::process::id().to_string())
            .arg("--cleanup-old")
            .arg(&old_backup)
            .spawn()
            .map_err(|e| format!("启动新版本程序失败: {e}"))?;

        on_progress(UpdateProgressEvent {
            stage: "done".into(),
            message: format!("已更新至 v{}，正在自动重启...", info.latest_version),
            downloaded_bytes: downloaded,
            total_bytes,
            percent: 100,
        });

        Ok(UpdateApplyResult {
            updated: true,
            restarting: true,
            target_version: info.latest_version.clone(),
            mode: "portable".into(),
            sha256: actual_sha,
            message: format!(
                "已自动更新至 v{}（SHA256 已校验），正在重启生效",
                info.latest_version
            ),
        })
    } else {
        Command::new(&download_path)
            .arg("/S")
            .spawn()
            .map_err(|e| format!("启动 NSIS 静默升级安装包失败: {e}"))?;

        on_progress(UpdateProgressEvent {
            stage: "done".into(),
            message: format!(
                "已启动 v{} 静默安装程序，当前进程即将退出完成升级...",
                info.latest_version
            ),
            downloaded_bytes: downloaded,
            total_bytes,
            percent: 100,
        });

        Ok(UpdateApplyResult {
            updated: true,
            restarting: true,
            target_version: info.latest_version.clone(),
            mode: "setup".into(),
            sha256: actual_sha,
            message: format!(
                "已启动 v{} 安装升级器（SHA256 已校验），即将重启",
                info.latest_version
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("0.1.2", "v0.1.3"));
        assert!(is_newer_version("0.1.3", "0.2.0"));
        assert!(is_newer_version("0.1.3-beta.1", "0.1.3"));
        assert!(!is_newer_version("0.1.3", "0.1.3"));
        assert!(!is_newer_version("0.1.3", "0.1.2"));
        assert!(!is_newer_version("0.1.3", "0.1.3-rc.1"));
    }

    #[test]
    fn parses_sha256sums_with_bom_and_case_insensitivity() {
        let sample = "\u{feff}15e51cb533e556d2aabe339e23c4e0920451573ca7739211ba521986e7999464  OmniAssistant-0.1.2-x64-portable.exe\n\
                      2D106C4221DB367E47B1901077DA8A1EFDA59748D628676424CF5E52FDB4074B *OmniAssistant_0.1.2_x64-setup.exe\n";
        assert_eq!(
            lookup_sha256_in_sums(sample, "OmniAssistant-0.1.2-x64-portable.exe").as_deref(),
            Some("15e51cb533e556d2aabe339e23c4e0920451573ca7739211ba521986e7999464")
        );
        assert_eq!(
            lookup_sha256_in_sums(sample, "omniassistant_0.1.2_x64-setup.exe").as_deref(),
            Some("2d106c4221db367e47b1901077da8a1efda59748d628676424cf5e52fdb4074b")
        );
        assert!(lookup_sha256_in_sums(sample, "missing.exe").is_none());
    }

    #[test]
    fn atomic_replace_swaps_binary_and_preserves_backup() {
        let dir = tempfile::tempdir().unwrap();
        let cur = dir.path().join("omni-assistant.exe");
        let new_bin = dir.path().join("downloaded.exe");
        fs::write(&cur, b"old-version-bytes").unwrap();
        fs::write(&new_bin, b"new-version-bytes-v0.1.3").unwrap();

        let backup = replace_executable_atomically(&cur, &new_bin).unwrap();
        assert_eq!(fs::read(&cur).unwrap(), b"new-version-bytes-v0.1.3");
        assert_eq!(fs::read(&backup).unwrap(), b"old-version-bytes");
    }

    #[test]
    fn computes_exact_sha256_for_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("hello.bin");
        fs::write(&p, b"abc").unwrap();
        assert_eq!(
            compute_file_sha256(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
