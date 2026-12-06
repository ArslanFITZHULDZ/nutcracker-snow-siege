@echo off
rem Builds the web version into dist\web and prints its size. Add "serve" to open it in the browser.
cd /d "%~dp0"
if /i "%1"=="serve" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build_web.ps1" -Serve
) else (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build_web.ps1"
)
set ERR=%errorlevel%
pause
exit /b %ERR%
