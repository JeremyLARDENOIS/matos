#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
failures=0

sourced="$(sed -n 's#^source "$(dirname "${BASH_SOURCE\[0\]}")/\(.*\)"$#\1#p' "$here/entrypoint.sh")"
[ -n "$sourced" ] || { echo "FAIL no sourced script was found in entrypoint.sh"; exit 1; }

for stage in $(awk '/^FROM/ { stage = $NF } /^COPY .*entrypoint.sh/ { print stage }' "$here/Dockerfile"); do
  copied="$(awk -v wanted="$stage" '/^FROM/ { stage = $NF } stage == wanted && /^COPY/' "$here/Dockerfile")"
  for script in $sourced; do
    if grep -q " $script /usr/local/bin/$script\$" <<<"$copied"; then
      echo "ok   $stage has $script"
    else
      echo "FAIL $stage lacks $script, which entrypoint.sh sources"
      failures=$((failures + 1))
    fi
  done
done

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "every image has the scripts of its entrypoint"
