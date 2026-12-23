# Builds python/'s DLL. After build.ps1, whose gpu_sim.ptx it loads.
. "$PSScriptRoot\env.ps1" 2>$null
cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml" -p gpu-sim-python
exit $LASTEXITCODE
