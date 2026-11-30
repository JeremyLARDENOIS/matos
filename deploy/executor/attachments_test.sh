#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/attachments-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/bin"
cat >"$work/bin/curl" <<'FAKE'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FAKE_CURL_ARGV"
config="$(cat)"
url="$(printf '%s\n' "$config" | sed -n 's/^url = "\(.*\)"$/\1/p')"
header="$(printf '%s\n' "$config" | sed -n 's/^header = "\(.*\)"$/\1/p')"
printf '%s\n' "$header" >>"$FAKE_CURL_HEADERS"
out=""
while [ $# -gt 0 ]; do
  [ "$1" = "-o" ] && out="$2"
  shift
done
case "$url" in
  *missing*)
    exit 22
    ;;
esac
leaf="${url##*/}"
printf 'bytes of %s' "${leaf%%\?*}" >"$out"
FAKE
chmod +x "$work/bin/curl"
export PATH="$work/bin:$PATH"
export FAKE_CURL_ARGV="$work/argv"
export FAKE_CURL_HEADERS="$work/headers"
export MATOS_TASK_TOKEN="tt_secret_task_token"
export ATTACHMENTS_DIR="$work/workspace/.attachments"

source "$here/attachments.sh"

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

reset() {
  rm -rf "$work/workspace" "$FAKE_CURL_ARGV" "$FAKE_CURL_HEADERS"
  : >"$FAKE_CURL_ARGV"
  : >"$FAKE_CURL_HEADERS"
}

tab=$'\t'
signed="http://proxy:4130/attachments/matos/org/one?X-Amz-Signature=sealedsignature"

reset
ATTACHMENTS='[{"name":"maquette.png","media_type":"image/png","url":"'"$signed"'"},{"name":"devis final.pdf","media_type":"application/pdf","url":"http://proxy:4130/attachments/matos/org/two?X-Amz-Signature=sealedsignature"}]' \
  attachments_fetch >"$work/out" 2>"$work/err"
check "each file is saved under an indexed name" \
  "1-maquette.png 2-devis_final.pdf INDEX.txt" \
  "$(ls "$ATTACHMENTS_DIR" | tr '\n' ' ' | sed 's/ $//')"
check "a file holds the downloaded bytes" "bytes of one" "$(cat "$ATTACHMENTS_DIR/1-maquette.png")"
check "the index maps the saved name to the original and says it worked" \
  "1-maquette.png${tab}maquette.png${tab}ok
2-devis_final.pdf${tab}devis final.pdf${tab}ok" \
  "$(cat "$ATTACHMENTS_DIR/INDEX.txt")"
check "the task token authenticates the download" \
  "Authorization: Bearer tt_secret_task_token" \
  "$(head -n 1 "$FAKE_CURL_HEADERS")"
leaked=no
for secret in "sealedsignature" "tt_secret_task_token"; do
  if grep -rq "$secret" "$FAKE_CURL_ARGV" "$work/out" "$work/err" "$ATTACHMENTS_DIR/INDEX.txt"; then
    leaked=yes
  fi
done
check "neither the url nor the token reaches the command line, the log or the index" no "$leaked"

reset
ATTACHMENTS='[{"name":"a.png","media_type":"image/png","url":"http://proxy/attachments/x/missing"},{"name":"b.png","media_type":"image/png","url":"http://proxy/attachments/x/there"}]' \
  attachments_fetch >"$work/out" 2>"$work/err" && status=0 || status=$?
check "a failed download does not stop the run" 0 "$status"
check "the failure is in the index and the next file still downloads" \
  "1-a.png${tab}a.png${tab}failed
2-b.png${tab}b.png${tab}ok" \
  "$(cat "$ATTACHMENTS_DIR/INDEX.txt")"
check "a failed download leaves no partial file" no "$([ -e "$ATTACHMENTS_DIR/1-a.png" ] && echo yes || echo no)"
check "the failure is said in the log" yes "$(grep -q '1-a.png' "$work/err" && echo yes || echo no)"

reset
ATTACHMENTS='[{"name":"../../etc/passwd","media_type":"image/png","url":"http://proxy/attachments/x/a"},{"name":".hidden\nname.png","media_type":"image/png","url":"http://proxy/attachments/x/b"},{"name":"","media_type":"image/png","url":"http://proxy/attachments/x/c"}]' \
  attachments_fetch >"$work/out" 2>"$work/err"
check "a name never leaves the directory" \
  "1-.._.._etc_passwd 2-.hidden_name.png 3-file INDEX.txt" \
  "$(ls "$ATTACHMENTS_DIR" | tr '\n' ' ' | sed 's/ $//')"
check "nothing is written outside the directory" no "$([ -e "$work/etc" ] || [ -e "$work/workspace/etc" ] && echo yes || echo no)"
check "the index stays one line per file" 3 "$(wc -l <"$ATTACHMENTS_DIR/INDEX.txt" | tr -d ' ')"

reset
ATTACHMENTS='not json' attachments_fetch >"$work/out" 2>"$work/err" && status=0 || status=$?
check "an unreadable list does not stop the run" 0 "$status"
check "the index says the list was unreadable" yes "$(grep -q 'unreadable' "$ATTACHMENTS_DIR/INDEX.txt" && echo yes || echo no)"

reset
ATTACHMENTS="" attachments_fetch
check "without files nothing is created" no "$([ -e "$ATTACHMENTS_DIR" ] && echo yes || echo no)"
unset ATTACHMENTS
attachments_fetch
check "without the variable nothing is created" no "$([ -e "$ATTACHMENTS_DIR" ] && echo yes || echo no)"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "all attachment checks passed"
