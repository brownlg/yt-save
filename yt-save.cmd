@echo off
setlocal
set "version=v0.3.6"
set "dir=%~dp0dist\%version%"
set "name=yt-save-windows-x64.exe"
set "base=https://github.com/brownlg/yt-save/releases/download/%version%"
if not exist "%dir%" mkdir "%dir%" || exit /b 1
if not exist "%dir%\%name%" goto fetch
if exist "%dir%\%name%.sha256" goto verify
:fetch
echo Getting yt-save %version% from GitHub...
for %%F in ("%name%" "%name%.sha256") do (
    curl.exe -fsSL --proto "=https" --proto-redir "=https" --retry 2 --connect-timeout 15 "%base%/%%~F" -o "%dir%\%%~F.part" || goto failed
    move /y "%dir%\%%~F.part" "%dir%\%%~F" >nul || goto failed
)
:verify
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $file=[IO.Path]::Combine($env:dir,$env:name); $expected=[IO.File]::ReadAllText($file+'.sha256').Split(' ')[0]; $sha=[Security.Cryptography.SHA256]::Create(); $actual=[BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($file))).Replace('-',''); if ($actual -ne $expected) {exit 1}"
if errorlevel 1 (
    echo Checksum failed. Get a fresh copy from GitHub Releases. 1>&2
    exit /b 1
)
"%dir%\%name%" %*
exit /b %errorlevel%
:failed
echo Download failed. Check your connection or visit https://github.com/brownlg/yt-save/releases 1>&2
exit /b 1
