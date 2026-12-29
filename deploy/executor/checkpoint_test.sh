#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/checkpoint-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT

export HOME="$work/home"
export GIT_CONFIG_GLOBAL="$work/gitconfig"
export GIT_TERMINAL_PROMPT=0
mkdir -p "$HOME"
git config --global user.email t@example.test
git config --global user.name t
git config --global init.defaultBranch main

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

repo="$work/repo"
git init -q "$repo"
echo one >"$repo/a.txt"
printf 'target/\n' >"$repo/.gitignore"
git -C "$repo" add -A
git -C "$repo" commit -q -m base
cd "$repo"
export MATOS_CHECKPOINT_REPO="$repo"
git switch -q -c work
checkpoint_mark_base HEAD

echo two >>a.txt
echo new >b.txt
mkdir target
echo ignored >target/x
git add a.txt
echo staged-then-edited >>a.txt
head_before="$(git rev-parse HEAD)"
index_before="$(git ls-files -s | sha256sum)"

checkpoint_snapshot Edit
echo three >c.txt
checkpoint_snapshot Write
echo four >>b.txt
status_before="$(git status --porcelain)"
checkpoint_snapshot Bash

check "spec-ckpt-2: three writes give refs 1 to 3" "1 2 3" "$(checkpoint_seqs | tr '\n' ' ' | sed 's/ $//')"
check "spec-ckpt-2: HEAD is unchanged" "$head_before" "$(git rev-parse HEAD)"
check "spec-ckpt-2: the branch is unchanged" "work" "$(git branch --show-current)"
check "spec-ckpt-2: the index is unchanged" "$index_before" "$(git ls-files -s | sha256sum)"
check "spec-ckpt-2: git status is unchanged" "$status_before" "$(git status --porcelain)"
check "spec-ckpt-2: no temporary index is left" "0" "$(find .git -maxdepth 1 -name "matos-checkpoint-index*" | wc -l | tr -d " ")"
check "spec-ckpt-2: the first checkpoint sits on the base" "$(git rev-parse refs/matos/base)" "$(git rev-parse refs/matos/checkpoints/1^)"
check "spec-ckpt-2: the checkpoints chain" "$(git rev-parse refs/matos/checkpoints/2)" "$(git rev-parse refs/matos/checkpoints/3^)"
check "spec-ckpt-2: ignored files stay out" "" "$(git ls-tree -r --name-only refs/matos/checkpoints/3 | grep '^target/' || true)"
check "spec-ckpt-2: a snapshot holds the work tree" "a.txt b.txt c.txt" "$(git ls-tree -r --name-only refs/matos/checkpoints/3 | grep -v '^\.' | tr '\n' ' ' | sed 's/ $//')"
check "spec-ckpt-2: the tool is kept" "Write" "$(git log -1 --format=%s refs/matos/checkpoints/2 | awk '{print $3}')"

checkpoint_snapshot Bash
checkpoint_snapshot Bash
check "spec-ckpt-3: a write that changes nothing makes no checkpoint" "3" "$(checkpoint_seqs | wc -l | tr -d ' ')"

echo three >>a.txt
echo '{"hook_event_name":"PostToolUse","tool_name":"MultiEdit"}' | "$here/checkpoint.sh" snapshot claude-code
check "spec-ckpt-1: the hook payload names the tool" "MultiEdit" "$(git log -1 --format=%s refs/matos/checkpoints/4 | awk '{print $3}')"
check "spec-ckpt-1: the hook prints nothing on stdout" "" "$(echo '{"tool_name":"Bash"}' | "$here/checkpoint.sh" snapshot claude-code)"
check "spec-ckpt-1: the settings carry a PostToolUse hook for write tools" \
  "Edit|Write|MultiEdit|NotebookEdit|Bash" "$(checkpoint_claude_settings | jq -r '.hooks.PostToolUse[0].matcher')"
check "spec-ckpt-1: the settings call the script" "$CHECKPOINT_SCRIPT snapshot claude-code" \
  "$(checkpoint_claude_settings | jq -r '.hooks.PostToolUse[0].hooks[0].command')"

cd "$work"
not_a_repo="$work/plain"
mkdir "$not_a_repo"
MATOS_CHECKPOINT_REPO="$not_a_repo" "$here/checkpoint.sh" snapshot Edit 2>"$work/err" && status=0 || status=$?
check "a failing hook still exits 0" "0" "$status"
check "a failing hook says why on stderr" "yes" "$([ -s "$work/err" ] && echo yes || echo no)"
cd "$repo"

echo big >big.txt
head -c 400000 /dev/urandom | base64 | fold -w 76 >>big.txt
checkpoint_snapshot Write
emitted="$("$here/checkpoint.sh" emit)"
check "spec-ckpt-5: the oversized patch is stored truncated" "true" \
  "$(printf '%s\n' "$emitted" | grep '"seq":5' | grep checkpoint_end | jq -r .truncated)"
check "spec-ckpt-5: it keeps its statistics" "true" \
  "$(printf '%s\n' "$emitted" | grep '"seq":5' | grep checkpoint_end | jq -r '(.insertions > 1000) and (.files == ["big.txt"])')"
check "spec-ckpt-5: it sends no patch" "0" "$(printf '%s\n' "$emitted" | grep -c '"event":"checkpoint_chunk","seq":5' || true)"

check "spec-ckpt-4: every line is a marker" "true" "$(printf '%s\n' "$emitted" | jq -s 'all(.type == "matos")')"
check "spec-ckpt-4: one end per checkpoint" "1,2,3,4,5" \
  "$(printf '%s\n' "$emitted" | jq -r 'select(.event == "checkpoint_end") | .seq' | paste -sd, -)"
patch_two="$(printf '%s\n' "$emitted" | jq -r 'select(.event == "checkpoint_chunk" and .seq == 2) | .data' | tr -d '\n' | base64 -d)"
check "spec-ckpt-4: the chunks decode to the checkpoint's diff" "$(git diff --no-color --no-renames refs/matos/checkpoints/1 refs/matos/checkpoints/2)" "$patch_two"
sum_two="$(printf '%s\n' "$emitted" | jq -r 'select(.event == "checkpoint_end" and .seq == 2) | .sha256')"
check "spec-ckpt-4: the checksum is the patch's" "$sum_two" "$(git diff --no-color --no-renames refs/matos/checkpoints/1 refs/matos/checkpoints/2 | sha256sum | cut -d' ' -f1)"

emitted_total="$(CHECKPOINT_TOTAL_MAX_BYTES=10 "$here/checkpoint.sh" emit)"
check "spec-ckpt-5: past the total cap, patches are truncated" "true,true,true,true,true" \
  "$(printf '%s\n' "$emitted_total" | jq -r 'select(.event == "checkpoint_end") | .truncated' | paste -sd, -)"

echo more >>a.txt
for _ in 1 2 3; do
  "$here/checkpoint.sh" notify '{"type":"agent-turn-complete","turn-id":"t1"}'
  echo "turn $RANDOM" >>a.txt
done
check "spec-ckpt-7: each Codex turn end gives a checkpoint" "yes" \
  "$([ "$(checkpoint_seqs | wc -l | tr -d ' ')" -ge 8 ] && echo yes || echo no)"
check "spec-ckpt-7: the Codex checkpoint is labelled" "codex" "$(git log -1 --format=%s "refs/matos/checkpoints/$(checkpoint_seqs | tail -n 1)" | awk '{print $3}')"
check "spec-ckpt-7: the Codex config carries the notify command" \
  "notify = [\"$CHECKPOINT_SCRIPT\", \"notify\"]" "$(checkpoint_codex_notify)"
check "spec-ckpt-7: the entrypoint writes it" "yes" \
  "$(grep -q 'checkpoint_codex_notify' "$here/entrypoint.sh" && echo yes || echo no)"
check "spec-ckpt-7: the entrypoint writes the Claude settings" "yes" \
  "$(grep -q 'checkpoint_claude_settings' "$here/entrypoint.sh" && echo yes || echo no)"

final_repo="$work/final"
git init -q "$final_repo"
echo one >"$final_repo/a.txt"
git -C "$final_repo" add -A
git -C "$final_repo" commit -q -m base
cd "$final_repo"
export MATOS_CHECKPOINT_REPO="$final_repo"
checkpoint_mark_base HEAD
echo edit >>a.txt
head_final="$(git rev-parse HEAD)"
checkpoint_final mistral-vibe
check "spec-120-1: a run with no checkpoint gets one final snapshot" "1" "$(checkpoint_seqs | wc -l | tr -d ' ')"
check "spec-120-1: it is named after the harness" "mistral-vibe" "$(git log -1 --format=%s refs/matos/checkpoints/1 | awk '{print $3}')"
check "spec-120-1: HEAD is untouched" "$head_final" "$(git rev-parse HEAD)"
checkpoint_final mistral-vibe
check "spec-120-2: a run with checkpoints gets no extra one" "1" "$(checkpoint_seqs | wc -l | tr -d ' ')"
echo more >>a.txt
checkpoint_final antigravity
check "spec-120-2: a later final call adds nothing" "1" "$(checkpoint_seqs | wc -l | tr -d ' ')"

notify_repo="$work/notify"
git init -q "$notify_repo"
echo one >"$notify_repo/a.txt"
git -C "$notify_repo" add -A
git -C "$notify_repo" commit -q -m base
cd "$notify_repo"
export MATOS_CHECKPOINT_REPO="$notify_repo"
checkpoint_mark_base HEAD
for turn in 1 2 3; do
  echo "turn $turn" >>a.txt
  "$here/checkpoint.sh" notify '{"type":"agent-turn-complete"}'
done
checkpoint_final codex
check "spec-120-2: Codex notify turns give one snapshot each and no final extra" "3" "$(checkpoint_seqs | wc -l | tr -d ' ')"
silent_repo="$work/silent"
git init -q "$silent_repo"
echo one >"$silent_repo/a.txt"
git -C "$silent_repo" add -A
git -C "$silent_repo" commit -q -m base
cd "$silent_repo"
export MATOS_CHECKPOINT_REPO="$silent_repo"
checkpoint_mark_base HEAD
echo work >>a.txt
checkpoint_final codex </dev/null
check "spec-120-1: Codex without notify falls back to a final snapshot" "codex" "$(git log -1 --format=%s refs/matos/checkpoints/1 | awk '{print $3}')"
cd "$repo"

for h in claude-code codex antigravity mistral-vibe; do
  check "spec-120-3: the entrypoint branches on $h" "yes" \
    "$(grep -Eq "^ *$h\)" "$here/entrypoint.sh" && echo yes || echo no)"
done
check "spec-120-3: the entrypoint takes the final snapshot before emitting" "yes" \
  "$(awk '/checkpoint_final "\$harness"/{f=1} /checkpoint_emit \|\|/{ if(f) ok=1 } END{print ok?"yes":"no"}' "$here/entrypoint.sh")"

check "no checkpoint ref is under refs/heads" "" "$(git for-each-ref refs/heads --format='%(refname)' | grep checkpoints || true)"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "all checkpoint checks passed"
