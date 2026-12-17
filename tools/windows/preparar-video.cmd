@echo off
setlocal DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
if not exist ".video\Scripts\python.exe" (
    py -3 -m venv .video || goto :error
)
".video\Scripts\python.exe" -m pip install --only-binary=:all: -r requirements-video.txt || goto :error
".video\Scripts\python.exe" -c "from playwright.sync_api import sync_playwright; from PIL import Image" || goto :error
echo listo. abre youtube.cmd y luego iniciar-alba.cmd.
pause
popd
exit /b 0
:error
echo revisa tu conexion y la instalacion de python 3.12 de 64 bits con el lanzador py.
pause
popd
exit /b 1
