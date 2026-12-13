# Собирает Winland-share.zip для друга: exe + скрипты + инструкция.
# Сначала должен быть выполнен install.ps1 (он собирает exe).
#   powershell -ExecutionPolicy Bypass -File .\pack.ps1
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$exe = Join-Path $root 'src-tauri\target\release\winland.exe'
if (-not (Test-Path $exe)) { throw 'Нет exe. Сначала запустите install.ps1.' }

$stage = Join-Path $env:TEMP 'Winland-share'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage | Out-Null

Copy-Item $exe (Join-Path $stage 'winland.exe')
Copy-Item (Join-Path $root 'restore-taskbar.ps1') $stage
Copy-Item (Join-Path $root 'share\install-friend.ps1') $stage
Copy-Item (Join-Path $root 'share\README.txt') $stage

$zip = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Winland-share.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Write-Host "Готово: $zip" -ForegroundColor Green
