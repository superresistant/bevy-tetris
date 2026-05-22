$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

cargo build --verbose --release
Compress-Archive `
    -Path "target/release/bevy_tetris.exe", "assets/fonts/*" `
    -DestinationPath "bevy-tetris-windows-release.zip" `
    -Force
