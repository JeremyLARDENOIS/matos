#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/read-document-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/bin"
cat >"$work/bin/curl" <<'FAKE'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FAKE_CURL_ARGV"
cat >>"$FAKE_CURL_CONFIG"
out=""
while [ $# -gt 0 ]; do
  [ "$1" = "-o" ] && out="$2"
  shift
done
[ -n "${FAKE_FAILS:-}" ] && exit 28
printf '%s' "$FAKE_BODY" >"$out"
printf '%s' "${FAKE_STATUS:-200}"
FAKE
chmod +x "$work/bin/curl"
export PATH="$work/bin:$PATH"
export FAKE_CURL_ARGV="$work/argv"
export FAKE_CURL_CONFIG="$work/config"
export MATOS_TASK_TOKEN="tt_secret_task_token"

pdf="0199f0aa-0000-7000-8000-000000000002"
export ATTACHMENTS='[{"name":"maquette.png","media_type":"image/png","url":"http://proxy:4130/attachments/matos/0199f0aa-0000-7000-8000-00000000000a/0199f0aa-0000-7000-8000-000000000001?X-Amz-Signature=sealed"},{"name":"devis.pdf","media_type":"application/pdf","url":"http://proxy:4130/attachments/matos/0199f0aa-0000-7000-8000-00000000000a/'"$pdf"'?X-Amz-Signature=sealed"}]'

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

run() {
  : >"$FAKE_CURL_ARGV"
  : >"$FAKE_CURL_CONFIG"
  status=0
  out="$("$here/read_document.sh" "$@" 2>"$work/err")" || status=$?
}

export FAKE_BODY='{"succeeded":true,"text":"devis.pdf, 1 page(s)\n45 jours"}'
run 2
check "the text of the document is printed" "devis.pdf, 1 page(s)
45 jours" "$out"
check "a reading succeeds" 0 "$status"
check "the proxy is asked for the document of that number" \
  "url = \"http://proxy:4130/documents/$pdf?part=1\"" \
  "$(grep '^url' "$FAKE_CURL_CONFIG")"
check "the token never reaches the command line" no \
  "$(grep -q tt_secret "$FAKE_CURL_ARGV" && echo yes || echo no)"
check "nothing is left in the logs" "" "$(cat "$work/err")"

run 2 3
check "a part can be asked for" yes \
  "$(grep -q 'part=3"' "$FAKE_CURL_CONFIG" && echo yes || echo no)"

FAKE_BODY='{"succeeded":false,"text":"The document was not read: 402."}' run 2
check "a refusal is printed as it was told" "The document was not read: 402." "$out"
check "a refusal fails" 1 "$status"

run 7
check "an unknown number fails" 1 "$status"
check "an unknown number is said" yes \
  "$([[ "$out" == *"there is no document 7"* ]] && echo yes || echo no)"
check "an unknown number asks nothing" "" "$(cat "$FAKE_CURL_ARGV")"

for wrong in "" 0 devis.pdf "1;id"; do
  run "$wrong"
  check "[$wrong] is not a number" 2 "$status"
done
run 2 last
check "a part must be a number" 2 "$status"

FAKE_STATUS=503 run 2
check "an unavailable service is said with its status" yes \
  "$([[ "$out" == *"answered 503"* && "$out" == *"Do not guess"* ]] && echo yes || echo no)"
FAKE_FAILS=1 run 2
check "a timeout is said" yes "$([[ "$out" == *"did not answer in time"* ]] && echo yes || echo no)"
FAKE_BODY='not json' run 2
check "an unreadable answer is said" yes "$([[ "$out" == *"unreadable"* ]] && echo yes || echo no)"
ATTACHMENTS="" run 1
check "without files the command says so" yes \
  "$([[ "$out" == *"no file is attached"* ]] && echo yes || echo no)"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "all document checks passed"
