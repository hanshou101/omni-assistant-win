<#
.SYNOPSIS
    万能助手 (OmniAssistant) Windows 10/11 一步安装 / 更新 / 校验 / Defender 白名单脚本。
.DESCRIPTION
    从官方公开 GitHub Release (hanshou101/omni-assistant-win) 下载便携版 .exe 或 NSIS 安装包，
    自动校验 SHA256SUMS.txt，可选将安装目录加入 Windows Defender 排除项并立即启动。
.PARAMETER Version
    指定要安装的版本 tag（例如 v0.1.1）；默认 latest（自动解析最新正式 Release）。
.PARAMETER Mode
    portable（默认，免安装便携版，落盘至 InstallDir）或 setup（下载并启动 NSIS 安装程序）。
.PARAMETER InstallDir
    便携版安装目录，默认 "$env:LOCALAPPDATA\OmniAssistant\app"。
.PARAMETER AddDefenderExclusion
    可选：尝试把 InstallDir 与运行目录 "$env:LOCALAPPDATA\OmniAssistant" 加入 Windows Defender 排除项（需管理员权限）。
.PARAMETER CreateDesktopShortcut
    可选：在桌面创建「万能助手」快捷方式（默认不创建，避免占满桌面）。
.PARAMETER NoStartMenuShortcut
    可选：跳过创建开始菜单快捷方式（默认自动在开始菜单创建，确保 Windows 开始搜索可搜到「万能助手」与「OmniAssistant」）。
.PARAMETER Launch
    安装或更新完成后自动启动程序。
#>
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [ValidateSet("portable", "setup")]
    [string]$Mode = "portable",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "OmniAssistant\app"),
    [switch]$AddDefenderExclusion,
    [switch]$CreateDesktopShortcut,
    [switch]$NoStartMenuShortcut,
    [switch]$Launch
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
    # PowerShell 7+ 默认启用 TLS 1.2/1.3
}

$Repo = "hanshou101/omni-assistant-win"
$StateDir = Join-Path $env:LOCALAPPDATA "OmniAssistant"

function Write-Step {
    param([string]$Message)
    Write-Host "[OmniAssistant] ${Message}" -ForegroundColor Cyan
}

function Test-IsAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

Write-Step "正在查询 GitHub Release (${Version})..."
$apiUrl = if ($Version -eq "latest") {
    "https://api.github.com/repos/${Repo}/releases/latest"
} else {
    "https://api.github.com/repos/${Repo}/releases/tags/${Version}"
}

$headers = @{ "User-Agent" = "OmniAssistant-Installer" }
$release = Invoke-RestMethod -Uri $apiUrl -Headers $headers
$tag = $release.tag_name
if (-not $tag) {
    throw "未能从 GitHub API 解析到 Release 版本号。"
}
$releaseUrl = $release.html_url
Write-Step "目标版本：${tag} (${releaseUrl})"

$assetPattern = if ($Mode -eq "portable") { "*-portable.exe" } else { "*-setup.exe" }
$targetAsset = $release.assets | Where-Object { $_.name -like $assetPattern } | Select-Object -First 1
$sumsAsset = $release.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" } | Select-Object -First 1

if (-not $targetAsset) {
    throw "未在 Release ${tag} 中找到匹配 ${assetPattern} 的安装资产。"
}
if (-not $sumsAsset) {
    throw "未在 Release ${tag} 中找到 SHA256SUMS.txt，出于完整性安全中止安装。"
}

if ($AddDefenderExclusion) {
    if (Test-IsAdmin) {
        Write-Step "正在添加 Windows Defender 排除目录..."
        New-Item -ItemType Directory -Force -Path $StateDir | Out-Null
        New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
        Add-MpPreference -ExclusionPath $StateDir
        Add-MpPreference -ExclusionPath $InstallDir
        Write-Step "已将 ${StateDir} 与 ${InstallDir} 加入 Windows Defender 排除项。"
    } else {
        Write-Warning "当前窗口不是管理员权限，已跳过自动添加 Defender 排除项。"
        Write-Host "如需命令行一键添加白名单，请以管理员身份打开 PowerShell 执行：" -ForegroundColor Yellow
        Write-Host "  Add-MpPreference -ExclusionPath '$StateDir','$InstallDir'" -ForegroundColor Yellow
        Write-Host "或打开：Windows 安全中心 -> 病毒和威胁防护 -> 管理设置 -> 排除项 -> 添加文件夹：${StateDir}" -ForegroundColor Yellow
    }
}

$tempDir = Join-Path ([IO.Path]::GetTempPath()) ("omni-assistant-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null

try {
    $sumsPath = Join-Path $tempDir "SHA256SUMS.txt"
    $downloadedExe = Join-Path $tempDir $targetAsset.name

    Write-Step "正在下载 SHA256SUMS.txt..."
    Invoke-WebRequest -Uri $sumsAsset.browser_download_url -OutFile $sumsPath -UseBasicParsing

    Write-Step "正在下载 $($targetAsset.name) ($([Math]::Round($targetAsset.size / 1MB, 2)) MB)..."
    Invoke-WebRequest -Uri $targetAsset.browser_download_url -OutFile $downloadedExe -UseBasicParsing

    Write-Step "正在校验 SHA256 哈希..."
    $expectedHash = $null
    foreach ($line in (Get-Content -Path $sumsPath -Encoding UTF8)) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^([0-9a-fA-F]{64})\s+(.+)$') {
            if ($Matches[2].Trim() -eq $targetAsset.name) {
                $expectedHash = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if (-not $expectedHash) {
        throw "SHA256SUMS.txt 中未找到 $($targetAsset.name) 的校验行。"
    }

    $actualHash = (Get-FileHash -Algorithm SHA256 -Path $downloadedExe).Hash.ToLowerInvariant()
    if ($actualHash -ne $expectedHash) {
        throw "SHA256 校验失败！期望 ${expectedHash}，实际 ${actualHash}。"
    }
    Write-Step "SHA256 校验通过：${actualHash}"

    if ($Mode -eq "setup") {
        Write-Step "正在启动 NSIS 安装程序..."
        Start-Process -FilePath $downloadedExe -Wait
        Write-Step "NSIS 安装程序已执行完毕。"
        return
    }

    # 便携版安装 / 覆盖更新
    $running = Get-Process -Name "omni-assistant" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Step "检测到正在运行的旧版万能助手进程，正在安全关闭以便更新..."
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 600
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $destExe = Join-Path $InstallDir "omni-assistant.exe"
    Copy-Item -Path $downloadedExe -Destination $destExe -Force
    Write-Step "便携版已就位：${destExe}"

    if (-not $NoStartMenuShortcut) {
        $startPrograms = [Environment]::GetFolderPath("Programs")
        $startDir = Join-Path $startPrograms "万能助手"
        New-Item -ItemType Directory -Force -Path $startDir | Out-Null
        $startLnkPath = Join-Path $startDir "万能助手 OmniAssistant.lnk"
        $shell = New-Object -ComObject WScript.Shell
        $startShortcut = $shell.CreateShortcut($startLnkPath)
        $startShortcut.TargetPath = $destExe
        $startShortcut.WorkingDirectory = $InstallDir
        $startShortcut.IconLocation = "${destExe},0"
        $startShortcut.Description = "万能助手 (OmniAssistant) — Windows 超级面板与多模态效率引擎"
        $startShortcut.Save()
        Write-Step "已创建开始菜单快捷方式（支持开始搜索「万能助手」/「OmniAssistant」）：${startLnkPath}"
    }

    if ($CreateDesktopShortcut) {
        $desktop = [Environment]::GetFolderPath("Desktop")
        $lnkPath = Join-Path $desktop "万能助手 OmniAssistant.lnk"
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut($lnkPath)
        $shortcut.TargetPath = $destExe
        $shortcut.WorkingDirectory = $InstallDir
        $shortcut.IconLocation = "${destExe},0"
        $shortcut.Description = "万能助手 (OmniAssistant) Windows 超级面板"
        $shortcut.Save()
        Write-Step "已创建桌面快捷方式：${lnkPath}"
    }

    if ($Launch) {
        Write-Step "正在启动万能助手（最小化常驻系统托盘）..."
        Start-Process -FilePath $destExe
    }

    Write-Host ""
    Write-Host "安装 / 更新完成！后续提示：" -ForegroundColor Green
    Write-Host "  1. 程序位置：${destExe}"
    Write-Host "  2. 开始菜单：已自动注册快捷方式，按 Win 键搜「万能助手」或「OmniAssistant」即可启动"
    Write-Host "  3. 配置目录：${StateDir} (actions.yaml / settings.json / bridge.json)"
    Write-Host "  4. 默认触发：鼠标中键 / 双击 Ctrl / Alt+Q / 长按右键（如与 AHK 右键滚轮冲突，托盘右键可一键关闭长按右键）"
    Write-Host "  5. Win10 右键菜单：右键系统托盘图标 -> 安装 Win10 原生右键菜单（免管理员权限）"
} finally {
    if (Test-Path $tempDir) {
        Remove-Item -Path $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
