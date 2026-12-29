# shellcheck shell=bash
MATOS_MEMORY_PROPOSALS="${MATOS_MEMORY_PROPOSALS:-/tmp/matos/memory-proposals.md}"
MEMORY_FACTS_MAX=10
MEMORY_FACT_MAX_CHARS=200

memory_prepare() {
  mkdir -p "$(dirname "$MATOS_MEMORY_PROPOSALS")"
  rm -f "$MATOS_MEMORY_PROPOSALS"
  export MATOS_MEMORY_PROPOSALS
}

memory_prompt() {
  printf '\n\nMemory: at the end, if you learned durable facts about this repository (how to build it and run its tests, its conventions, its pitfalls), write at most %s short lines to the file %s, outside the repository, one fact per line. Never write a secret, a token, a password or the state of this task: only what stays true for the next runs. Write no such file when you learned nothing durable, and never mention it in your messages or in your answer.' \
    "$MEMORY_FACTS_MAX" "$MATOS_MEMORY_PROPOSALS"
}

memory_emit() {
  local line facts="" count=0
  [ -f "$MATOS_MEMORY_PROPOSALS" ] || return 0
  while [ "$count" -lt "$MEMORY_FACTS_MAX" ] && { IFS= read -r line || [ -n "$line" ]; }; do
    line="${line//$'\r'/}"
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line%"${line##*[![:space:]]}"}"
    [ -n "$line" ] || continue
    facts="${facts:+$facts,}\"$(printf '%s' "${line:0:$MEMORY_FACT_MAX_CHARS}" | guard_json)\""
    count=$((count + 1))
  done <"$MATOS_MEMORY_PROPOSALS"
  [ "$count" -gt 0 ] || return 0
  printf '{"type":"matos","event":"memory","facts":[%s]}\n' "$facts"
}
