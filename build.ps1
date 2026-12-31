# Сборка портативного PS5MX (не трогает PS5 по сети)
$ErrorActionPreference = 'Stop'
$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path
Set-Location $PSScriptRoot
cargo build --release
$dest = Join-Path $PSScriptRoot 'dist'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'target\release\ps5mx.exe') (Join-Path $dest 'PS5MX.exe') -Force
New-Item -ItemType Directory -Force -Path (Join-Path $dest 'data') | Out-Null
Write-Host "Готово: $dest\PS5MX.exe"