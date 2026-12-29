#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/memory-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT

export MATOS_MEMORY_PROPOSALS="$work/matos/memory-proposals.md"
source "$here/guard.sh"
source "$here/memory.sh"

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

mkdir -p "$work/matos"
echo stale >"$MATOS_MEMORY_PROPOSALS"
rm -rf "$work/matos"
memory_prepare
check "the proposals directory is created" yes "$([ -d "$work/matos" ] && echo yes || echo no)"
echo stale >"$MATOS_MEMORY_PROPOSALS"
memory_prepare
check "a stale proposals file is removed" no "$([ -e "$MATOS_MEMORY_PROPOSALS" ] && echo yes || echo no)"

check "no file, no marker" "" "$(memory_emit)"

printf '\n  \n\r\n' >"$MATOS_MEMORY_PROPOSALS"
check "blank lines alone, no marker" "" "$(memory_emit)"

printf '  Tests : `make test`  \r\n\nLe "main" est protégé\nun\\chemin\tà part\n' >"$MATOS_MEMORY_PROPOSALS"
check "facts are trimmed and escaped" \
  '{"type":"matos","event":"memory","facts":["Tests : `make test`","Le \"main\" est protégé","un\\chemin à part"]}' \
  "$(memory_emit)"

printf 'sans fin de ligne' >"$MATOS_MEMORY_PROPOSALS"
check "the last line counts without a newline" \
  '{"type":"matos","event":"memory","facts":["sans fin de ligne"]}' \
  "$(memory_emit)"

for index in $(seq 1 12); do
  printf 'fait %s\n\n' "$index"
done >"$MATOS_MEMORY_PROPOSALS"
emitted="$(memory_emit)"
check "at most ten facts are kept" 10 "$(printf '%s' "$emitted" | grep -o '"fait [0-9]*"' | wc -l | tr -d ' ')"
check "the first ten in order" '"fait 10"' "$(printf '%s' "$emitted" | grep -o '"fait [0-9]*"' | tail -1)"

printf '%*s\n' 250 '' | tr ' ' x >"$MATOS_MEMORY_PROPOSALS"
check "a fact is cut at 200 characters" \
  "{\"type\":\"matos\",\"event\":\"memory\",\"facts\":[\"$(printf '%*s' 200 '' | tr ' ' x)\"]}" \
  "$(memory_emit)"

printf 'a\001b\n' >"$MATOS_MEMORY_PROPOSALS"
check "control characters never reach the marker" \
  '{"type":"matos","event":"memory","facts":["ab"]}' \
  "$(memory_emit)"

prompt="$(memory_prompt)"
check "the prompt names the file" 1 "$(printf '%s' "$prompt" | grep -c "$MATOS_MEMORY_PROPOSALS")"
check "the prompt asks for ten facts at most, one per line" 1 "$(printf '%s' "$prompt" | grep -c 'at most 10 short lines.*one fact per line')"
check "the prompt forbids secrets and task state" 1 "$(printf '%s' "$prompt" | grep -c 'Never write a secret.*the state of this task')"
check "the prompt starts on a new paragraph" "" "$(printf '%s' "$prompt" | head -1)"

entrypoint="$here/entrypoint.sh"
check "the entrypoint sources the memory helpers" 1 "$(grep -c 'source "$(dirname "${BASH_SOURCE\[0\]}")/memory.sh"' "$entrypoint")"
check "the entrypoint prepares the proposals file" 1 "$(grep -c '^memory_prepare$' "$entrypoint")"
check "the entrypoint adds the instruction to the prompt" 1 "$(grep -c '^PROMPT="$PROMPT$(memory_prompt)"$' "$entrypoint")"
check "both modes send the proposals" 2 "$(grep -c '^ *memory_emit || ' "$entrypoint")"
check "an audit sends them before it ends" 1 "$(grep -A3 '^  memory_emit || ' "$entrypoint" | grep -c 'marker audit_done')"
check "both images carry the helpers" 2 "$(grep -c 'COPY --chmod=0644 memory.sh /usr/local/bin/memory.sh' "$here/Dockerfile")"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
