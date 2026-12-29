@echo off
chcp 65001 > nul
setlocal
cd /d "%~dp0"

where npm > nul 2>&1
if errorlevel 1 (
    echo Node.js（npm）が見つかりません。scripts\setup.ps1 で必要なツールを入れてください
    set "CODE=1"
    goto finish
)
where cargo > nul 2>&1
if errorlevel 1 (
    echo Rust（cargo）が見つかりません。scripts\setup.ps1 で必要なツールを入れてください
    set "CODE=1"
    goto finish
)

echo 依存パッケージを取得しています...
call npm ci
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" goto failed

echo アプリとインストーラーを作っています（数分かかることがあります）...
call npm run tauri build -- --config src-tauri/tauri.local-build.json
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" goto failed

echo.
echo ビルドしました
echo   アプリ:         %CD%\target\release\shikiban.exe
for /f "delims=" %%F in ('dir /b /o-d "target\release\bundle\nsis\*-setup.exe"') do (
    set "SETUP=%CD%\target\release\bundle\nsis\%%F"
    goto found
)
:found
echo   インストーラー: %SETUP%
if /i not "%~1"=="--no-pause" explorer /select,"%SETUP%"
goto finish

:failed
echo.
echo ビルドに失敗しました。target\release\shikiban.exe を起動中なら、閉じてからやり直してください

:finish
if /i not "%~1"=="--no-pause" pause
exit /b %CODE%
