#!/bin/zsh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
APP_NAME="NS2RomTool"
APP_BUNDLE="${ROOT}/${APP_NAME}.app"
INSTALL_PATH="/Applications/${APP_NAME}.app"
SDK="$(xcrun --show-sdk-path)"

echo "==> 1. 清理旧产物"
rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

echo "==> 2. 生成应用图标 AppIcon.icns"
swift "${ROOT}/app/make_icon.swift" "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"

echo "==> 3. 编译原生 SwiftUI 应用 (arm64)"
swiftc \
  -O \
  -swift-version 5 \
  -target arm64-apple-macosx14.0 \
  -sdk "${SDK}" \
  -framework SwiftUI \
  -framework AppKit \
  -framework UniformTypeIdentifiers \
  "${ROOT}/app/Sources/Models.swift" \
  "${ROOT}/app/Sources/EngineRunner.swift" \
  "${ROOT}/app/Sources/AppState.swift" \
  "${ROOT}/app/Sources/Views.swift" \
  "${ROOT}/app/Sources/NS2RomToolApp.swift" \
  -o "${APP_BUNDLE}/Contents/MacOS/${APP_NAME}"

echo "==> 4. 拷贝元数据与核心引擎"
cp "${ROOT}/app/Info.plist" "${APP_BUNDLE}/Contents/Info.plist"
cp "${ROOT}/core/ns2_rom_tool.py" "${APP_BUNDLE}/Contents/Resources/ns2_rom_tool.py"
cp "${ROOT}/core/store_zh_cn.json" "${APP_BUNDLE}/Contents/Resources/store_zh_cn.json"
chmod +x "${APP_BUNDLE}/Contents/Resources/ns2_rom_tool.py"

echo "==> 5. 本地签名并安装到 /Applications"
codesign --force --deep --sign - "${APP_BUNDLE}"
rm -rf "${INSTALL_PATH}"
cp -R "${APP_BUNDLE}" "${INSTALL_PATH}"
codesign --verify --deep --strict "${INSTALL_PATH}"

echo "✅ 编译并安装完成：${INSTALL_PATH}"
