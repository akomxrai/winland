@echo off
chcp 65001 >nul
rem Копирует рабочий проект в чистую папку для GitHub (без node_modules, target, dist, установщиков и логов).
rem Запуск: двойной щелчок. Другая папка: sync-github.bat D:\path\to\repo
setlocal
set "SRC=%~dp0.."
set "DEST=%~1"
if "%DEST%"=="" set "DEST=E:\Projects\WinLand-github"
if not exist "%DEST%\.git" (
  echo В папке %DEST% нет репозитория git.
  pause
  exit /b 1
)
robocopy "%SRC%" "%DEST%" /MIR /XD .git node_modules target dist logs .vscode gen /XF *.exe *.log cleanup.bat /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 (
  echo Ошибка копирования.
  pause
  exit /b 1
)
rem Файл автосборки релизов лежит в скрытой папке .github
if not exist "%DEST%\.github\workflows" mkdir "%DEST%\.github\workflows"
copy /y "%~dp0release.yml.template" "%DEST%\.github\workflows\release.yml" >nul
echo Готово. Теперь откройте %DEST% в GitHub Desktop: Commit, затем Push.
pause
