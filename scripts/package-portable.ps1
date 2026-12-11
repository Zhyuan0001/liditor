# Build a no-install Windows zip from an already-built release binary:
#   cargo build --release
#   pwsh scripts/package-portable.ps1
#
# The zip is a plain directory: editor-lite.exe, README.txt and LICENSE.txt.
# No installer, no registry writes, no Start Menu entry.

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

$bin = "target/release/editor-lite.exe"
if (-not (Test-Path $bin)) {
    throw "binary not found: $bin (build it first: cargo build --release)"
}

$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.*)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$name = "editor-lite-$version-windows-x64-portable"
$root = "dist/$name"

Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $root | Out-Null

Copy-Item $bin "$root/editor-lite.exe"
Copy-Item LICENSE "$root/LICENSE.txt"

# One short read-me instead of a markdown file, a licence and a separate note: everything a
# person needs after unzipping, and nothing they have to guess at.
@"
editor-lite $version - Windows x64 portable

No installer. Extract anywhere and run:

    editor-lite.exe

To open a folder instead of the current directory:

    editor-lite.exe C:\path\to\project

Requirements: 64-bit Windows 10 or 11. Rendering goes through Direct3D 12
(WARP works when there is no GPU). The build uses the static MSVC runtime, so no
Visual C++ redistributable is needed.

Keys:  Ctrl+P command palette   Ctrl+E markdown preview   Ctrl+F find
       Ctrl+S save              F12 go to definition      F1 all shortcuts
Config: %USERPROFILE%\.config\editor-lite\config.toml (theme, language, keys, LSP)

Docs and source: https://github.com/Zhyuan0001/editor-lite
Licence: MIT, see LICENSE.txt
"@ | Set-Content -Encoding utf8 "$root/README.txt"

Compress-Archive -Path "$root/*" -DestinationPath "dist/$name.zip" -Force
Write-Host "built dist/$name.zip"
