@echo off
rem Builds the game for Windows and puts the exe into bin\ (needs Rust: https://rustup.rs)
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust (cargo) not found. Install it from https://rustup.rs
  pause
  exit /b 1
)
cargo build --locked --release
if errorlevel 1 (
  pause
  exit /b 1
)
if not exist bin mkdir bin
copy /y "target\release\game.exe" "bin\game-windows-x86_64.exe" >nul
echo Done: bin\game-windows-x86_64.exe
pause
