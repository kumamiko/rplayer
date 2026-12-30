@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>&1 || (echo Rust and Cargo are required to build from source. & exit /b 1)
set "CARGO_TARGET_DIR=%CD%\target"
cargo build --locked --release || exit /b 1
echo Built "%CARGO_TARGET_DIR%\release\rplayer.exe"
endlocal
