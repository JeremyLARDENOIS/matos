# shellcheck shell=bash
harness_turn_cap_warning() {
  local harness="$1" max_turns="$2"
  case "$harness" in
    codex | antigravity)
      printf 'warning: MAX_TURNS=%s is not enforced, %s has no turn limit option\n' "$max_turns" "$harness"
      ;;
  esac
}

harness_effort_toml() {
  local key="$1"
  if [ -n "${MATOS_EFFORT:-}" ]; then
    printf '%s = "%s"\n' "$key" "$MATOS_EFFORT"
  fi
}
