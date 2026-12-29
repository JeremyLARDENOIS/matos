#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d /tmp/toolchain-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT

export COMPANION_WORKSPACE="$work/workspace"
export HOME="$work/home"
export RUSTUP_HOME="$work/image"
mkdir -p "$COMPANION_WORKSPACE/repo" "$HOME" "$RUSTUP_HOME/toolchains/1.97.1-x86_64-unknown-linux-gnu" "$work/bin"
printf 'version = "12"\ndefault_toolchain = "1.97.1-x86_64-unknown-linux-gnu"\n' >"$RUSTUP_HOME/settings.toml"

source "$here/guard.sh"
source "$here/toolchain.sh"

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

calls="$work/calls"
cat >"$work/bin/rustup" <<STUB
#!/usr/bin/env bash
echo "\$*" >>"$calls"
if [ -n "\${RUSTUP_STUB_FAIL:-}" ]; then
  echo "info: syncing channel updates"
  echo "error: could not download \$3" >&2
  exit 1
fi
STUB
chmod +x "$work/bin/rustup"
export PATH="$work/bin:$PATH"

repo="$COMPANION_WORKSPACE/repo"
reset_pin() {
  rm -f "$repo/rust-toolchain" "$repo/rust-toolchain.toml" "$calls"
  rm -rf "$COMPANION_WORKSPACE/sdk"
}
called() {
  [ -f "$calls" ] && cat "$calls" || true
}

reset_pin
check "no pin installs nothing" "" "$(toolchain_install)$(called)"

printf '[toolchain]\nchannel = "1.97.1"\n' >"$repo/rust-toolchain.toml"
check "a pin equal to the image toolchain installs nothing" "" "$(toolchain_install)$(called)"

printf '[toolchain]\nchannel = "stable"\n' >"$repo/rust-toolchain.toml"
check "the stable channel is installed, the image only has a numbered toolchain" \
  'toolchain install stable --profile minimal --no-self-update' "$(toolchain_install >/dev/null; called)"

reset_pin
printf '[toolchain]\nchannel = "1.99.0" # keep in sync with CI\n' >"$repo/rust-toolchain.toml"
check "a trailing comment does not hide the pin" \
  'toolchain install 1.99.0 --profile minimal --no-self-update' "$(toolchain_install >/dev/null; called)"

reset_pin
printf '1.98.2\n' >"$repo/rust-toolchain"
printf '[toolchain]\nchannel = "1.99.0"\n' >"$repo/rust-toolchain.toml"
check "the legacy file wins like in rustup" \
  'toolchain install 1.98.2 --profile minimal --no-self-update' "$(toolchain_install >/dev/null; called)"

reset_pin

printf '[toolchain]\nchannel = "1.99.0"\ncomponents = ["rustfmt"]\n' >"$repo/rust-toolchain.toml"
marker="$(toolchain_install)"
check "a pin the image lacks is installed minimal" "toolchain install 1.99.0 --profile minimal --no-self-update" "$(called)"
check "the marker says installed" '{"type":"matos","event":"toolchain","channel":"1.99.0","installed":true}' "$marker"

rm -f "$calls"
marker="$(RUSTUP_STUB_FAIL=1 toolchain_install)"
check "a failed install says why" \
  '{"type":"matos","event":"toolchain","channel":"1.99.0","installed":false,"reason":"error: could not download 1.99.0"}' "$marker"

rm -f "$repo/rust-toolchain.toml" "$calls"
printf '1.98.2\n' >"$repo/rust-toolchain"
toolchain_install >/dev/null
check "the legacy file is read" "toolchain install 1.98.2 --profile minimal --no-self-update" "$(called)"

reset_pin
mkdir -p "$COMPANION_WORKSPACE/sdk"
printf '[toolchain]\nchannel = "nightly-2026-01-01"\n' >"$COMPANION_WORKSPACE/sdk/rust-toolchain.toml"
toolchain_install >/dev/null
check "a companion pin is installed" "toolchain install nightly-2026-01-01 --profile minimal --no-self-update" "$(called)"

reset_pin
printf '[toolchain]\nchannel = "--evil"\n' >"$repo/rust-toolchain.toml"
check "an option-like pin is ignored" "" "$(toolchain_install)$(called)"

reset_pin
toolchain_prepare
check "the rustup home moves under HOME" "$HOME/.rustup" "$RUSTUP_HOME"
check "the image toolchain is linked" "$work/image/toolchains/1.97.1-x86_64-unknown-linux-gnu" \
  "$(readlink "$HOME/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu")"
check "the default toolchain is the image one" 'default_toolchain = "1.97.1-x86_64-unknown-linux-gnu"' \
  "$(grep default_toolchain "$HOME/.rustup/settings.toml")"
check "the image home is untouched" "2" "$(ls "$work/image" | wc -l | tr -d ' ')"

export RUSTUP_HOME="$work/image"
rm -rf "$HOME/.rustup" "$work/image/settings.toml"
toolchain_prepare
check "a settings file is made when the image has none" 'default_toolchain = "1.97.1-x86_64-unknown-linux-gnu"' \
  "$(grep default_toolchain "$HOME/.rustup/settings.toml")"

mkdir -p "$repo/crates/a" "$COMPANION_WORKSPACE/sdk"
cat >"$repo/Cargo.toml" <<'TOML'
[workspace]
members = ["crates/a"]

[workspace.dependencies]
sdk = { path = "../sdk" }
inner = { path = "crates/a" }
abs = { path = "/opt/x" }

[patch.crates-io]
gone = { path = "../y" }
# old = { path = "../commented" }
kept = { path = "../y" } # trailing note with path = "../note"
TOML
cat >"$repo/crates/a/Cargo.toml" <<'TOML'
[package]
name = "a"

[lib]
path = "src/lib.rs"

[dependencies]
sdk = { workspace = true }
other = { path = "../../../z" }

[dev-dependencies.late]
path = "../../../late"
TOML
check "a companion sibling is fine, the others are listed" \
  '{"type":"matos","event":"path_dependencies","missing":["/opt/x","../y","../../../z","../../../late"]}' \
  "$(path_dependencies_report)"

mkdir -p "$COMPANION_WORKSPACE/z" "$COMPANION_WORKSPACE/late" "$COMPANION_WORKSPACE/y"
check "the paths of present companions are not listed" \
  '{"type":"matos","event":"path_dependencies","missing":["/opt/x"]}' "$(path_dependencies_report)"

rm -rf "$repo/Cargo.toml" "$repo/crates"
check "no manifest, no marker" "" "$(path_dependencies_report)"

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)"
  exit 1
fi
echo "all toolchain checks passed"
