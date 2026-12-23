# Puts deliberate mistakes, one at a time, into a copy of the source that the GPU's kernels are compiled from. The CPU's reference
# stays right, so the comparison must fail for each. The real files are not touched; the copy lies in tools/mutant.
# Needs TMDS_ROM. About 20 s each. Usage: mistakes.ps1 [first] [last]
param([int]$First = 1, [int]$Last = 99)
. "$PSScriptRoot\env.ps1" 2>$null
$repo = (Resolve-Path "$PSScriptRoot\..\..").Path.Replace("\", "/")
$here = $PSScriptRoot.Replace("\", "/")
$copy = "$tools\mutant"
$sim = "$copy\same\tmds-sim-gpu"
New-Item -ItemType Directory -Force $copy | Out-Null
foreach ($d in "src", "same") { if (Test-Path "$copy\$d") { Remove-Item -Recurse -Force "$copy\$d" } }
Copy-Item -Recurse "$PSScriptRoot\src", "$PSScriptRoot\same", "$PSScriptRoot\Cargo.toml", "$PSScriptRoot\Cargo.lock", "$PSScriptRoot\rust-toolchain.toml" $copy
foreach ($f in Get-ChildItem $copy -Recurse -Filter Cargo.toml | Where-Object FullName -NotMatch "\\target\\") {
    $t = [IO.File]::ReadAllText($f.FullName)
    if ($f.DirectoryName -eq $sim) { $t = $t.Replace("../../../../crates/tmds-sim/src/lib.rs", "src/lib.rs") }
    [IO.File]::WriteAllText($f.FullName, $t.Replace(", `"python`"", "").Replace("../../../../crates", "$repo/crates").Replace('"tools/', "`"$here/tools/"))
}

# File, the right text (its first place counts), the mistake.
$mistakes = @(
    @("math.rs", "(a as i64 * b as i64 + 0x800) >> 12", "(a as i64 * b as i64 + 0x7FF) >> 12", "a product's half rounded down"),
    @("math.rs", "0 => -1,", "0 => 0,", "x / 0"),
    @("math.rs", "wrapping_add(1 << 44) >> 45", "wrapping_add(0) >> 45", "a unit vector cut instead of rounded"),
    @("rays.rs", "facing <= 16", "facing < 16", "a triangle seen from its edge, limit off by one"),
    @("rays.rs", "d < least", "d <= least", "of two triangles at the same distance the last instead of the first"),
    @("rays.rs", "near.shapes().iter().rev()", "near.shapes().iter()", "shapes tested from the first to the last"),
    @("near.rs", "c - 1 } else { c };", "c } else { c };", "a piece one cell back is not near"),
    @("physics.rs", "clamp(-0xFFF, ONE)", "clamp(-ONE, ONE)", "full right as strong as full left"),
    @("physics.rs", "if car.steps_in_air > 8 {`n        let mut back", "if car.steps_in_air > 9 {`n        let mut back", "a corner hit in the air, one step late"),
    @("physics.rs", "mul(mul(normal[1].wrapping_add(ONE), strength), normal[1])", "mul(normal[1], strength)", "the bounce's height like the other two"),
    @("race.rs", "race.clock & !0x1F", "race.clock", "the finish time in full"),
    @("race.rs", "t.inside = crossed;", "t.inside = false;", "a line remembers nothing")
)
$source = "$repo/crates/tmds-sim/src"
$env:CARGO_TARGET_DIR = "$copy\target"
$missed = 0
for ($i = $First; $i -le [Math]::Min($Last, $mistakes.Count); $i++) {
    $file, $right, $wrong, $name = $mistakes[$i - 1]
    if (Test-Path "$sim\src") { Remove-Item -Recurse -Force "$sim\src" }
    Copy-Item -Recurse $source "$sim\src"
    $t = [IO.File]::ReadAllText("$sim\src\$file").Replace("`r`n", "`n")
    $at = $t.IndexOf($right)
    if ($at -lt 0) { throw "${i}: not found in ${file}: $right" }
    [IO.File]::WriteAllText("$sim\src\$file", $t.Substring(0, $at) + $wrong + $t.Substring($at + $right.Length))
    Push-Location $copy
    & "$tools\cuda-rust\cuda-oxide\target\release\cargo-oxide.exe" build --arch sm_120a *> "$copy\build.log"
    $built = $LASTEXITCODE
    Pop-Location
    if ($built -ne 0) { throw "${i} does not build, see $copy\build.log" }
    $caught = $null
    foreach ($test in "arithmetic --rounds 2", "rays --rounds 1", "single --rounds 1", "moments --rounds 1", "drives --steps 2500 --cars 16") {
        $out = & "$copy\target\release\gpu-sim.exe" $test.Split(" ")
        if ($LASTEXITCODE -ne 0) {
            $caught = $test.Split(" ")[0]
            $shown = ($out | Select-String "DIFFERENT|differ" | Select-Object -First 1).Line.Trim()
            break
        }
    }
    if ($caught) { "$i. ${name}: caught by $caught`n   $($shown.Substring(0, [Math]::Min(200, $shown.Length)))" }
    else { $missed++; "$i. ${name}: NOT CAUGHT" }
}
"$missed not caught"
exit $missed
