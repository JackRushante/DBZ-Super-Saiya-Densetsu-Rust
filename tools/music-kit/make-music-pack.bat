@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0make-music-pack.ps1"
set RESULT=%ERRORLEVEL%
echo.
pause
exit /b %RESULT%
