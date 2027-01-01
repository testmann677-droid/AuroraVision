# Builds Aurora Vision and Aurora Vision Setup for Windows x64 (gnullvm, no Visual Studio needed).
# Makes dist\AuroraVision.exe, dist\AuroraVision-Setup.exe, dist\AuroraVision-<version>.zip.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

cargo build --release --locked
if ($LASTEXITCODE) { throw 'The app build failed' }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\x86_64-pc-windows-gnullvm\release\aurora-vision.exe dist\AuroraVision.exe -Force

# The installer carries the app inside it. It links with its own icon, version and admin manifest.
$env:AURORA_PAYLOAD = (Resolve-Path dist\AuroraVision.exe).Path
$res = (Resolve-Path 'installer\installer.res').Path
$env:RUSTFLAGS = "-Clinker-flavor=ld.lld -Clink-self-contained=yes -Clink-arg=$res"
Push-Location installer
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'The installer build failed' }
} finally {
    Pop-Location
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
}
Copy-Item installer\target\x86_64-pc-windows-gnullvm\release\aurora-setup.exe dist\AuroraVision-Setup.exe -Force

# The portable zip: unpack anywhere and run AuroraVision.exe.
$folder = 'dist\AuroraVision'
Remove-Item -Recurse -Force $folder -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item dist\AuroraVision.exe $folder
Copy-Item LICENSE, THIRD-PARTY.md, README.md $folder
Compress-Archive $folder "dist\AuroraVision-$version.zip" -Force

Get-FileHash dist\AuroraVision.exe, dist\AuroraVision-Setup.exe, "dist\AuroraVision-$version.zip" | Select-Object Hash, Path
