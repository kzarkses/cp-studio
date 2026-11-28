@echo off
REM eelcheck.exe et eelrun.exe -- le VRAI compilateur EEL2 (WDL de Cockos),
REM pour juger nos JSFX hors de REAPER (repris de l'ancien depot, 2026-11-29).
REM   eelcheck : un JSFX compile-t-il (toutes ses sections, @gfx compris) ?
REM   eelrun   : un JSFX joue sur un scenario (notes, curseurs, fichiers).
REM La construction se fait HORS du depot (%TEMP%\cp_eel_real) : cl.exe est
REM un outil tiers, jamais lance avec le depot comme dossier courant.
setlocal
if not defined WDL_DIR (
  if exist "%USERPROFILE%\dev\WDL\WDL\eel2\ns-eel.h" (
    set "WDL_DIR=%USERPROFILE%\dev\WDL"
  ) else (
    set "WDL_DIR=%~dp0..\..\..\WDL"
  )
)
set "E=%WDL_DIR%\WDL\eel2"
if not exist "%E%\ns-eel.h" (
  echo   WDL introuvable : %WDL_DIR%
  echo   git clone --depth 1 https://github.com/justinfrankel/WDL.git "%USERPROFILE%\dev\WDL"
  exit /b 3
)
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VCVARS="
if exist "%VSWHERE%" (
  for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * ^
      -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 ^
      -property installationPath`) do set "VCVARS=%%i\VC\Auxiliary\Build\vcvars64.bat"
)
if not defined VCVARS set "VCVARS=%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
if not exist "%VCVARS%" (
  echo   Visual Studio introuvable.
  exit /b 5
)
call "%VCVARS%" >nul 2>&1
set "SRC=%~dp0"
set "OUT=%TEMP%\cp_eel_real"
if not exist "%OUT%" mkdir "%OUT%"
cd /d "%OUT%"
cl /nologo /O2 /MT /EHsc /DNSEEL_LOOPFUNC_SUPPORT_MAXLEN=0 /I"%E%" /I"%WDL_DIR%\WDL" /I"%SRC%." ^
   /Tp "%SRC%eelcheck.c" "%E%\nseel-caltab.c" "%E%\nseel-cfunc.c" "%E%\nseel-compiler.c" ^
   "%E%\nseel-eval.c" "%E%\nseel-lextab.c" "%E%\nseel-ram.c" "%E%\nseel-yylex.c" ^
   "%E%\asm-nseel-x64.obj" /link /out:eelcheck.exe >build.log 2>&1
if errorlevel 1 (
  type build.log
  exit /b 1
)
cl /nologo /O2 /MT /EHsc /DNSEEL_LOOPFUNC_SUPPORT_MAXLEN=0 /I"%E%" /I"%WDL_DIR%\WDL" /I"%SRC%." ^
   /Tp "%SRC%eelrun.cpp" "%E%\nseel-caltab.c" "%E%\nseel-cfunc.c" "%E%\nseel-compiler.c" ^
   "%E%\nseel-eval.c" "%E%\nseel-lextab.c" "%E%\nseel-ram.c" "%E%\nseel-yylex.c" ^
   "%E%\asm-nseel-x64.obj" /link /out:eelrun.exe >build2.log 2>&1
if errorlevel 1 (
  type build2.log
  exit /b 1
)
echo   construit : %OUT%\eelcheck.exe, eelrun.exe
exit /b 0
