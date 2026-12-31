#!/bin/sh
# Recentify.app을 만든다. 결과: target/Recentify.app (RECENTIFY_APP으로 다른 자리를 정할 수 있다)
# 실행하거나 설치하지 않는다. 기본은 임시(ad-hoc) 서명이므로 다시 빌드하면 macOS가 다른 앱으로 보고
# 손쉬운 사용 권한을 다시 요청한다. 배포용은 scripts/release.sh가 RECENTIFY_SIGN_IDENTITY에
# Developer ID 인증서 이름을 넣어 이 스크립트를 부른다(하드닝 런타임, 시각 도장 포함).
set -e
cd "$(dirname "$0")/.."
cargo build --release -p recentify-app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/recentify-app/Cargo.toml | head -1)
APP=${RECENTIFY_APP:-target/Recentify.app}
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/recentify "$APP/Contents/MacOS/recentify"
cp assets/icon/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Recentify</string>
  <key>CFBundleDisplayName</key><string>Recentify</string>
  <key>CFBundleIdentifier</key><string>app.recentify.Recentify</string>
  <key>CFBundleExecutable</key><string>recentify</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
if [ -n "$RECENTIFY_SIGN_IDENTITY" ]; then
  codesign --force --options runtime --timestamp --sign "$RECENTIFY_SIGN_IDENTITY" "$APP"
else
  codesign --force --sign - "$APP" 2>/dev/null
fi
plutil -lint "$APP/Contents/Info.plist" >/dev/null
codesign --verify --strict "$APP"
echo "$APP ($(du -sh "$APP" | cut -f1), version $VERSION)"
