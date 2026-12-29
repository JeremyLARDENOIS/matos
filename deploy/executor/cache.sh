#!/usr/bin/env bash

CACHE_SLOT=""
CACHE_FD=""

cache_off() {
  echo "cache: off ($1)" >&2
}

cache_usage_percent() {
  df -P "$1" 2>/dev/null | awk 'NR == 2 { gsub("%", "", $5); print $5 }'
}

cache_release() {
  if [ -n "$CACHE_FD" ]; then
    exec {CACHE_FD}>&-
  fi
  CACHE_FD=""
  CACHE_SLOT=""
}

cache_acquire_slot() {
  local slots="$1" count="$2" i fd lock
  for ((i = 0; i < count; i++)); do
    lock="$slots/$i.lock"
    if ! ( : >>"$lock" ) 2>/dev/null; then
      continue
    fi
    if ! exec {fd}>>"$lock"; then
      continue
    fi
    if flock -n "$fd"; then
      CACHE_FD="$fd"
      CACHE_SLOT="$i"
      return 0
    fi
    exec {fd}>&-
  done
  return 1
}

cache_link() {
  local target="$1" link="$2"
  mkdir -p "$target" || return 1
  if [ -L "$link" ] || [ -e "$link" ]; then
    rm -rf "$link" || return 1
  fi
  ln -s "$target" "$link"
}

cache_activate() {
  local dir="$1" count="$2" slots slot_dir usage threshold cargo_home
  slots="$dir/slots"
  mkdir -p "$slots" || return 1
  if ! cache_acquire_slot "$slots" "$count"; then
    echo "cache: all $count slots busy, building without cache" >&2
    return 0
  fi
  slot_dir="$slots/$CACHE_SLOT"
  threshold="${MATOS_CACHE_WIPE_PERCENT:-80}"
  usage="$(cache_usage_percent "$dir" || true)"
  case "$usage" in
    '' | *[!0-9]*) ;;
    *)
      case "$threshold" in
        '' | *[!0-9]*) threshold=80 ;;
      esac
      if [ "$usage" -ge "$threshold" ]; then
        echo "cache: volume at ${usage}%, emptying slot $CACHE_SLOT" >&2
        rm -rf "$slot_dir/target" "$slot_dir/cargo" || return 1
      fi
      ;;
  esac
  cargo_home="${CARGO_HOME:?}"
  mkdir -p "$slot_dir/target" "$cargo_home" || return 1
  cache_link "$slot_dir/cargo/registry" "$cargo_home/registry" || return 1
  cache_link "$slot_dir/cargo/git" "$cargo_home/git" || return 1
  export CARGO_TARGET_DIR="$slot_dir/target"
  echo "cache: slot $CACHE_SLOT on $dir" >&2
}

cache_setup() {
  CACHE_SLOT=""
  CACHE_FD=""
  local dir="${MATOS_CACHE_DIR:-}" count="${MATOS_CACHE_SLOTS:-}"
  if [ -z "$dir" ]; then
    cache_off "MATOS_CACHE_DIR not set"
    return 0
  fi
  if [ ! -d "$dir" ]; then
    cache_off "$dir is missing"
    return 0
  fi
  if [ ! -w "$dir" ] || [ ! -x "$dir" ]; then
    cache_off "$dir is not writable"
    return 0
  fi
  case "$count" in
    '' | *[!0-9]* | 0 | 0[0-9]*)
      cache_off "invalid MATOS_CACHE_SLOTS: ${count:-empty}"
      return 0
      ;;
  esac
  if ! command -v flock >/dev/null 2>&1; then
    cache_off "flock not available"
    return 0
  fi
  if ! cache_activate "$dir" "$count"; then
    cache_release
    cache_off "setup failed"
  fi
  return 0
}
