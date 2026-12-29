#!/usr/bin/env bash
set -uo pipefail

READ_DOCUMENT_MAX_SECONDS="${READ_DOCUMENT_MAX_SECONDS:-330}"

give_up() {
  echo "The document was not read: $1. Do not guess its content: say in your summary that you could not read it and why."
  exit 1
}

usage() {
  echo "usage: read_document <number> [part]"
  exit 2
}

document_url() {
  node -e '
    const [number, part] = process.argv.slice(1).map(Number);
    let raw = "";
    process.stdin.on("data", (chunk) => (raw += chunk));
    process.stdin.on("end", () => {
      const file = JSON.parse(raw)[number - 1];
      const found = /^(https?:\/\/[^\s"\\]+?)\/attachments\/(?:[^?\s"\\]*\/)?([0-9a-f-]{36})(?:\?|$)/.exec(file.url);
      if (!found) process.exit(1);
      process.stdout.write(`${found[1]}/documents/${found[2]}?part=${part}`);
    });
  ' "$1" "$2"
}

told() {
  node -e '
    process.on("uncaughtException", () => process.exit(3));
    let raw = "";
    process.stdin.on("data", (chunk) => (raw += chunk));
    process.stdin.on("end", () => {
      const answer = JSON.parse(raw);
      if (typeof answer.text !== "string") process.exit(3);
      process.stdout.write(answer.text + "\n");
      process.exitCode = answer.succeeded === true ? 0 : 1;
    });
  '
}

number="${1:-}"
part="${2:-1}"
[[ $# -le 2 && "$number" =~ ^[1-9][0-9]{0,3}$ && "$part" =~ ^[1-9][0-9]{0,5}$ ]] || usage
[ -n "${ATTACHMENTS:-}" ] || give_up "no file is attached"
url="$(printf '%s' "$ATTACHMENTS" | document_url "$number" "$part" 2>/dev/null)" ||
  give_up "there is no document $number"

body="$(mktemp /tmp/read-document.XXXXXX)" || give_up "no temporary file could be created"
trap 'rm -f "$body"' EXIT
status="$(
  printf 'header = "Authorization: Bearer %s"\nurl = "%s"\n' "${MATOS_TASK_TOKEN:-}" "$url" |
    curl --silent --max-time "$READ_DOCUMENT_MAX_SECONDS" -o "$body" -w '%{http_code}' -K - 2>/dev/null
)" || status=000
case "$status" in
  200) ;;
  000) give_up "the reading service did not answer in time, try once more" ;;
  *) give_up "the reading service answered $status" ;;
esac
told <"$body" 2>/dev/null
result=$?
[ "$result" -le 1 ] || give_up "the answer of the reading service is unreadable"
exit "$result"
