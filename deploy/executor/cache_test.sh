#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/cache-test.XXXXXX)"
holders=()
cleanup() {
  local pid
  for pid in "${holders[@]}"; do
    kill "$pid" 2>/dev/null || true
  done
  chmod -R u+rwx "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

source "$here/cache.sh"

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

fresh() {
  cache_release
  cache="$work/cache-$1"
  mkdir -p "$cache"
  export MATOS_CACHE_DIR="$cache"
  export MATOS_CACHE_SLOTS="${2:-2}"
  export CARGO_HOME="$work/home-$1/.cargo"
  export CARGO_TARGET_DIR="$work/default-target"
  mkdir -p "$CARGO_HOME"
  cache_usage_percent() { echo 10; }
}

hold() {
  mkdir -p "$1/slots"
  flock "$1/slots/$2.lock" sleep 300 &
  holders+=("$!")
  local n=0
  while flock -n "$1/slots/$2.lock" true 2>/dev/null; do
    sleep 0.1
    n=$((n + 1))
    [ "$n" -lt 100 ] || break
  done
}

fresh a
rc=0
cache_setup 2>"$work/err" || rc=$?
check "first run takes slot 0" 0 "$CACHE_SLOT"
check "rc 0" 0 "$rc"
check "target points into slot" "$cache/slots/0/target" "$CARGO_TARGET_DIR"
check "stderr slot line" "cache: slot 0 on $cache" "$(cat "$work/err")"
check "registry is link" "$cache/slots/0/cargo/registry" "$(readlink "$CARGO_HOME/registry")"
check "git is link" "$cache/slots/0/cargo/git" "$(readlink "$CARGO_HOME/git")"
check "link targets exist" yes "$([ -d "$CARGO_HOME/registry/" ] && [ -d "$CARGO_HOME/git/" ] && echo yes || echo no)"
check "own lock is held" no "$(flock -n "$cache/slots/0.lock" true 2>/dev/null && echo yes || echo no)"

rc=0
(cache_release; cache_setup 2>/dev/null; echo "$CACHE_SLOT") >"$work/sub" || rc=$?
check "second setup while first holds picks slot 1" 1 "$(cat "$work/sub")"

fresh b
hold "$cache" 0
cache_setup 2>/dev/null
check "slot 0 held elsewhere -> slot 1" 1 "$CACHE_SLOT"
check "target is slot 1" "$cache/slots/1/target" "$CARGO_TARGET_DIR"

fresh c
hold "$cache" 0
hold "$cache" 1
rc=0
cache_setup 2>"$work/err" || rc=$?
check "all busy rc" 0 "$rc"
check "all busy target unchanged" "$work/default-target" "$CARGO_TARGET_DIR"
check "all busy no slot" "" "$CACHE_SLOT"
check "all busy no registry link" no "$([ -e "$CARGO_HOME/registry" ] || [ -L "$CARGO_HOME/registry" ] && echo yes || echo no)"
check "all busy stderr" "cache: all 2 slots busy, building without cache" "$(cat "$work/err")"

fresh d
mkdir -p "$cache/slots/0/target" "$cache/slots/0/cargo/registry"
touch "$cache/slots/0/target/marker" "$cache/slots/0/cargo/registry/m2"
cache_usage_percent() { echo 85; }
cache_setup 2>"$work/err"
check "above threshold wipes target" no "$([ -e "$cache/slots/0/target/marker" ] && echo yes || echo no)"
check "above threshold wipes cargo" no "$([ -e "$cache/slots/0/cargo/registry/m2" ] && echo yes || echo no)"
check "above threshold slot still usable" yes "$([ -d "$cache/slots/0/target" ] && echo yes || echo no)"
check "wipe stderr mentioned" 1 "$(grep -c 'emptying slot 0' "$work/err")"

fresh e
mkdir -p "$cache/slots/0/target"
touch "$cache/slots/0/target/marker"
cache_usage_percent() { echo 79; }
cache_setup 2>/dev/null
check "below threshold keeps marker" yes "$([ -e "$cache/slots/0/target/marker" ] && echo yes || echo no)"

fresh f
mkdir -p "$cache/slots/0/target"
touch "$cache/slots/0/target/marker"
cache_usage_percent() { echo 50; }
MATOS_CACHE_WIPE_PERCENT=50 cache_setup 2>/dev/null
check "custom threshold wipes at equality" no "$([ -e "$cache/slots/0/target/marker" ] && echo yes || echo no)"

fresh g
unset MATOS_CACHE_DIR
rc=0
cache_setup 2>"$work/err" || rc=$?
check "unset dir rc" 0 "$rc"
check "unset dir target unchanged" "$work/default-target" "$CARGO_TARGET_DIR"
check "unset dir stderr" "cache: off (MATOS_CACHE_DIR not set)" "$(cat "$work/err")"

fresh h
export MATOS_CACHE_DIR="$work/missing"
rc=0
cache_setup 2>"$work/err" || rc=$?
check "missing dir rc" 0 "$rc"
check "missing dir target unchanged" "$work/default-target" "$CARGO_TARGET_DIR"
check "missing dir stderr" 1 "$(grep -c '^cache: off (' "$work/err")"

if [ "$(id -u)" -ne 0 ]; then
  fresh i
  chmod 0555 "$cache"
  rc=0
  cache_setup 2>"$work/err" || rc=$?
  check "read-only dir rc" 0 "$rc"
  check "read-only dir target unchanged" "$work/default-target" "$CARGO_TARGET_DIR"
  check "read-only dir stderr" 1 "$(grep -c '^cache: off (' "$work/err")"
  chmod 0755 "$cache"
else
  echo "skip read-only dir (running as root)"
fi

for bad in 0 abc -1 "" 1.5; do
  fresh j
  export MATOS_CACHE_SLOTS="$bad"
  rc=0
  cache_setup 2>"$work/err" || rc=$?
  check "slots [$bad] rc" 0 "$rc"
  check "slots [$bad] target unchanged" "$work/default-target" "$CARGO_TARGET_DIR"
  check "slots [$bad] stderr" 1 "$(grep -c '^cache: off (' "$work/err")"
done

fresh k
printf 'x = 1\n' >"$CARGO_HOME/config.toml"
mkdir -p "$CARGO_HOME/registry/old"
cache_setup 2>/dev/null
check "existing registry dir replaced by link" "$cache/slots/0/cargo/registry" "$(readlink "$CARGO_HOME/registry")"
check "old registry content not in slot" no "$([ -e "$cache/slots/0/cargo/registry/old" ] && echo yes || echo no)"
check "config.toml untouched" "x = 1" "$(cat "$CARGO_HOME/config.toml")"
check "config.toml regular file" yes "$([ -f "$CARGO_HOME/config.toml" ] && [ ! -L "$CARGO_HOME/config.toml" ] && echo yes || echo no)"
cache_release
cache_setup 2>/dev/null
check "relink over existing link" "$cache/slots/0/cargo/registry" "$(readlink "$CARGO_HOME/registry")"

fresh m
(
  set -euo pipefail
  cache_setup 2>/dev/null
  echo survived
) >"$work/sub"
check "survives set -euo pipefail" survived "$(cat "$work/sub")"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "all passed"
