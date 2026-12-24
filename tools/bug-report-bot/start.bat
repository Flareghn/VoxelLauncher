@echo off
cd /d "%~dp0"
if exist ".venv\Scripts\python.exe" (
  ".venv\Scripts\python.exe" bot.py
  pause
  exit /b
)
where py >nul 2>nul && (
  set "PY=py -3"
) || (
  set "PY=python"
)
%PY% -m venv .venv
".venv\Scripts\python.exe" -m pip install -r requirements.txt
".venv\Scripts\python.exe" bot.py
pause
