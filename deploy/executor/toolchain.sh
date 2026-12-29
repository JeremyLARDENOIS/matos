# shellcheck shell=bash
TOOLCHAIN_IMAGE_HOME="${RUSTUP_HOME:-/usr/local/rustup}"

toolchain_json() {
  printf '%s' "$1" | guard_json
}

toolchain_prepare() {
  local image_home="${TOOLCHAIN_IMAGE_HOME}" home="${TOOLCHAIN_HOME:-$HOME/.rustup}" dir name first=""
  [ -d "$image_home/toolchains" ] || return 0
  mkdir -p "$home/toolchains"
  for dir in "$image_home"/toolchains/*; do
    [ -e "$dir" ] || continue
    name="$(basename "$dir")"
    first="${first:-$name}"
    [ -e "$home/toolchains/$name" ] || ln -s "$dir" "$home/toolchains/$name"
  done
  if [ ! -f "$home/settings.toml" ]; then
    if [ -f "$image_home/settings.toml" ]; then
      cp "$image_home/settings.toml" "$home/settings.toml"
    elif [ -n "$first" ]; then
      printf 'version = "12"\ndefault_toolchain = "%s"\nprofile = "minimal"\n' "$first" >"$home/settings.toml"
    fi
  fi
  export RUSTUP_HOME="$home"
}

toolchain_pin_of() {
  local dir="$1" file
  for file in rust-toolchain rust-toolchain.toml; do
    [ -f "$dir/$file" ] || continue
    awk '
      /^[[:space:]]*channel[[:space:]]*=/ {
        sub(/^[^=]*=[[:space:]]*/, "")
        sub(/#.*$/, "")
        gsub(/["\047[:space:]]/, "")
        print
        exit
      }
      /^[[:space:]]*\[/ { toml = 1 }
      !toml && /^[[:space:]]*[A-Za-z0-9._-]+[[:space:]]*$/ {
        gsub(/[[:space:]]/, "")
        print
        exit
      }
    ' "$dir/$file"
    return 0
  done
}

toolchain_pins() {
  local dir pin
  for dir in "$COMPANION_WORKSPACE/repo" "$COMPANION_WORKSPACE"/*/; do
    dir="${dir%/}"
    [ -d "$dir" ] || continue
    pin="$(toolchain_pin_of "$dir")"
    [ -n "$pin" ] || continue
    [[ "$pin" =~ ^[A-Za-z0-9._-]+$ ]] || continue
    case "$pin" in -*) continue ;; esac
    printf '%s\n' "$pin"
  done | awk '!seen[$0]++'
}

toolchain_in_image() {
  local channel="$1" dir name
  for dir in "$TOOLCHAIN_IMAGE_HOME"/toolchains/*; do
    [ -e "$dir" ] || continue
    name="$(basename "$dir")"
    case "$name" in "$channel" | "$channel"-*) return 0 ;; esac
  done
  return 1
}

toolchain_install() {
  local channel out status reason
  while IFS= read -r channel; do
    [ -n "$channel" ] || continue
    toolchain_in_image "$channel" && continue
    out="$(mktemp /tmp/toolchain.XXXXXX)"
    if rustup toolchain install "$channel" --profile minimal --no-self-update >"$out" 2>&1; then
      printf '{"type":"matos","event":"toolchain","channel":"%s","installed":true}\n' "$(toolchain_json "$channel")"
    else
      status=$?
      reason="$(grep -v '^[[:space:]]*$' "$out" | tail -n 1 | cut -c1-300)"
      reason="${reason:-rustup exited with status $status}"
      printf '{"type":"matos","event":"toolchain","channel":"%s","installed":false,"reason":"%s"}\n' \
        "$(toolchain_json "$channel")" "$(toolchain_json "$reason")"
    fi
    rm -f "$out"
  done < <(toolchain_pins)
}

toolchain_setup() {
  toolchain_prepare
  toolchain_install
}

path_dependencies_in() {
  awk '
    /^[[:space:]]*\[/ {
      header = $0
      active = header ~ /dependencies/ || header ~ /^[[:space:]]*\[(patch|replace)/
      next
    }
    active {
      line = $0
      if (line ~ /^[[:space:]]*#/) next
      sub(/[[:space:]]+#.*$/, "", line)
      while (match(line, /path[[:space:]]*=[[:space:]]*"[^"]*"/)) {
        value = substr(line, RSTART, RLENGTH)
        sub(/^[^"]*"/, "", value)
        sub(/"$/, "", value)
        print value
        line = substr(line, RSTART + RLENGTH)
      }
    }
  ' "$1"
}

path_dependency_normalize() {
  local path="$1" part out=() joined=""
  local IFS=/
  for part in $path; do
    case "$part" in
      "" | .) ;;
      ..) [ "${#out[@]}" -gt 0 ] && unset 'out[${#out[@]}-1]' ;;
      *) out+=("$part") ;;
    esac
  done
  for part in "${out[@]}"; do
    joined="$joined/$part"
  done
  printf '%s\n' "${joined:-/}"
}

path_dependencies_missing() {
  local checkout="$COMPANION_WORKSPACE/repo" manifest declared resolved
  [ -d "$checkout" ] || return 0
  while IFS= read -r -d '' manifest; do
    while IFS= read -r declared; do
      [ -n "$declared" ] || continue
      case "$declared" in
        /*) resolved="$(path_dependency_normalize "$declared")" ;;
        *) resolved="$(path_dependency_normalize "$(dirname "$manifest")/$declared")" ;;
      esac
      case "$resolved/" in "$checkout"/*) continue ;; esac
      case "$declared" in
        /*) printf '%s\n' "$declared" ;;
        *) [ -e "$resolved" ] || printf '%s\n' "$declared" ;;
      esac
    done < <(path_dependencies_in "$manifest")
  done < <(find "$checkout" \( -name .git -o -name target -o -name node_modules \) -prune -o -name Cargo.toml -type f -print0 | LC_ALL=C sort -z) |
    awk '!seen[$0]++'
}

path_dependencies_report() {
  local missing="" path
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    missing="${missing:+$missing,}\"$(toolchain_json "$path")\""
  done < <(path_dependencies_missing)
  [ -z "$missing" ] || printf '{"type":"matos","event":"path_dependencies","missing":[%s]}\n' "$missing"
}
