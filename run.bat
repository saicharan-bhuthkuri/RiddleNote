@echo off
setlocal
cd /d "%~dp0"
title RiddleNote Runner

set "REPO=saicharan-bhuthkuri/RiddleNote"
set "ACTION=%~1"
if not "%ACTION%"=="" goto :dispatch

:menu
cls
echo ============================================
echo   RiddleNote - Windows Runner
echo ============================================
echo.
echo   --- Local ---
echo   [1] Run frontend tests ^& typecheck (bun test + check)
echo   [2] Run desktop app (dev mode)
echo   [3] Build Windows installers (.msi / .exe)
echo   [4] Build Android arm64 APK
echo   [10] Install dependencies (bun install)
echo.
echo   --- GitHub Actions ^& Releases ---
echo   [5] Trigger Nightly Release workflow (nightly.yml)
echo   [6] Trigger Release workflow (release.yml)
echo   [7] Bump version ^& push v* release tag
echo   [8] View recent GitHub Actions runs
echo   [9] List GitHub Releases
echo.
echo   [0] Exit
echo.
set "CHOICE="
set /p "CHOICE=Select an option [0-10]: "

if "%CHOICE%"=="1" set "ACTION=test" & goto :dispatch
if "%CHOICE%"=="2" set "ACTION=dev" & goto :dispatch
if "%CHOICE%"=="3" set "ACTION=build" & goto :dispatch
if "%CHOICE%"=="4" set "ACTION=android" & goto :dispatch
if "%CHOICE%"=="5" set "ACTION=nightly" & goto :dispatch
if "%CHOICE%"=="6" set "ACTION=release" & goto :dispatch
if "%CHOICE%"=="7" set "ACTION=tag" & goto :dispatch
if "%CHOICE%"=="8" set "ACTION=runs" & goto :dispatch
if "%CHOICE%"=="9" set "ACTION=releases" & goto :dispatch
if "%CHOICE%"=="10" set "ACTION=install" & goto :dispatch
if "%CHOICE%"=="0" exit /b 0
echo Invalid choice.
pause
goto :menu

:dispatch
if /i "%ACTION%"=="test" goto :do_test
if /i "%ACTION%"=="check" goto :do_test
if /i "%ACTION%"=="dev" goto :do_dev
if /i "%ACTION%"=="build" goto :do_build
if /i "%ACTION%"=="android" goto :do_android
if /i "%ACTION%"=="nightly" goto :do_nightly
if /i "%ACTION%"=="release" goto :do_release
if /i "%ACTION%"=="tag" goto :do_tag
if /i "%ACTION%"=="runs" goto :do_runs
if /i "%ACTION%"=="releases" goto :do_releases
if /i "%ACTION%"=="install" goto :do_install
echo Unknown command: %ACTION%
echo Usage: run.bat [test^|dev^|build^|android^|nightly^|release^|tag^|runs^|releases^|install]
goto :done_err

:require_bun
where bun >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Bun is not installed or not in PATH.
    echo Install from: https://bun.sh/
    exit /b 1
)
exit /b 0

:require_rust
where cargo >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Rust ^(cargo/rustc^) is not installed or not in PATH.
    echo Install with: winget install Rustlang.Rustup
    echo Then restart your terminal and re-run this script.
    exit /b 1
)
exit /b 0

:require_gh
where gh >nul 2>nul
if errorlevel 1 (
    echo [ERROR] GitHub CLI ^(gh^) is not installed or not in PATH.
    echo Install with: winget install GitHub.cli
    exit /b 1
)
exit /b 0

:do_install
call :require_bun || goto :done_err
echo Running bun install...
bun install
if errorlevel 1 goto :done_err
goto :done_ok

:do_test
call :require_bun || goto :done_err
echo.
echo === Running bun test ===
bun test
if errorlevel 1 goto :done_err
echo.
echo === Running bun run check ===
bun run check
if errorlevel 1 goto :done_err
goto :done_ok

:do_dev
call :require_bun || goto :done_err
call :require_rust || goto :done_err
echo Starting RiddleNote in dev mode...
bun run tauri dev
if errorlevel 1 goto :done_err
goto :done_ok

:do_build
call :require_bun || goto :done_err
call :require_rust || goto :done_err
echo Building Windows installers...
bun run tauri build
if errorlevel 1 goto :done_err
echo.
echo Output: src-tauri\target\release\bundle\
goto :done_ok

:do_android
call :require_bun || goto :done_err
call :require_rust || goto :done_err
if "%ANDROID_HOME%"=="" (
    if "%ANDROID_SDK_ROOT%"=="" (
        echo [ERROR] ANDROID_HOME / ANDROID_SDK_ROOT is not set.
        echo Install Android Studio SDK + NDK and configure ANDROID_HOME and NDK_HOME.
        goto :done_err
    )
)
echo Building Android arm64 APK...
bun run tauri android build --apk --target aarch64
if errorlevel 1 goto :done_err
echo.
echo Output: src-tauri\gen\android\app\build\outputs\apk\
goto :done_ok

:do_nightly
call :require_gh || goto :done_err
set "NOTE="
set /p "NOTE=Optional release note (press Enter to skip): "
if "%NOTE%"=="" (
    gh workflow run nightly.yml -R %REPO%
) else (
    gh workflow run nightly.yml -R %REPO% -f note="%NOTE%"
)
if errorlevel 1 goto :done_err
echo.
echo Nightly workflow triggered. Recent runs:
gh run list --workflow=nightly.yml -R %REPO% --limit 5
set "WATCH="
set /p "WATCH=Watch latest run logs now? [y/N]: "
if /i "%WATCH%"=="y" gh run watch -R %REPO%
goto :done_ok

:do_release
call :require_gh || goto :done_err
echo Triggering release.yml workflow on %REPO%...
gh workflow run release.yml -R %REPO%
if errorlevel 1 goto :done_err
echo.
echo Release workflow triggered. Recent runs:
gh run list --workflow=release.yml -R %REPO% --limit 5
set "WATCH="
set /p "WATCH=Watch latest run logs now? [y/N]: "
if /i "%WATCH%"=="y" gh run watch -R %REPO%
goto :done_ok

:do_tag
call :require_bun || goto :done_err
where git >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Git is not installed or not in PATH.
    goto :done_err
)
set "VER="
set /p "VER=Enter release version (e.g. 0.1.2-alpha): "
if "%VER%"=="" (
    echo [ERROR] Version cannot be empty.
    goto :done_err
)
if /i "%VER:~0,1%"=="v" set "VER=%VER:~1%"
echo.
echo This will bump version to %VER%, commit package.json/tauri.conf.json/Cargo.toml,
echo create tag v%VER%, and push both to origin (triggering release.yml).
set "CONFIRM="
set /p "CONFIRM=Continue? [y/N]: "
if /i not "%CONFIRM%"=="y" (
    echo Cancelled.
    goto :done_ok
)
bun run release %VER%
if errorlevel 1 goto :done_err
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml
git commit -m "chore(release): v%VER%"
if errorlevel 1 goto :done_err
git tag "v%VER%"
if errorlevel 1 goto :done_err
git push origin main --tags
if errorlevel 1 goto :done_err
echo.
echo Tag v%VER% pushed. GitHub Actions release.yml will build draft release assets.
goto :done_ok

:do_runs
call :require_gh || goto :done_err
echo.
echo === Recent GitHub Actions Runs (%REPO%) ===
gh run list -R %REPO% --limit 15
echo.
set "WATCH="
set /p "WATCH=Watch an in-progress run? [y/N]: "
if /i "%WATCH%"=="y" gh run watch -R %REPO%
goto :done_ok

:do_releases
call :require_gh || goto :done_err
echo.
echo === GitHub Releases (%REPO%) ===
gh release list -R %REPO% --limit 15
echo.
set "RTAG="
set /p "RTAG=Enter a release tag to inspect (or press Enter to skip): "
if not "%RTAG%"=="" (
    gh release view "%RTAG%" -R %REPO%
)
goto :done_ok

:done_ok
echo.
echo [OK] Done.
if "%~1"=="" pause
exit /b 0

:done_err
echo.
echo [FAILED] Command exited with an error.
if "%~1"=="" pause
exit /b 1
