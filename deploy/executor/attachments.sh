# shellcheck shell=bash
ATTACHMENTS_DIR="${ATTACHMENTS_DIR:-/workspace/.attachments}"
ATTACHMENT_FETCH_MAX_BYTES="${ATTACHMENT_FETCH_MAX_BYTES:-104857600}"
ATTACHMENT_FETCH_MAX_SECONDS="${ATTACHMENT_FETCH_MAX_SECONDS:-300}"
ATTACHMENT_TAB=$'\t'

attachments_list() {
  node -e '
    let raw = "";
    process.stdin.on("data", (chunk) => (raw += chunk));
    process.stdin.on("end", () => {
      const files = JSON.parse(raw);
      if (!Array.isArray(files)) process.exit(1);
      const lines = files.map((file, index) => {
        const name = typeof file.name === "string" ? file.name : "";
        const safe = name.replace(/[^A-Za-z0-9._-]/g, "_").slice(0, 100) || "file";
        const original = name.replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, 200);
        if (typeof file.url !== "string" || /[\r\n"\\]/.test(file.url)) return null;
        return `${index + 1}-${safe}\t${file.url}\t${original}`;
      });
      process.stdout.write(lines.filter(Boolean).join("\n") + "\n");
    });
  '
}

attachment_download() {
  local url="$1" target="$2"
  printf 'header = "Authorization: Bearer %s"\nurl = "%s"\n' "$MATOS_TASK_TOKEN" "$url" |
    curl --silent --show-error --fail --max-time "$ATTACHMENT_FETCH_MAX_SECONDS" \
      --max-filesize "$ATTACHMENT_FETCH_MAX_BYTES" -o "$target" -K - >/dev/null 2>&1
}

attachments_fetch() {
  local index="$ATTACHMENTS_DIR/INDEX.txt" listed saved url original
  [ -n "${ATTACHMENTS:-}" ] || return 0
  mkdir -p "$ATTACHMENTS_DIR" || return 0
  : >"$index"
  if ! listed="$(printf '%s' "$ATTACHMENTS" | attachments_list 2>/dev/null)"; then
    echo "the list of attachments is unreadable" >&2
    echo "the list of attachments is unreadable, no file was downloaded" >"$index"
    return 0
  fi
  while IFS="$ATTACHMENT_TAB" read -r saved url original; do
    [ -n "$saved" ] || continue
    if attachment_download "$url" "$ATTACHMENTS_DIR/$saved"; then
      printf '%s\t%s\tok\n' "$saved" "$original" >>"$index"
    else
      rm -f "$ATTACHMENTS_DIR/$saved"
      echo "attachment $saved was not downloaded" >&2
      printf '%s\t%s\tfailed\n' "$saved" "$original" >>"$index"
    fi
  done <<<"$listed"
  return 0
}
