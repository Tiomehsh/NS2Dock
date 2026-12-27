#!/bin/zsh
# Build without installing anything, then test that exact signed engine.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"

(
  cd core-rs
  cargo fmt --check
  cargo clippy --all-targets --release --locked -- -D warnings
  cargo test --release --locked --bin ns2dock-core
)

./build.sh --no-install
bundle="$PWD/NS2Dock.app"
contents="$bundle/Contents"
export NS2DOCK_TEST_CORE="$contents/Resources/ns2dock-core"
codesign --verify --strict --deep "$bundle"
codesign --verify --strict "$NS2DOCK_TEST_CORE"
cmp "$contents/Resources/store_zh_cn.json" core/store_zh_cn.json
plutil -lint "$contents/Info.plist"
for key in CFBundleName CFBundleDisplayName CFBundleExecutable; do
  [[ "$(plutil -extract "$key" raw "$contents/Info.plist")" == NS2Dock ]]
done
[[ "$(plutil -extract CFBundleIdentifier raw "$contents/Info.plist")" == com.tiome.ns2romtool ]]
for bin in "$contents/MacOS/NS2Dock" "$NS2DOCK_TEST_CORE"; do
  [[ "$(lipo -archs "$bin")" == arm64 ]]
  otool -L "$bin" | awk 'NR > 1 && $1 !~ /^\/(System\/Library|usr\/lib)\// {print "Unexpected dependency", $1; exit 1}'
  if LC_ALL=C grep -aqF "$HOME/" "$bin"; then
    echo "Build machine home path embedded in $bin" >&2
    exit 1
  fi
done

cd core-rs
tmp="$(mktemp -d)"
trap 'rm -f "$tmp/decode"; rmdir "$tmp"' EXIT
export NS2DOCK_TEST_DECODER="$tmp/decode"
swiftc -swift-version 5 -warnings-as-errors ../app/Sources/Models.swift \
  tests/Decode.swift -o "$NS2DOCK_TEST_DECODER"
cargo test --release --locked --test contract -- --nocapture
sh tests/runner.sh "$NS2DOCK_TEST_CORE"
echo "NS2Dock release checks passed"
