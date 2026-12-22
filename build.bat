@echo off
rem Chiply bauen - braucht Rust (https://rustup.rs)
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust ist nicht installiert. Bitte zuerst https://rustup.rs installieren.
  pause
  exit /b 1
)
cd /d "%~dp0"
cargo build --release
if errorlevel 1 (
  echo Build fehlgeschlagen - Meldungen oben pruefen.
  pause
  exit /b 1
)
copy /Y target\release\drehcam.exe Chiply.exe >nul
echo.
echo Fertig: Chiply.exe
pause
