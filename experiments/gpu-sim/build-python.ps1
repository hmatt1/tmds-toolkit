# Builds `tmds_py._cuda`, the module for `backend="cuda"`, and puts it beside the Python files of the package. After build.ps1, whose
# gpu_sim.ptx it holds. -Python: the interpreter whose installed tmds_py gets it; without it the files of this repository.
param([string]$Python = "")
. "$PSScriptRoot\env.ps1" 2>$null
cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml" -p tmds-py-cuda
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$to = Resolve-Path "$PSScriptRoot\..\..\crates\tmds-py\python\tmds_py"
if ($Python) { $to = & $Python -c "import pathlib, tmds_py; print(pathlib.Path(tmds_py.__file__).parent)" }
Copy-Item "$PSScriptRoot\target\release\_cuda.dll" "$to\_cuda.pyd"
Write-Host "backend=`"cuda`" is ready in $to"
