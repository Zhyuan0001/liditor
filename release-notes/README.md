# Release Notes / 发布说明

本目录存放每个版本的**中英双语发布说明**，由 `.github/workflows/release-portable.yml` 的 `publish` 任务直接读取，作为 GitHub Release 的正文（`body_path`）。

This directory holds the **English + 简体中文 release notes** for each version. `.github/workflows/release-portable.yml` reads them directly for the GitHub Release body (`body_path`).

## How it works / 工作方式

1. **Version comes from `Cargo.toml` / 版本号取自 `Cargo.toml`**：工作流自动读取根目录 `Cargo.toml` 中 `[workspace.package]` 的 `version`，标签名为 `v<version>`，Release 标题为 `Liditor <version>`。版本号包含 `-`（如 `0.7.0-alpha`）时自动标记为 prerelease。
2. **Lookup order / 文件查找顺序**：优先读取 `release-notes/v<version>.md`（例如 `v0.6.2.md`）；如果找不到对应文件，则回退使用 `release-notes/_template.md`，保证任何情况下发布出去的正文都是简洁的中英双语，而不是英文历史日志大杂烩。
3. **Placeholders / 可用占位符**：在 `.md` 文件中可使用以下占位符，发布前由工作流自动替换：
   - `{{VERSION}}`：不带 `v` 的版本号，如 `0.6.2`
   - `{{TAG}}`：带 `v` 的标签名，如 `v0.6.2`
   - `{{REPO}}`：仓库全名，如 `Zhyuan0001/liditor`
   - `{{SERVER}}`：GitHub 服务地址，如 `https://github.com`
4. **Structure convention / 排版约定**：建议每个文件只包含当前版本的内容——下载表格、`## English`（本版亮点 + 运行与要求）、`## 简体中文`（与英文对应的中文说明）。**不要把历史旧版本的 changelog 复制进来**；完整历史见根目录 `../CHANGELOG.md`。
5. **Bilingual balance / 双语平衡**：英文与中文部分的要点数量和顺序保持一致。`v0.6.1` 起的 GitHub Release 网页正文均为中英双语；更早发布时只有英文正文的历史版本（`v0.1.0`–`v0.6.0`），其双语版本统一维护在 [`CHANGELOG.md`](../CHANGELOG.md)（`v0.6.0` 的单文件也保存在 [`v0.6.0.md`](./v0.6.0.md)）。

## How to cut a release / 发版步骤

1. 修改根目录 `Cargo.toml` 的 `[workspace.package] version`（必要时同步更新 `Cargo.lock`）。
2. 新建 `release-notes/v<新版本号>.md`（复制 `v0.6.2.md` 或 `_template.md` 修改即可），并在 `CHANGELOG.md` 中加入对应条目。
3. 更新 `.release-trigger` 文件内容并推送到默认分支（或手动运行 `release-portable` workflow）。只推送普通分支或只改本目录文件**不会**触发发布。
