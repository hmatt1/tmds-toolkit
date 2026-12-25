#!/bin/sh
# The whole check of the toolkit: tools/check.sh quick, or full (docs/development.md, "Checks").
exec python3 "$(dirname "$0")/check.py" "$@"
