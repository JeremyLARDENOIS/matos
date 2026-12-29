#!/usr/bin/env bash
set -euo pipefail

CHECKPOINT_REF_PREFIX="refs/matos/checkpoints"
CHECKPOINT_BASE_REF="refs/matos/base"
CHECKPOINT_PATCH_MAX_BYTES="${CHECKPOINT_PATCH_MAX_BYTES:-262144}"
CHECKPOINT_TOTAL_MAX_BYTES="${CHECKPOINT_TOTAL_MAX_BYTES:-4194304}"
CHECKPOINT_CHUNK_CHARS=4096
CHECKPOINT_FILES_MAX=200
CHECKPOINT_SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/checkpoint.sh"

checkpoint_marker() {
  printf '{"type":"matos","event":"%s"%s}\n' "$1" "${2:-}"
}

checkpoint_seqs() {
  git for-each-ref --format='%(refname:lstrip=3)' "$CHECKPOINT_REF_PREFIX" | sort -n
}

checkpoint_label() {
  printf '%s' "$1" | tr -c 'A-Za-z0-9_.-' '_' | cut -c1-40
}

checkpoint_mark_base() {
  git update-ref "$CHECKPOINT_BASE_REF" "${1:-HEAD}"
}

checkpoint_claude_settings() {
  printf '{"hooks":{"PostToolUse":[{"matcher":"Edit|Write|MultiEdit|NotebookEdit|Bash","hooks":[{"type":"command","command":"%s snapshot claude-code"}]}]}}\n' \
    "$CHECKPOINT_SCRIPT"
}

checkpoint_codex_notify() {
  printf 'notify = ["%s", "notify"]\n' "$CHECKPOINT_SCRIPT"
}

checkpoint_take() {
  local tool="$1" gitdir index last seq parent tree commit
  gitdir="$(git rev-parse --absolute-git-dir)" || return 1
  index="$gitdir/matos-checkpoint-index.$$"
  rm -f "$index"
  if [ -f "$gitdir/index" ]; then
    cp "$gitdir/index" "$index" || return 1
  else
    GIT_INDEX_FILE="$index" git read-tree HEAD || return 1
  fi
  if ! GIT_INDEX_FILE="$index" git add -A; then
    rm -f "$index"
    return 1
  fi
  tree="$(GIT_INDEX_FILE="$index" git write-tree)" || {
    rm -f "$index"
    return 1
  }
  rm -f "$index"
  last="$(checkpoint_seqs | tail -n 1)"
  if [ -n "$last" ]; then
    seq=$((last + 1))
    parent="$(git rev-parse "$CHECKPOINT_REF_PREFIX/$last")" || return 1
  else
    seq=1
    parent="$(git rev-parse --verify -q "$CHECKPOINT_BASE_REF" || git rev-parse HEAD)" || return 1
  fi
  if [ "$tree" = "$(git rev-parse "$parent^{tree}")" ]; then
    return 0
  fi
  commit="$(GIT_AUTHOR_NAME=matos GIT_AUTHOR_EMAIL=matos@localhost \
    GIT_COMMITTER_NAME=matos GIT_COMMITTER_EMAIL=matos@localhost \
    git commit-tree "$tree" -p "$parent" -m "checkpoint $seq $tool")" || return 1
  git update-ref "$CHECKPOINT_REF_PREFIX/$seq" "$commit"
}

checkpoint_snapshot() {
  local tool="${1:-agent}" payload="" name
  if [ "$tool" = claude-code ] && [ ! -t 0 ]; then
    payload="$(cat || true)"
    name="$(printf '%s' "$payload" | sed -n 's/.*"tool_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    [ -z "$name" ] || tool="$name"
  fi
  tool="$(checkpoint_label "$tool")"
  (
    cd "${MATOS_CHECKPOINT_REPO:-$PWD}"
    if command -v flock >/dev/null 2>&1; then
      exec 9>"$(git rev-parse --absolute-git-dir)/matos-checkpoint.lock"
      flock 9
    fi
    checkpoint_take "$tool"
  ) >/dev/null || echo "checkpoint skipped: the snapshot failed" >&2
  return 0
}

checkpoint_final() {
  local harness="${1:-agent}" recorded
  recorded="$(cd "${MATOS_CHECKPOINT_REPO:-$PWD}" && checkpoint_seqs)" || return 0
  [ -z "$recorded" ] || return 0
  checkpoint_snapshot "$harness" </dev/null
}

checkpoint_files_json() {
  git -c core.quotepath=false diff --name-only --no-renames --no-ext-diff "$1" "$2" |
    head -n "$CHECKPOINT_FILES_MAX" |
    sed -e 's/[[:cntrl:]]//g' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/.*/"&"/' |
    paste -sd, -
}

checkpoint_emit() {
  local seq ref tool patch sent size total=0 truncated stats insertions deletions
  cd "${MATOS_CHECKPOINT_REPO:-$PWD}"
  for seq in $(checkpoint_seqs); do
    ref="$CHECKPOINT_REF_PREFIX/$seq"
    tool="$(git log -1 --format=%s "$ref" | awk '{print $3}')"
    patch="$(mktemp /tmp/checkpoint.XXXXXX)"
    sent="$(mktemp /tmp/checkpoint-sent.XXXXXX)"
    git diff --no-color --no-ext-diff --no-renames "$ref^" "$ref" >"$patch"
    stats="$(git diff --numstat --no-renames --no-ext-diff "$ref^" "$ref" |
      awk -F'\t' '{ if ($1 != "-") i += $1; if ($2 != "-") d += $2 } END { printf "%d %d", i, d }')"
    insertions="${stats% *}"
    deletions="${stats#* }"
    size="$(wc -c <"$patch" | tr -d ' ')"
    truncated=false
    if [ "$size" -gt "$CHECKPOINT_PATCH_MAX_BYTES" ] || [ $((total + size)) -gt "$CHECKPOINT_TOTAL_MAX_BYTES" ]; then
      truncated=true
    else
      total=$((total + size))
      cat "$patch" >"$sent"
    fi
    base64 -w0 <"$sent" | fold -w "$CHECKPOINT_CHUNK_CHARS" | while IFS= read -r chunk || [ -n "$chunk" ]; do
      [ -n "$chunk" ] || continue
      checkpoint_marker checkpoint_chunk ",\"seq\":$seq,\"data\":\"$chunk\""
    done
    checkpoint_marker checkpoint_end \
      ",\"seq\":$seq,\"tool\":\"$tool\",\"files\":[$(checkpoint_files_json "$ref^" "$ref")],\"insertions\":$insertions,\"deletions\":$deletions,\"sha256\":\"$(sha256sum "$sent" | cut -d' ' -f1)\",\"bytes\":$(wc -c <"$sent" | tr -d ' '),\"truncated\":$truncated"
    rm -f "$patch" "$sent"
  done
}

checkpoint_main() {
  case "${1:-}" in
    snapshot) checkpoint_snapshot "${2:-agent}" ;;
    notify) checkpoint_snapshot codex ;;
    final) checkpoint_final "${2:-agent}" ;;
    emit) checkpoint_emit ;;
    *)
      echo "usage: checkpoint.sh snapshot <tool> | notify | final <harness> | emit" >&2
      return 2
      ;;
  esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  checkpoint_main "$@"
fi
