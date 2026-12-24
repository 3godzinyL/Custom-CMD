@echo off
title CMDK
if not exist "%~dp0cmdk.exe" (
  echo Nie widze pliku cmdk.exe obok START.bat.
  echo Najpierw wypakuj caly ZIP: prawy przycisk myszy, Wyodrebnij wszystkie.
  pause
  exit /b 1
)
"%~dp0cmdk.exe" "%~dp0."
if errorlevel 1 pause
