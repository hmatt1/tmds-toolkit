# The long comparison: about 80 million whole states in 3 minutes. Needs TMDS_ROM and a build. Results also go to out/.
$exe = "$PSScriptRoot\target\release\gpu-sim.exe"
New-Item -ItemType Directory -Force "$PSScriptRoot\out" | Out-Null
$failed = 0
foreach ($run in @(
        "arithmetic --rounds 20 --seed 7",
        "rays --rounds 10 --seed 7",
        "single --rounds 10 --seed 7",
        "drives --steps 4000 --cars 64 --seed 5000",
        "drives --tables others --steps 4000 --cars 64 --seed 6000",
        "drives --tables testdrives --steps 4000 --cars 32 --seed 7000",
        "moments --rounds 20 --seed 8000",
        "moments --tables others --rounds 10 --seed 9000",
        "cases")) {
    $file = "$PSScriptRoot\out\" + ($run -replace "[ -]+", "-") + ".txt"
    $begin = Get-Date
    & $exe $run.Split(" ") > $file
    if ($LASTEXITCODE -ne 0) { $failed++ }
    "== $run (exit $LASTEXITCODE, $([int]((Get-Date) - $begin).TotalSeconds) s)"
    Get-Content $file
}
"$failed runs with a difference"
exit $failed
