@echo off
setlocal
rem Project testing only. Start the installed DoRelay from the Start menu for real tasks.
set "ver="
for /f "tokens=3" %%V in ('findstr /b /c:"version = " "%~dp0Cargo.toml"') do set "ver=%%~V"
if not defined ver exit /b 1
set "dir=%~dp0dist\v%ver%"
set "profile=%~dp0test-out\dev-profile"
set "DORELAY_DB=%profile%\dorelay.sqlite3"
if not exist "%dir%\dorelay.exe" exit /b 2
if not exist "%dir%\dorelay-mcp.exe" exit /b 2
if /i "%~1"=="--paths" goto paths
if not exist "%profile%\." mkdir "%profile%"
if not exist "%profile%\." exit /b 3
if /i "%~1"=="--mcp" goto mcp
if /i "%~1"=="--quit" goto quit
if not "%~1"=="" exit /b 4
start "" "%dir%\dorelay.exe"
exit /b %errorlevel%
:mcp
"%dir%\dorelay-mcp.exe"
exit /b %errorlevel%
:quit
start "" /wait "%dir%\dorelay.exe" --quit
exit /b %errorlevel%
:paths
echo Development executable: "%dir%\dorelay.exe"
echo Development database: "%DORELAY_DB%"
exit /b 0
