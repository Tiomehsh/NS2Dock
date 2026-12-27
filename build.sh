#!/bin/zsh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
APP_NAME="NS2Dock"
APP_BUNDLE="${ROOT}/${APP_NAME}.app"
INSTALL_PATH="/Applications/${APP_NAME}.app"
INSTALL=1

usage() {
  echo "Usage: ./build.sh [--no-install | --rust-preview]"
}
if (( $# > 1 )); then usage >&2; exit 2; fi
case "${1:-}" in
  "") ;;
  --no-install) INSTALL=0 ;;
  --rust-preview)
    INSTALL=0
    APP_BUNDLE="${ROOT}/app/.build/preview/${APP_NAME}.app"
    ;;
  --help|-h) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
SDK="$(xcrun --sdk macosx --show-sdk-path)"
TARGET=aarch64-apple-darwin
mkdir -p "${APP_BUNDLE:h}"
STAGE="$(mktemp -d "${APP_BUNDLE:h}/.ns2dock-build.XXXXXX")"
BUNDLE="${STAGE}/${APP_NAME}.app"
CONTENTS="${BUNDLE}/Contents"
CORE="${CONTENTS}/Resources/ns2dock-core"

# Keep the previous app intact until compilation and signature checks pass.
cleanup() {
  if [[ ! -e "${STAGE}/previous.app" ]]; then rm -rf "${STAGE}"; fi
  if [[ -n "${INSTALL_STAGE:-}" && ! -e "${INSTALL_STAGE}/previous.app" ]]; then
    rm -rf "${INSTALL_STAGE}"
  fi
}
INSTALL_STAGE=""
trap cleanup EXIT

publish() {
  local source_app="$1" destination="$2" previous="${1:h}/previous.app"
  if [[ -e "$destination" || -L "$destination" ]]; then
    if [[ -L "$destination" || ! -d "$destination" || -e "$destination/Contents/Resources/prod.keys" ]]; then
      echo "拒绝替换非应用、符号链接或含有 prod.keys 的目标 $destination" >&2
      return 1
    fi
    local bundle_id
    bundle_id="$(plutil -extract CFBundleIdentifier raw "$destination/Contents/Info.plist")"
    [[ "$bundle_id" == "com.tiome.ns2romtool" ]] || { echo "目标不是 NS2Dock 应用" >&2; return 1; }
    mv "$destination" "$previous"
  fi
  if ! mv "$source_app" "$destination"; then
    if [[ -e "$previous" ]]; then mv "$previous" "$destination"; fi
    return 1
  fi
  if [[ -e "$previous" ]]; then rm -rf "$previous"; fi
}

echo "==> 1. 编译 Rust 引擎 (arm64)"
(
  cd "${ROOT}/core-rs"
  # Encoded flags preserve paths containing spaces.
  flags=("--remap-path-prefix=${HOME}=/build" "--remap-path-prefix=${ROOT}=/src" "-Cstrip=symbols")
  if [[ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then
    flags=("$CARGO_ENCODED_RUSTFLAGS" "${flags[@]}")
  elif [[ -n "${RUSTFLAGS:-}" ]]; then
    flags=(${=RUSTFLAGS} "${flags[@]}")
  fi
  export CARGO_ENCODED_RUSTFLAGS="${(pj:\x1f:)flags}"
  cargo build --locked --release --target "$TARGET" --target-dir target
)

mkdir -p "${CONTENTS}/MacOS" "${CONTENTS}/Resources"
echo "==> 2. 生成应用图标"
swift -warnings-as-errors "${ROOT}/app/make_icon.swift" "${CONTENTS}/Resources/AppIcon.icns"

echo "==> 3. 编译 SwiftUI 应用 (arm64)"
swiftc \
  -O -warnings-as-errors -swift-version 5 \
  -file-prefix-map "${ROOT}=/src" \
  -target arm64-apple-macosx14.0 -sdk "${SDK}" \
  -framework SwiftUI -framework AppKit -framework UniformTypeIdentifiers \
  -framework AVKit -framework AVFoundation -framework ImageIO \
  "${ROOT}/app/Sources/Models.swift" \
  "${ROOT}/app/Sources/EngineRunner.swift" \
  "${ROOT}/app/Sources/AppState.swift" \
  "${ROOT}/app/Sources/Views.swift" \
  "${ROOT}/app/Sources/AlbumView.swift" \
  "${ROOT}/app/Sources/NS2DockApp.swift" \
  -o "${CONTENTS}/MacOS/${APP_NAME}"

echo "==> 4. 复制资源并验证签名"
cp "${ROOT}/app/Info.plist" "${CONTENTS}/Info.plist"
plutil -lint "${CONTENTS}/Info.plist"
install -m 644 "${ROOT}/core/store_zh_cn.json" "${CONTENTS}/Resources/store_zh_cn.json"
install -m 755 "${ROOT}/core-rs/target/${TARGET}/release/ns2dock-core" "${CORE}"
codesign --force --sign - "${CORE}"
codesign --force --sign - "${BUNDLE}"
codesign --verify --deep --strict "${BUNDLE}"
publish "${BUNDLE}" "${APP_BUNDLE}"
echo "已构建 ${APP_BUNDLE}"

if (( INSTALL )); then
  echo "==> 5. 安装到 /Applications"
  INSTALL_STAGE="$(mktemp -d "${INSTALL_PATH:h}/.ns2dock-install.XXXXXX")"
  ditto "${APP_BUNDLE}" "${INSTALL_STAGE}/${APP_NAME}.app"
  codesign --verify --deep --strict "${INSTALL_STAGE}/${APP_NAME}.app"
  publish "${INSTALL_STAGE}/${APP_NAME}.app" "${INSTALL_PATH}"
  echo "已安装 ${INSTALL_PATH}"
fi
