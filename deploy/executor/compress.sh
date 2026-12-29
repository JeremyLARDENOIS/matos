# shellcheck shell=bash
COMPRESS_HOOK_TIMEOUT=10

compress_available() {
  command -v rtk >/dev/null 2>&1
}

compress_config_path() {
  printf '%s/rtk/config.toml\n' "${XDG_CONFIG_HOME:-$HOME/.config}"
}

compress_write_config() {
  local path
  path="$(compress_config_path)"
  mkdir -p "$(dirname "$path")"
  cat >"$path" <<'RTK_CONFIG'
[tracking]
enabled = false
history_days = 1

[display]
colors = false
emoji = false
max_width = 120
pro_hint = false

[filters]
ignore_dirs = [".git", "node_modules", "target", "__pycache__", ".venv", "vendor"]
ignore_files = ["*.lock", "*.min.js", "*.min.css"]

[retriever]
mode = "sqlite"
max_entry_bytes = 10485760
max_entries = 200
retention_days = 1
compression = true
tee_max_files = 20
tee_max_file_size = 1048576
tee_on_success = false

[telemetry]
enabled = false

[hooks]
exclude_commands = ["grep", "rg", "git diff", "git show", "git blame", "cat", "head", "tail", "sed"]
transparent_prefixes = []
suppress_hook_warning = true
wrap_fish_scripts = false

[limits]
grep_max_results = 200
grep_max_per_file = 25
status_max_files = 15
status_max_untracked = 10
passthrough_max_chars = 2000

[awareness]
level = "default"
RTK_CONFIG
}

compress_claude_settings() {
  printf '{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"rtk hook claude","timeout":%s}]}]}}\n' \
    "$COMPRESS_HOOK_TIMEOUT"
}

compress_codex_hooks() {
  printf '{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"rtk hook codex","timeout":%s}]}]}}\n' \
    "$COMPRESS_HOOK_TIMEOUT"
}

compress_vibe_hooks() {
  cat <<VIBE_HOOKS
[[hooks]]
name = "rtk-rewrite"
type = "pre_tool"
match = "bash"
command = "rtk hook vibe"
timeout = $COMPRESS_HOOK_TIMEOUT.0
strict = false
description = "Compress shell output before it reaches the model."
VIBE_HOOKS
}
