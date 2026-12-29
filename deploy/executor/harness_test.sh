#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

source "$here/harness.sh"

failures=0
check() {
  local name="$1" expected="$2" actual="$3"
  if [ "$expected" = "$actual" ]; then
    echo "ok   $name"
  else
    echo "FAIL $name: expected [$expected], got [$actual]"
    failures=$((failures + 1))
  fi
}

check "codex is warned that its turn cap is not enforced" \
  "warning: MAX_TURNS=30 is not enforced, codex has no turn limit option" \
  "$(harness_turn_cap_warning codex 30)"
check "antigravity is warned that its turn cap is not enforced" \
  "warning: MAX_TURNS=30 is not enforced, antigravity has no turn limit option" \
  "$(harness_turn_cap_warning antigravity 30)"
check "claude code enforces its cap and says nothing" "" "$(harness_turn_cap_warning claude-code 30)"
check "mistral vibe enforces its cap and says nothing" "" "$(harness_turn_cap_warning mistral-vibe 30)"

check "an effort becomes a line of the harness config" 'thinking = "high"' "$(MATOS_EFFORT=high harness_effort_toml thinking)"
check "no effort leaves the harness config as it is" "" "$(harness_effort_toml thinking)"

entrypoint="$here/entrypoint.sh"
check "the command line harnesses take the effort as an option" 3 "$(grep -c -- '--effort "$MATOS_EFFORT"' "$entrypoint")"
check "codex and mistral vibe take the effort in their config" 2 "$(grep -c '^ *harness_effort_toml' "$entrypoint")"
check "the entrypoint sources the harness helpers" 1 "$(grep -c 'source "$(dirname "${BASH_SOURCE\[0\]}")/harness.sh"' "$entrypoint")"
check "the entrypoint warns before the agent runs" 1 "$(grep -c 'harness_turn_cap_warning "$harness" "$MAX_TURNS" >&2' "$entrypoint")"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
