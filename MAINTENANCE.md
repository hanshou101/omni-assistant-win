# Maintenance & Integration Guide

本仓库（`hanshou101/omni-assistant-win`）是 **万能助手（OmniAssistant）** Windows 原生引擎的权威源码仓库，包含 Rust + Tauri v2 + React/TS 源码、测试、`windows-latest` CI 与 GitHub Release 发布流水线。

## 与 Obsidian 插件合集仓的跨仓集成契约

本仓库作为 Git Submodule 挂载在配套 Obsidian 插件合集仓的 `submodules/omni-assistant-win` 路径下。凡涉及构建、发版、协议字段变更或合集联动前，请先同时阅读：

1. 本仓双端共享协议：[`docs/PROTOCOL.md`](./docs/PROTOCOL.md)
2. 合集仓 Submodule 集成契约：`SUBMODULE_INTEGRATION.md`
3. 合集仓集成与使用手册：`docs/万能助手-OmniAssistant.md`

### 跨仓交付红线

1. **先子仓合并发版，再更新合集 gitlink**：所有源码改动在本仓走 PR → `windows-latest` CI 全绿 → 合并 `main` → 推送 `vX.Y.Z` tag → 核实 GitHub Release 资产（便携 `.exe`、NSIS 安装包、`SHA256SUMS.txt`）上传完成且可下载。
2. **协议变更双端同步**：修改 `actions.yaml`、`ContextPayload`、`bridge.json` 或 Loopback HTTP API 任意字段时，先更新 `docs/PROTOCOL.md`，并在本仓与 `plugins/omni-assistant` 同步补齐双向测试。
3. **公有仓零敏感红线**：本仓为 PUBLIC 仓库，严禁提交任何个人 API Key、Token、本机用户名路径、私有仓库名或内部域名。

## 发布新版本步骤

1. 同步更新三处版本号：`package.json`（及 `package-lock.json`）、`src-tauri/Cargo.toml`（及 `src-tauri/Cargo.lock`）、`src-tauri/tauri.conf.json`。
2. 运行本地检查并通过 PR 的 `windows-latest` CI（`ci.yml`）：
   ```bash
   npm ci && npm run typecheck && npm test && npm run build
   cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
   cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml
   ```
3. 合并 PR 到 `main` 后在合并提交上打 tag 并推送触发 `release.yml`：
   ```bash
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
4. 核验 `gh release view vX.Y.Z` 与 `SHA256SUMS.txt` 后，再在合集仓独立 PR 中推进 `submodules/omni-assistant-win` gitlink 并登记集成记录。
