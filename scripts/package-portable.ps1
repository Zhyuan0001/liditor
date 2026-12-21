# Build a no-install Windows zip from an already-built release binary:
#   cargo build --release
#   pwsh scripts/package-portable.ps1
#
# The zip is a plain directory: liditor.exe, README.txt and LICENSE.txt.
# No installer, no registry writes, no Start Menu entry.

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

$bin = "target/release/liditor.exe"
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
@"
Portable data for Liditor.

Keep this folder next to liditor.exe. While it exists, config.toml, themes\ and
state\ (session, Hot Exit backups, local history, diag.log) are read and written
here and nothing goes to %USERPROFILE%. Delete or rename this folder to fall back
to %USERPROFILE%\.config\liditor and %USERPROFILE%\.local\state\liditor.
"@ | Set-Content -Encoding utf8 "$root/data/README.txt"

# One short read-me instead of a markdown file, a licence and a separate note: everything a
# person needs after unzipping, and nothing they have to guess at.
@"
Liditor $version - Windows x64 portable

No installer. Extract anywhere and run:

    liditor.exe

To open a folder instead of the current directory:

    liditor.exe C:\path\to\project

Requirements: 64-bit Windows 10 or 11. Rendering goes through Direct3D 12
(WARP works when there is no GPU). The build uses the static MSVC runtime, so no
Visual C++ redistributable is needed.

Keys:  Ctrl+P command palette   Ctrl+E markdown preview   Ctrl+F find
       Ctrl+S save              F12 go to definition      F1 command palette
Portable data: settings, themes and session live in the data\ folder beside liditor.exe
           (data\config.toml, data\themes\, data\state\). Nothing is written to your
           user profile while data\ exists; delete it to use %USERPROFILE% instead.

Docs and source: https://github.com/Zhyuan0001/liditor
Licence: MITNC-1.0 (MIT + NO Claude, source-available), see LICENSE.txt
"@ | Set-Content -Encoding utf8 "$root/README.txt"

Compress-Archive -Path "$root/*" -DestinationPath "dist/$name.zip" -Force
Write-Host "built dist/$name.zip"
