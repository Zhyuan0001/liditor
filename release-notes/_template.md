<p align="center">
  <strong>Liditor {{VERSION}}</strong> · <a href="#english">English</a> · <a href="#简体中文">简体中文</a>
</p>

Liditor is a native, lightweight code editor between a notepad and a full IDE — Rust + Rune, one binary, no Electron, no WebView, no plugins, no telemetry.

Liditor 是一款介于记事本与完整 IDE 之间的原生轻量代码编辑器：Rust + Rune 编写、单二进制、无 Electron、无 WebView、无插件、零遥测，默认中文界面并可实时切换英文。

### Downloads / 下载

| Platform / 平台 | File / 文件 | Notes / 说明 |
| --- | --- | --- |
| Windows x64 | [liditor-{{VERSION}}-windows-x64-portable.zip]({{SERVER}}/{{REPO}}/releases/download/{{TAG}}/liditor-{{VERSION}}-windows-x64-portable.zip) | Windows 10/11 x64 · Direct3D 12 (WARP ok) · static MSVC |
| Linux x86_64 | [liditor-{{VERSION}}-linux-x86_64-portable.tar.gz]({{SERVER}}/{{REPO}}/releases/download/{{TAG}}/liditor-{{VERSION}}-linux-x86_64-portable.tar.gz) | glibc 2.35+ (Ubuntu 22.04) · libxkbcommon + Vulkan |
| SHA-256 | [SHA256SUMS.txt]({{SERVER}}/{{REPO}}/releases/download/{{TAG}}/SHA256SUMS.txt) | Checksums for both archives / 校验和 |

- [Full changelog / 完整更新日志]({{SERVER}}/{{REPO}}/blob/{{TAG}}/CHANGELOG.md)
- [English README]({{SERVER}}/{{REPO}}/blob/{{TAG}}/README.md) · [中文说明]({{SERVER}}/{{REPO}}/blob/{{TAG}}/README.zh-CN.md)

## English

### Run it

- **Windows:** extract the `.zip` anywhere and run `liditor.exe` from the folder you want to open. Static MSVC runtime — no Visual C++ redistributable needed. (Unsigned build: SmartScreen → *More info → Run anyway*.)
- **Linux:** extract the `.tar.gz` and run `./liditor` inside your project folder (or set `LIDITOR_ROOT=/path/to/project`). On a machine without a GPU, run `./setup-env.sh` once (no sudo), then `. ~/rune-env/env.sh` before launching.
- **Portable data:** while the bundled `data/` folder stays beside the binary, settings, themes and sessions are stored only there — never in your user profile. Delete or rename `data/` to use `~/.config/liditor` / `%USERPROFILE%\.config\liditor`.

### Notes

- Highlighted fixes and features for this version are listed in [CHANGELOG.md]({{SERVER}}/{{REPO}}/blob/{{TAG}}/CHANGELOG.md). For curated release highlights, add `release-notes/{{TAG}}.md` to the repository before cutting the release.

### Licence

Liditor is released under the **MIT + NO CLAUDE License** (`MITNC-1.0`, SPDX `LicenseRef-MITNC-1.0`): source-available, not OSI open source. Current source and new releases are distributed under MITNC-1.0; copies originally obtained under MIT remain licensed under their original MIT terms. See `LICENSE.txt` inside the archive and [`LICENSE`]({{SERVER}}/{{REPO}}/blob/{{TAG}}/LICENSE). No macOS builds.

## 简体中文

### 运行方式

- **Windows：** 解压 `.zip` 到任意位置，在 PowerShell 中进入要打开的目录后运行 `.\liditor.exe`。已静态链接 MSVC 运行时，无需安装 Visual C++ 运行库。（未签名版本若触发 SmartScreen，点“更多信息 → 仍要运行”。）
- **Linux：** 解压 `.tar.gz`，进入项目目录执行 `./liditor`（或设置 `LIDITOR_ROOT=/path/to/project`）。无显卡机器先运行一次 `./setup-env.sh`（无需 sudo），再执行 `. ~/rune-env/env.sh` 后启动。
- **便携数据：** 只要可执行文件旁的 `data/` 目录存在，配置、主题和会话都只写入 `data/`，不碰用户目录；删除或重命名 `data/` 即恢复用户目录模式。

### 说明

- 本版本的详细修复与新功能清单请查看 [CHANGELOG.md]({{SERVER}}/{{REPO}}/blob/{{TAG}}/CHANGELOG.md)。如需在 Release 页面展示定制亮点摘要，可在发版前于仓库中添加 `release-notes/{{TAG}}.md`。

### 许可证

Liditor 采用 **MIT + NO CLAUDE License**（`MITNC-1.0`，SPDX `LicenseRef-MITNC-1.0`）授权：源码可用（source-available），不属于 OSI 认证开源许可证；当前源码与新发布按 MITNC-1.0 分发，已按 MIT 获取的历史副本仍保持原 MIT 授权。全文见压缩包内 `LICENSE.txt` 与仓库 [`LICENSE`]({{SERVER}}/{{REPO}}/blob/{{TAG}}/LICENSE)。不提供 macOS 构建。
