# Build a no-install Windows zip from an already-built release binary:
#   cargo build --release
#   pwsh scripts/package-portable.ps1
#
# The zip is a plain directory: liditor.exe, README.txt (English + 简体中文) and
# LICENSE.txt. No installer, no registry writes, no Start Menu entry.

param([string]$Bin = "target/release/liditor.exe")

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

$bin = $Bin
if (-not (Test-Path $bin)) {
    throw "binary not found: $bin (build it first: cargo build --release)"
}

$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.*)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$name = "liditor-$version-windows-x64-portable"
$root = "dist/$name"

Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $root | Out-Null

Copy-Item $bin "$root/liditor.exe"
Copy-Item LICENSE "$root/LICENSE.txt"
New-Item -ItemType Directory -Force "$root/data" | Out-Null
@'
Portable data for Liditor.

Keep this folder next to liditor.exe. While it exists, config.toml, themes\ and
state\ (session, Hot Exit backups, local history, diag.log) are read and written
here and nothing goes to %USERPROFILE%. Delete or rename this folder to fall back
to %USERPROFILE%\.config\liditor and %USERPROFILE%\.local\state\liditor.

Liditor 便携数据目录。

请保持此文件夹与 liditor.exe 放在一起。只要它存在，config.toml、themes\ 与
state\（会话、Hot Exit 备份、本地历史、diag.log）都只在这里读写，不会写入你的
用户目录（%USERPROFILE%）。删除或重命名此文件夹即可恢复使用用户目录下的
.config\liditor 与 .local\state\liditor。
'@ | Set-Content -Encoding utf8 "$root/data/README.txt"

# Bilingual quick-start inside the zip: accurate CLI usage (cwd or LIDITOR_ROOT, not
# positional folder arguments) and current default keybindings.
@"
Liditor $version - Windows x64 portable
English | 简体中文 (中文见下半部分)

[ English ]

No installer. Extract anywhere and run liditor.exe from the folder you want to
open (Liditor opens the current working directory, or LIDITOR_ROOT if set):

    Set-Location C:\path\to\project
    .\liditor.exe

Or open a specific folder from PowerShell via LIDITOR_ROOT:

    `$env:LIDITOR_ROOT = "C:\path\to\project"
    .\liditor.exe

Inside the editor, press Ctrl+O to open a file, Ctrl+Shift+O to open a folder,
or Ctrl+P for fuzzy quick open.

Requirements: 64-bit Windows 10 or 11. Rendering goes through Direct3D 12 (WARP
works when there is no GPU). Static MSVC runtime: no Visual C++ redistributable
needed. The zip is not code-signed, so SmartScreen may show a prompt on first run
(click "More info" -> "Run anyway").

Keys:  Ctrl+P quick open        Ctrl+Shift+P / F1 command palette
       Ctrl+E markdown preview  Ctrl+F find      Ctrl+S save
       F12 go to definition     Ctrl+, settings  Ctrl+B toggle sidebar

Portable data: settings, themes and session live in the data\ folder beside
liditor.exe (data\config.toml, data\themes\, data\state\). Nothing is written to
%USERPROFILE% while data\ exists; delete or rename it to use your profile instead.

Docs and source (English / 简体中文):
  https://github.com/Zhyuan0001/liditor
  https://github.com/Zhyuan0001/liditor/blob/main/README.zh-CN.md
Licence: MITNC-1.0 (MIT + NO CLAUDE, source-available), see LICENSE.txt.
  Distributed under MITNC-1.0. Copies originally obtained under MIT keep their MIT terms.

------------------------------------------------------------------------

[ 简体中文 ]

无需安装，解压到任意位置即可。Liditor 默认把当前工作目录作为工作区（若设置了
LIDITOR_ROOT 环境变量则优先使用它）。请在 PowerShell 中先进入要打开的文件夹：

    Set-Location C:\path\to\project
    .\liditor.exe

或者通过环境变量 LIDITOR_ROOT 指定要打开的文件夹：

    `$env:LIDITOR_ROOT = "C:\path\to\project"
    .\liditor.exe

在编辑器内按 Ctrl+O 打开文件、Ctrl+Shift+O 打开文件夹、Ctrl+P 快速查找文件。

运行要求：64 位 Windows 10 或 11，Direct3D 12（无显卡时可走 WARP）。已静态链接
MSVC 运行时，无需另装 Visual C++ 运行库。压缩包未做代码签名，首次运行若弹出
SmartScreen 提示，点击“更多信息”→“仍要运行”即可。

默认快捷键：
  Ctrl+P 快速打开          Ctrl+Shift+P / F1 命令面板
  Ctrl+E Markdown 预览     Ctrl+F 查找        Ctrl+S 保存
  F12 跳转到定义           Ctrl+, 设置         Ctrl+B 开关侧栏

便携数据：设置、主题和会话保存在 liditor.exe 旁的 data\ 文件夹
（data\config.toml、data\themes\、data\state\）。只要 data\ 存在就不会写入
%USERPROFILE%；删除或重命名它即可改用用户目录。

文档与源码：
  https://github.com/Zhyuan0001/liditor/blob/main/README.zh-CN.md
许可证：MITNC-1.0（MIT + NO CLAUDE，源码可用），详见 LICENSE.txt。
  按 MITNC-1.0 分发；已按 MIT 获取的历史副本仍保持原 MIT 授权。
"@ | Set-Content -Encoding utf8 "$root/README.txt"

Compress-Archive -Path "$root/*" -DestinationPath "dist/$name.zip" -Force
Write-Host "built dist/$name.zip"
