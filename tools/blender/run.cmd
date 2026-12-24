@echo off
rem Run one of the Logistically Blender scripts headless (Windows).
rem
rem   tools\blender\run.cmd generate [--force] [key ...]
rem   tools\blender\run.cmd export assets\blender\<key>.blend
rem   tools\blender\run.cmd export_all [--force] [--check]
rem
rem Finds Blender through %BLENDER%, then Program Files, then PATH.
setlocal enabledelayedexpansion

if "%~1"=="" (
    echo usage: %~nx0 ^<generate^|export^|export_all^> [args...] 1>&2
    exit /b 2
)
set "SCRIPT=%~dp0%~1.py"
shift
if not exist "%SCRIPT%" (
    echo run.cmd: no such script: %SCRIPT% 1>&2
    exit /b 2
)

set "ARGS="
:collect
if "%~1"=="" goto found_args
set "ARGS=!ARGS! %1"
shift
goto collect
:found_args

set "BL=%BLENDER%"
if not defined BL (
    for /d %%D in ("%ProgramFiles%\Blender Foundation\Blender*") do (
        if exist "%%D\blender.exe" set "BL=%%D\blender.exe"
    )
)
if not defined BL (
    for %%B in (blender.exe) do set "BL=%%~$PATH:B"
)
if not defined BL (
    echo run.cmd: Blender not found. Set BLENDER to the path of blender.exe. 1>&2
    exit /b 1
)

"%BL%" --background --factory-startup --python-exit-code 1 --python "%SCRIPT%" -- %ARGS%
exit /b %ERRORLEVEL%
