# Build a no-install Windows zip from an already-built release binary:
#   cargo build --release
#   pwsh scripts/package-portable.ps1
#
# The zip is a plain directory: editor-lite.exe, README, LICENSE and the SVG
# icon. No installer, no registry writes, no Start Menu entry.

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

Copy-Item -Path $bin -Destination "$root/editor-lite.exe"
Copy-Item -Path README.md, LICENSE, "assets/icon.svg" -Destination $root

@"
editor-lite $version — Windows x64 portable

No installer. Extract anywhere and run:

    editor-lite.exe

Open a folder from the command line instead of the current directory:

    editor-lite.exe C:\path\to\project

Only a 64-bit Windows 10/11 system is required; rendering goes through
Direct3D 12 (WARP works when there is no GPU). The build uses the static
MSVC runtime, so no Visual C++ redistributable is needed.

Keep README.md for the full feature list and known limits. This zip was
built and linked on GitHub's windows-latest runner; it has not been
launched on a physical Windows machine yet.
"@ | Set-Content -Encoding utf8 "$root/PORTABLE.txt"

Compress-Archive -Path "$root/*" -DestinationPath "dist/$name.zip" -Force
Write-Host "built dist/$name.zip"
