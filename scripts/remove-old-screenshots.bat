@echo off
chcp 65001 >nul
rem Удаляет старые скриншоты (их заменил новый набор в docs\screenshots) и сам себя.
set "D=%~dp0..\docs\screenshots"
del /q "%D%\calendar.png" "%D%\desktop-collapsed.jpg" "%D%\desktop-dock.jpg" "%D%\launcher.png" "%D%\music.png" "%D%\weather.png" 2>nul
echo Старые скриншоты удалены.
pause
(goto) 2>nul & del "%~f0"
