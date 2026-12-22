#!/usr/bin/env bash
# Emit a bounded set of GitHub Actions `::error ::` annotations from a failed test or smoke log.
#
# Anonymous viewers cannot expand full step logs on public runs ("Sign in for the full log view"),
# whereas step annotations render on the run summary page for everyone. GitHub displays at most
# 10 annotations per step, so emit the highest-signal lines first (failed tests, panics, compile
# errors) and never exceed 9 lines. Always exits 0; the caller preserves the failing exit code.
set -u

log="${1:-}"
if [ -z "$log" ] || [ ! -f "$log" ]; then
  echo "::error ::test step failed without producing log file ${log:-<empty>}"
  exit 0
fi

mapfile -t lines < <(
  {
    grep -E '^test .* FAILED$' "$log" || true
    awk '/panicked at / { print; if (getline nxt > 0 && nxt !~ /^ *(left|right):/) print nxt }' "$log" || true
    grep -E '^(error(\[[A-Z0-9]+\])?:|FAIL  )' "$log" || true
    awk '/^FAIL  / { if (getline nxt > 0) print nxt }' "$log" || true
    grep -E '^ +(left|right):' "$log" || true
  } | awk 'NF && !seen[$0]++' | head -n 9
)

if [ "${#lines[@]}" -eq 0 ]; then
  mapfile -t lines < <(awk 'NF' "$log" | tail -n 6)
fi
if [ "${#lines[@]}" -eq 0 ]; then
  lines=("test step failed with an empty log: $log")
fi

for line in "${lines[@]}"; do
  # Workflow-command escaping: % must become %25 and CR removed so GitHub parses the line whole.
  line="${line//%/%25}"
  line="${line//$'\r'/}"
  line="${line:0:500}"
  printf '::error ::%s\n' "$line"
done
