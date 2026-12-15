# Запуск `tauri dev` с логом и автоматическим возвратом панели задач.
#   powershell -ExecutionPolicy Bypass -File .\scripts\run-dev.ps1
# UTF-8 в консоли: иначе русские строки лога превращаются в кракозябры.
try { chcp 65001 | Out-Null; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$restore = Join-Path $PSScriptRoot 'restore-taskbar.ps1'
$log = Join-Path $root 'logs\dev.log'
New-Item -ItemType Directory -Force -Path (Split-Path $log) | Out-Null

# На случай, если прошлый запуск упал и панель осталась скрытой.
& $restore

$env:RUST_BACKTRACE = '1'
npm run tauri dev 2>&1 | Tee-Object -FilePath $log

# После выхода (в том числе аварийного) возвращаем панель.
& $restore

Write-Host ''
Write-Host '=== Паники и ошибки из лога ===' -ForegroundColor Yellow
Select-String -Path $log -Pattern 'panicked at|error(\[|:)|\[tray\]|\[weather\]|\[calendar\]|\[js:' -Context 0,3 | Select-Object -First 40
