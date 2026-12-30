@echo off
setlocal
if "%~2"=="" (
    echo Usage: build.cmd DLSS_SDK OUTPUT_DIRECTORY
    exit /b 1
)
if not defined VULKAN_SDK exit /b 1
set "libdir=%~f1\lib\Windows_x86_64"
if not exist "%~f2" mkdir "%~f2" || exit /b 1
cl /nologo /std:c++17 /O2 /MT /LD /EHsc /I"%~f1\include" /I"%VULKAN_SDK%\Include" ^
    "%~dp0dlaa.cpp" /Fo"%~f2\dlaa.obj" /Fe"%~f2\genos_dlaa.dll" ^
    /link "%libdir%\x64\nvsdk_ngx_s.lib" "%VULKAN_SDK%\Lib\vulkan-1.lib" ^
    advapi32.lib shell32.lib user32.lib ole32.lib version.lib wintrust.lib crypt32.lib ^
    /EXPORT:genos_dlaa_create /EXPORT:genos_dlaa_eval /EXPORT:genos_dlaa_destroy
if errorlevel 1 exit /b 1
copy /y "%libdir%\rel\nvngx_dlss.dll" "%~f2\" || exit /b 1
copy /y "%~f1\LICENSE.txt" "%~f2\NVIDIA-RTX-SDKs-LICENSE.txt" || exit /b 1
