# The whole check of the toolkit: tools\check.ps1 quick, or full (docs/development.md, "Checks").
param([Parameter(Mandatory)][ValidateSet('quick', 'full')][string]$Level)
python (Join-Path $PSScriptRoot 'check.py') $Level
exit $LASTEXITCODE
