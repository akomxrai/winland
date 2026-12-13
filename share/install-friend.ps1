# Установка Winland (экспериментальный проект: Windows 10/11 в духе Linux): копирует файлы, создаёт ярлыки и автозапуск. Сборка не нужна.
#   ПКМ -> "Выполнить с помощью PowerShell" или:
#   powershell -ExecutionPolicy Bypass -File .\install-friend.ps1
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
$dst = Join-Path $env:LOCALAPPDATA 'Winland'
New-Item -ItemType Directory -Force -Path $dst | Out-Null

# Если бары уже запущены, закрываем перед заменой файлов.
Get-Process winland, tauri-app -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
Copy-Item (Join-Path $src 'winland.exe') $dst -Force
Copy-Item (Join-Path $src 'restore-taskbar.ps1') $dst -Force

$exe = Join-Path $dst 'winland.exe'
$restore = Join-Path $dst 'restore-taskbar.ps1'
$ps = (Get-Command powershell.exe).Source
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
# Ярлыки и автозапуск прежней версии (до переименования).
Remove-Item (Join-Path $desktop 'Serpantinum.lnk'), (Join-Path $startup 'Serpantinum.lnk') -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Serpantinum' -ErrorAction SilentlyContinue

New-Link (Join-Path $desktop 'Winland.lnk') $exe $null 'Запустить Winland'
New-Link (Join-Path $startup 'Winland.lnk') $exe $null 'Winland при входе в Windows'
New-Link (Join-Path $desktop 'Вернуть панель задач.lnk') $ps "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$restore`"" 'Вернуть обычную панель задач Windows'

Write-Host 'Готово. Запустите ярлык "Winland" на рабочем столе.' -ForegroundColor Green
Write-Host 'Если панель задач Windows пропала после аварии - ярлык "Вернуть панель задач".'
