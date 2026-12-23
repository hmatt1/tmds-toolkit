# Builds the host program with the kernels in it: target/release/gpu-sim.exe.
. "$PSScriptRoot\env.ps1" 2>$null
$oxide = "$tools\cuda-rust\cuda-oxide"
if (-not (Test-Path "$oxide\target\release\cargo-oxide.exe")) {
    Push-Location $oxide
    cargo build --release --locked -p cargo-oxide
    & "$oxide\target\release\cargo-oxide.exe" setup
    Pop-Location
    if ($LASTEXITCODE -ne 0) { throw "cannot build cuda-oxide" }
}
Push-Location $PSScriptRoot
& "$oxide\target\release\cargo-oxide.exe" build --arch sm_120a @args
$code = $LASTEXITCODE
Pop-Location
exit $code
