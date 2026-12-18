#!/usr/bin/env bash
# Use only the pinned Linux release. No checkout, workspace binaries or shared PATH changes.
set -euo pipefail
umask 077
: "${GITHUB_OUTPUT:?Missing output file}" "${GITHUB_STEP_SUMMARY:?Missing summary file}"
result=incomplete
code=2
work=
finish() {
    trap - EXIT
    if [[ -n "$work" ]]; then rm -rf -- "$work" || code=2; fi
    if [[ "$code" == 2 ]]; then
        result=incomplete
        printf '%s\n' '## CloakSpec · Incomplete' '' 'No usable review. Check the step log.' >> "$GITHUB_STEP_SUMMARY" || :
    fi
    printf 'result=%s\nexit-code=%s\n' "$result" "$code" >> "$GITHUB_OUTPUT" || exit 2
    exit "$code"
}
trap finish EXIT
fail() { printf 'CloakSpec: %s\n' "$1" >&2; exit 2; }
for destination in "$GITHUB_OUTPUT" "$GITHUB_STEP_SUMMARY"; do
    [[ ! -e "$destination" || -f "$destination" ]] || fail 'Expected regular runner output files.'
done
case "${RUNNER_OS:-}/${RUNNER_ARCH:-}" in
    Linux/X64) arch=x86_64 ;;
    Linux/ARM64) arch=aarch64 ;;
    *) fail 'Use a Linux x86-64 or ARM64 runner.' ;;
esac

workspace=$(realpath -e -- "$GITHUB_WORKSPACE")
work=$(mktemp -d -- "$RUNNER_TEMP/cloakspec.XXXXXXXX")
cd "$work"
# Stage a bounded regular file under a fixed name. Reject links in any component.
stage() {
    local field=$1 path=$2 target=$3 full
    if [[ -z "$path" || "$path" == /* || "$path" == *[[:cntrl:]]* || "/$path/" == */../* ]]; then
        fail "Expected a relative path for $field."
    fi
    full=$(realpath -e -- "$workspace/$path" 2>/dev/null) || fail "Missing $field file."
    [[ "$full" == "$workspace/"* && "$full" == "$(realpath -ms -- "$workspace/$path")" && -f "$full" ]] ||
        fail "Expected a regular $field file inside the workspace without symbolic links."
    head -c 1048577 -- "$full" > "$target"
    [[ -s "$target" && $(wc -c < "$target") -le 1048576 ]] || fail "Expected a nonempty $field file up to 1 MiB."
}
stage suite "$REVIEW_SUITE" suite.yaml
stage baseline "$REVIEW_BASELINE" baseline.json
stage candidate "$REVIEW_CANDIDATE" candidate.json
args=(suite.yaml --before baseline.json --after candidate.json)
if [[ -n "${REVIEW_INTENT:-}" ]]; then
    stage intent "$REVIEW_INTENT" intent.yaml
    args+=(--intent intent.yaml)
fi

version=0.9.0-rc.4
name="cloakspec-$version-$arch-unknown-linux-gnu-bookworm"
url="https://github.com/123jsen/cloakspec/releases/download/v$version/$name.tar.gz"
curl -q --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --retry 2 --max-time 60 --max-filesize 33554432 -o archive.tar.gz "$url" ||
    fail 'Could not download the release from GitHub.'
tar -xOzf archive.tar.gz "$name/bin/cloakspec" > cloakspec || fail 'Could not read the release archive.'
chmod 700 cloakspec
[[ "$(./cloakspec --version)" == "cloakspec $version" ]] || fail 'Unexpected CLI version.'

# Keep incomplete output and diagnostics out of shared logs. The existing consumer
# checks the exit status, case totals, failure rows and final report marker.
status=0
CLOAKSPEC_BIN="$work/cloakspec" GITHUB_STEP_SUMMARY="$work/report" \
    sh "$GITHUB_ACTION_PATH/examples/ci/summary.sh" "${args[@]}" 2> diagnostics || status=$?
case "$status" in
    0) outcome=passed ;;
    1) outcome=regression ;;
    *) fail 'Review incomplete. Check the suite, fixture identities and intent locally with cloakspec review.' ;;
esac
[[ -s report ]] || fail 'Review did not produce a summary.'
cat report >> "$GITHUB_STEP_SUMMARY" || fail 'Could not write the review summary.'
printf 'CloakSpec %s. See the step summary for the reviewed cases.\n' "$outcome"
result=$outcome
code=$status
