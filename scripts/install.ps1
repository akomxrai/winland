# Сборка Winland (экспериментальный проект: Windows 10/11 в духе Linux), ярлык на рабочем столе и автозапуск.
#   powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

# Прежняя версия (до переименования) называлась tauri-app.exe: закрываем, чтобы не работали две оболочки сразу.
Get-Process tauri-app -ErrorAction SilentlyContinue | Stop-Process -Force

Write-Host '=== Сборка (release), несколько минут ===' -ForegroundColor Yellow
npm run tauri build -- --no-bundle
if ($LASTEXITCODE -ne 0) { throw 'Сборка не удалась — пришлите вывод выше.' }

$exe = Join-Path $root 'src-tauri\target\release\winland.exe'
if (-not (Test-Path $exe)) { throw "Не найден $exe" }

$sh = New-Object -ComObject WScript.Shell
function New-Link($path, $target, $arguments, $desc) {
    $l = $sh.CreateShortcut($path)
    $l.TargetPath = $target
    if ($arguments) { $l.Arguments = $arguments }
    $l.WorkingDirectory = Split-Path $target
    $l.Description = $desc
    $l.IconLocation = "$target,0"
    $l.Save()
}

$desktop = [Environment]::GetFolderPath('Desktop')
$startup = [Environment]::GetFolderPath('Startup')

# Запуск баров: на рабочем столе и в автозагрузке.
# Убираем ярлыки и автозапуск под прежним названием.
Remove-Item (Join-Path $desktop 'Serpantinum.lnk'), (Join-Path $startup 'Serpantinum.lnk') -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Serpantinum' -ErrorAction SilentlyContinue

New-Link (Join-Path $desktop 'Winland.lnk') $exe $null 'Запустить Winland'
New-Link (Join-Path $startup 'Winland.lnk') $exe $null 'Winland при входе в Windows'

# Аварийный возврат системной панели задач.
$ps = (Get-Command powershell.exe).Source
$restore = Join-Path $PSScriptRoot 'restore-taskbar.ps1'
New-Link (Join-Path $desktop 'Вернуть панель задач.lnk') $ps "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$restore`"" 'Вернуть обычную панель задач Windows'

Write-Host ''
Write-Host 'Готово: ярлыки "Winland" и "Вернуть панель задач" на рабочем столе, автозапуск включён.' -ForegroundColor Green
