@echo off
rem Dragon Ball Z: Super Saiya Densetsu - the original game, as the cartridge plays it.
rem The first time the game asks for your ROM.
cd /d "%~dp0"
"%~dp0ssd-recompiled.exe" --mode classic @HOOKS@
if errorlevel 1 pause
