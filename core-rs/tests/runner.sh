#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
contents="$tmp/Runner.app/Contents"
core="$contents/Resources/ns2dock-core"
runner="$contents/MacOS/Runner"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp ../app/Info.plist "$contents/Info.plist"
plutil -replace CFBundleExecutable -string Runner "$contents/Info.plist"
plutil -replace CFBundleIdentifier -string local.ns2dock.tests "$contents/Info.plist"
cp "${1:-target/release/ns2dock-core}" "$core"
swiftc -swift-version 5 -warnings-as-errors ../app/Sources/Models.swift \
  ../app/Sources/EngineRunner.swift tests/Runner.swift -o "$runner"
HOME="$tmp" "$runner"

# Only the temporary copy is replaced, never the production binary.
mv "$core" "$tmp/real-core"
HOME="$tmp" "$runner" --missing
cat >"$core" <<'FIXTURE'
#!/bin/sh
case "$5" in
  diagnostics)
    dd if=/dev/zero bs=65536 count=8 >&2 2>/dev/null
    printf '%s' '{"event":"done","written":1,"files":["/test"]}' ;;
  truncated) printf '%s\n' '{"event":"progress","pct":99}' ;;
  malformed) printf '%s\n' '{"event":"start"}' '{"event":"done","written":"oops"}' ;;
  cancel) printf '%s\n' '{"event":"start"}'; exec /bin/sleep 10 ;;
  *) exit 2 ;;
esac
FIXTURE
chmod +x "$core"
HOME="$tmp" "$runner" --fixture
