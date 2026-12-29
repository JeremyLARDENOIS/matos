#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

source "$here/compress.sh"
source "$here/checkpoint.sh"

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

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export HOME="$work/home"
unset XDG_CONFIG_HOME
mkdir -p "$HOME"

compress_write_config
config="$HOME/.config/rtk/config.toml"
check "the config lands in the XDG config directory" yes "$([ -f "$config" ] && echo yes || echo no)"
check "telemetry is off" 1 "$(grep -c '^enabled = false' <(sed -n '/^\[telemetry\]/,/^\[/p' "$config"))"
for excluded in grep rg "git diff" "git show" "git blame" cat head tail sed; do
  check "$excluded keeps its raw output" 1 "$(grep -c "\"$excluded\"" <(grep '^exclude_commands' "$config"))"
done

claude="$(compress_claude_settings)"
check "the claude hook rewrites Bash calls" "rtk hook claude" "$(jq -r '.hooks.PreToolUse[0].hooks[0].command' <<<"$claude")"
check "the claude hook matches Bash only" Bash "$(jq -r '.hooks.PreToolUse[0].matcher' <<<"$claude")"

merged="$({ checkpoint_claude_settings; compress_claude_settings; } | jq -s 'reduce .[] as $part ({}; . * $part)')"
check "the merged settings keep the checkpoint hook" \
  "$(checkpoint_claude_settings | jq -c '.hooks.PostToolUse')" "$(jq -c '.hooks.PostToolUse' <<<"$merged")"
check "the merged settings add the rtk hook" "rtk hook claude" "$(jq -r '.hooks.PreToolUse[0].hooks[0].command' <<<"$merged")"
check "settings without parts are an empty object" "{}" "$(: | jq -c -s 'reduce .[] as $part ({}; . * $part)')"

check "the codex hook rewrites Bash calls" "rtk hook codex" "$(compress_codex_hooks | jq -r '.hooks.PreToolUse[0].hooks[0].command')"
check "the vibe hook rewrites bash calls" 1 "$(compress_vibe_hooks | grep -c '^command = "rtk hook vibe"$')"
check "the vibe hook is a pre_tool hook" 1 "$(compress_vibe_hooks | grep -c '^type = "pre_tool"$')"

entrypoint="$here/entrypoint.sh"
check "the entrypoint sources the compression helpers" 1 "$(grep -c 'source "$(dirname "${BASH_SOURCE\[0\]}")/compress.sh"' "$entrypoint")"
check "the entrypoint writes the rtk config" 1 "$(grep -c '^  compress_write_config$' "$entrypoint")"
check "claude settings are written for audit runs too" 2 "$(grep -c '^ *write_claude_settings$' "$entrypoint")"
check "codex gets the hook" 1 "$(grep -c 'compress_codex_hooks >"$CODEX_HOME/hooks.json"' "$entrypoint")"
check "vibe gets the hook" 1 "$(grep -c 'compress_vibe_hooks >"$VIBE_HOME/hooks.toml"' "$entrypoint")"

dockerfile="$here/Dockerfile"
check "the image ships the Apache-2.0 edition only" 0 "$(grep -c 'asset="rtk-$target' "$dockerfile" || true)"
check "the image downloads rtk-oss" 1 "$(grep -c 'asset="rtk-oss-$target.tar.gz"' "$dockerfile")"
check "the download is checked" 1 "$(grep -c 'sha256sum -c -' <(sed -n '/AS rtk$/,/^FROM node/p' "$dockerfile"))"

if command -v rtk >/dev/null 2>&1 && rtk --version | grep -q '^rtk 1\.'; then
  check "rtk reads the config without error" 0 "$(rtk config 2>&1 | grep -c '^rtk:' || true)"
  hook() {
    printf '{"tool_name":"Bash","tool_input":{"command":"%s"},"cwd":"%s"}' "$1" "$work" | rtk hook claude
  }
  check "grep is left alone, so every match reaches the agent" "" "$(hook 'grep -rn match .')"
  check "git diff is left alone, so a patch stays applicable" "" "$(hook 'git diff')"
  check "cat is left alone, so file content stays exact" "" "$(hook 'cat src/main.rs')"
  check "cargo test output is compressed" "rtk cargo test" "$(hook 'cargo test' | jq -r '.hookSpecificOutput.updatedInput.command')"
else
  echo "skip rtk 1.x not installed: hook behavior checked in the image only"
fi

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
