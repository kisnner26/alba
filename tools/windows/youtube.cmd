@echo off
setlocal DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
if not exist ".video\Scripts\python.exe" (
    echo falta preparar el entorno de video. consulta LEEME.txt.
    pause
    popd
    exit /b 1
)
".video\Scripts\python.exe" -B video.py
set "RESULT=%ERRORLEVEL%"
if not "%RESULT%"=="0" pause
popd
exit /b %RESULT%
