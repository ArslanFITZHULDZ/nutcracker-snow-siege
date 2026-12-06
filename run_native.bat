@echo off
setlocal EnableDelayedExpansion
rem Run a packaged Windows executable or compile the updated source on first launch.
pushd "%~dp0"
if errorlevel 1 (
  echo Could not open the game folder.
  pause
  exit /b 1
)

if exist "bin\game-windows-x86_64.exe" (
  echo Starting Nutcracker: Snow Siege...
  "bin\game-windows-x86_64.exe" %*
  set "GAME_EXIT=!errorlevel!"
  goto finish
)

where cargo >nul 2>nul
if errorlevel 1 (
  echo This source package does not contain a Windows executable.
  echo Install Rust from https://rustup.rs or get the Windows build from GitHub Actions.
  echo Then double-click START_WINDOWS.bat again.
  popd
  pause
  exit /b 1
)

echo Compiling the Windows game for the first time. This can take several minutes...
cargo build --locked --release
if errorlevel 1 (
  echo The Windows build failed. Read the compiler error above.
  popd
  pause
  exit /b 1
)
if not exist "target\release\game.exe" (
  echo Build finished but target\release\game.exe was not found.
  popd
  pause
  exit /b 1
)
if not exist bin mkdir bin
copy /y "target\release\game.exe" "bin\game-windows-x86_64.exe" >nul
if errorlevel 1 (
  echo Could not copy the Windows executable to bin.
  popd
  pause
  exit /b 1
)
echo Starting Nutcracker: Snow Siege...
"bin\game-windows-x86_64.exe" %*
set "GAME_EXIT=%errorlevel%"

:finish
popd
if not "%GAME_EXIT%"=="0" (
  echo Game closed with error %GAME_EXIT%.
  pause
)
exit /b %GAME_EXIT%
