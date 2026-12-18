#!/bin/sh
# Use only with reviewed synthetic inputs and a trusted, installed CLI.
# A local file can stand in for GITHUB_STEP_SUMMARY. No network posting.
set -eu
if [ -z "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "Set GITHUB_STEP_SUMMARY to a private summary file." >&2
    exit 2
fi
status=0
report=$("${CLOAKSPEC_BIN:-cloakspec}" review "$@" --markdown) || status=$?
# Validate the pinned report format before appending anything. A partial
# report or a contradictory exit code cannot be presented as a clean review.
if ! printf '%s\n' "$report" | awk -v code="$status" '
    NR == 1 { heading = $0 }
    NR == 3 && /^[1-9][0-9]* configured cases? evaluated · (0|[1-9][0-9]*) failed$/ {
        total = $1
        failed = $6 + 0
    }
    /^## CloakSpec/ { headings++ }
    /^    FAIL / { failures++ }
    /^    Cases by token type · access [0-9]+ · ID [0-9]+ · UserInfo [0-9]+$/ {
        tokens = $7 + $10 + $13
    }
    { complete = /^Scope includes .*Mapping hints require verification\.$/ }
    END {
        passed = code == 0 && heading == "## CloakSpec · Passed" && failed == 0
        review = code == 1 && heading == "## CloakSpec · Review required" && failed > 0
        exit !(headings == 1 && (passed || review) && total > 0 && tokens == total &&
               failed == failures + 0 && failed <= total && complete)
    }
'; then
    report='## CloakSpec · Incomplete

Check the job log. No usable review was produced.'
    status=2
fi
if ! printf '%s\n' "$report" >> "$GITHUB_STEP_SUMMARY"; then
    echo "CloakSpec could not write the job summary." >&2
    exit 2
fi
exit "$status"
