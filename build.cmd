@echo off
setlocal
pushd "%~dp0"
cargo build --release --locked
if errorlevel 1 goto :fail
if not exist "bin" mkdir "bin"
copy /Y "%~dp0target\release\XiaomiChargingSwitcher.exe" "%~dp0bin\XiaomiChargingSwitcher.exe"
if errorlevel 1 goto :fail
popd
exit /b 0
:fail
popd
exit /b 1
