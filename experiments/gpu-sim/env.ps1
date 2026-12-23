# The build's environment, for the PowerShell process that dot-sources this file. Nothing of it stays behind.
$ErrorActionPreference = "Stop"
$tools = Join-Path $PSScriptRoot "tools"

# The C++ tools of Visual Studio 2022.
if (-not $env:VCToolsInstallDir) {
    $vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
    cmd.exe /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | ForEach-Object {
        if ($_ -match "^([^=]+)=(.*)$") { Set-Item -LiteralPath "env:$($Matches[1])" -Value $Matches[2] }
    }
}

# Rust and cargo of our own, so that the compiler's backend and every download stay in tools/.
$env:RUSTUP_HOME = "$tools\rustup"
$env:RUSTUP_TOOLCHAIN = "1.99.1-x86_64-pc-windows-msvc"
$env:CARGO_HOME = "$tools\cargo"
New-Item -ItemType Directory -Force $env:CARGO_HOME | Out-Null

$env:CUDA_PATH = "$tools\cuda"
$env:CUDA_HOME = $env:CUDA_PATH
$env:CUDA_TOOLKIT_PATH = $env:CUDA_PATH
$env:LIBCLANG_PATH = "$tools\llvm\bin"
# Products and sums are rounded one after the other, as on the processor: else observations and rewards differ in their last bits.
$env:CUDA_OXIDE_NO_FMA = "1"
$env:CUDA_OXIDE_LLC = "$tools\llvm\bin\llc.exe"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = "$tools\llvm\bin\lld-link.exe"
$env:LIBFFI_LIB_DIR = "$tools\libffi\lib"
$env:LIBFFI_BIN_DIR = "$tools\libffi\bin"
$env:LIB = "$tools\libffi\lib;$tools\cuda\lib\x64;$env:LIB"
$env:INCLUDE = "$tools\cuda\include;$env:INCLUDE"
$sysroot = "$tools\rustup\toolchains\$env:RUSTUP_TOOLCHAIN"
$front = @("$tools\cuda\bin\x64", "$tools\cuda\bin", "$tools\cuda\nvvm\bin\x64", "$tools\cuda\nvvm\bin", "$tools\llvm\bin", "$tools\libffi\bin",
    "$sysroot\bin", "$tools\cuda-rust\cuda-oxide\target\release") | Where-Object { Test-Path $_ }
$env:PATH = ($front -join ";") + ";" + $env:PATH
# Other agents build here too.
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = "8" }
