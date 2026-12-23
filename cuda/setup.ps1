# Fetches everything the experiment needs into tools/ (git-ignored): nothing is installed, no environment variable is kept.
# The versions and checksums are those of cuda-oxide's own Windows CI (.github/workflows/windows.yml in NVIDIA/cuda-rust).
# Safe to run again: what is there already is skipped. About 5 GB when done.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$tools = Join-Path $PSScriptRoot "tools"
$down = Join-Path $tools "download"
New-Item -ItemType Directory -Force $tools, $down | Out-Null
$sysTar = Join-Path $env:SystemRoot "System32\tar.exe"

function Get-Checked([string]$Url, [string]$Sha256, [string]$To) {
    if ((Test-Path $To) -and (Get-FileHash $To -Algorithm SHA256).Hash -eq $Sha256) { return }
    Write-Host "download $Url"
    curl.exe -fsSL --retry 3 --retry-all-errors -o $To $Url
    if ($LASTEXITCODE -ne 0) { throw "download failed: $Url" }
    $is = (Get-FileHash $To -Algorithm SHA256).Hash
    if ($is -ne $Sha256) { throw "$Url has the checksum $is, not $Sha256" }
}

# 1. cuda-oxide itself, at the commit the experiment was made with.
$commit = "42786cc8aaf83bbaa2dafc9eedb1a82eb366f88e"
$rust = Join-Path $tools "cuda-rust"
if (-not (Test-Path "$rust\.git")) {
    git init -q $rust
    git -C $rust remote add origin https://github.com/NVIDIA/cuda-rust
    git -C $rust -c core.longpaths=true fetch -q --depth 1 origin $commit
    git -C $rust -c core.longpaths=true checkout -q FETCH_HEAD
    if ($LASTEXITCODE -ne 0) { throw "cannot get cuda-rust" }
}

# 2. libffi (the backend links it).
$ffi = Join-Path $tools "libffi"
if (-not (Test-Path "$ffi\bin\libffi-8.dll")) {
    $zip = "$down\libffi.zip"
    Get-Checked "https://github.com/libffi/libffi/releases/download/v3.8.2/libffi-3.8.2-x86-64bit-msvc-binaries.zip" `
        "1c1e4f611ea669209d40572188a46f08b176b0197f131f8e1461b85246b92016" $zip
    New-Item -ItemType Directory -Force "$ffi\lib", "$ffi\bin", "$ffi\all" | Out-Null
    Expand-Archive $zip "$ffi\all" -Force
    Copy-Item "$ffi\all\libffi-8.lib" "$ffi\lib\libffi-8.lib"
    Copy-Item "$ffi\all\libffi-8.lib" "$ffi\lib\ffi.lib"
    Copy-Item "$ffi\all\libffi-8.dll" "$ffi\bin\libffi-8.dll"
}

# 3. The parts of the CUDA 13.3.1 toolkit that are needed, next to and apart from an installed one.
$cuda = Join-Path $tools "cuda"
New-Item -ItemType Directory -Force $cuda | Out-Null
$base = "https://developer.download.nvidia.com/compute/cuda/redist"
$parts = @(
    @("cuda_crt/windows-x86_64/cuda_crt-windows-x86_64-13.3.73-archive.zip", "9227ec7c80db10b7cb0d4ee71ed62ec7ae36e67890216413ab6f9afa35d577f0"),
    @("cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-13.3.29-archive.zip", "1feb7dd266813ffe8dbc24e115183a5ac35a4795c8d34aca0df85ab616b64d9c"),
    @("cuda_nvcc/windows-x86_64/cuda_nvcc-windows-x86_64-13.3.73-archive.zip", "270214eaee58e49f8fca52a910a46afbfab227858e70897cba8afae10826280b"),
    @("libcurand/windows-x86_64/libcurand-windows-x86_64-10.4.3.29-archive.zip", "d3c518485188990666cf9ad848dab40cd0f686a6760344a52fc9eed24acc5b49"),
    @("libnvvm/windows-x86_64/libnvvm-windows-x86_64-13.3.73-archive.zip", "ca8f11d5173ac16a166be8fafefbf9676542a097de1fce61b3f17696dffc1f27"),
    @("libnvjitlink/windows-x86_64/libnvjitlink-windows-x86_64-13.3.33-archive.zip", "43bc22509507c138c86885191bb2709b5d23506ea6abdc8bc64d9960e2b63363")
)
foreach ($p in $parts) {
    $name = $p[0].Split("/")[0]
    if (Test-Path "$cuda\.$name") { continue }
    $zip = "$down\$name.zip"
    Get-Checked "$base/$($p[0])" $p[1] $zip
    $stage = "$down\stage-$name"
    New-Item -ItemType Directory -Force $stage | Out-Null
    & $sysTar -xf $zip -C $stage
    if ($LASTEXITCODE -ne 0) { throw "cannot unpack $name" }
    robocopy.exe (Get-ChildItem $stage -Directory)[0].FullName $cuda /E /NFL /NDL /NJH /NJS /NC /NS | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "cannot copy $name" }
    Set-Content "$cuda\.$name" $p[1]
}

# 4. LLVM 23.1.6: libclang for the driver's bindings, lld-link for the backend, llc.
$llvm = Join-Path $tools "llvm"
if (-not (Test-Path "$llvm\bin\llc.exe")) {
    $zstZip = "$down\zstd.zip"
    if (-not (Test-Path "$down\zstd")) {
        curl.exe -fsSL -o $zstZip "https://github.com/facebook/zstd/releases/download/v1.5.7/zstd-v1.5.7-win64.zip"
        if ($LASTEXITCODE -ne 0) { throw "cannot get zstd" }
        Expand-Archive $zstZip "$down\zstd" -Force
    }
    $zstd = (Get-ChildItem "$down\zstd" -Recurse -Filter zstd.exe)[0].FullName
    $zst = "$down\llvm.tar.zst"
    Get-Checked "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.6/clang%2Bllvm-23.1.6-x86_64-pc-windows-msvc.tar.zst" `
        "7623f582089983c1cb51030cf1996514b19464e5669099571b399e8543770155" $zst
    & $zstd -q -d -f --long=31 $zst -o "$down\llvm.tar"
    if ($LASTEXITCODE -ne 0) { throw "cannot unpack LLVM" }
    New-Item -ItemType Directory -Force $llvm | Out-Null
    & $sysTar -xf "$down\llvm.tar" -C $llvm --strip-components=1 "*/bin/llc.exe" "*/bin/opt.exe" "*/bin/lld-link.exe" "*/bin/clang.exe" "*/bin/libclang.dll" "*/lib/clang/*"
    if ($LASTEXITCODE -ne 0) { throw "cannot unpack LLVM's tar" }
    Remove-Item "$down\llvm.tar"
}

# 5. The Rust toolchain cuda-oxide pins, with the compiler's own parts, in a rustup home of its own. rustfmt is needed too: without
# it cuda-bindings' build script does not recognise its own output, and cuda-core fails with "expected u32, found i32".
$env:RUSTUP_HOME = Join-Path $tools "rustup"
if (-not (Test-Path "$env:RUSTUP_HOME\toolchains\1.99.1-x86_64-pc-windows-msvc\bin\rustfmt.exe")) {
    rustup toolchain install 1.99.1 --no-self-update --profile minimal -c rust-src,rustc-dev,llvm-tools,rustfmt
    if ($LASTEXITCODE -ne 0) { throw "cannot get the Rust toolchain" }
}
Write-Host "tools are ready; next: build.ps1"
