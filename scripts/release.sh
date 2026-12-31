#!/bin/sh
# 배포용 Recentify.app을 만든다: Developer ID 서명 → Apple 공증 → 공증 표 붙이기 → zip과 dmg.
# 결과: target/dist/Recentify.app, target/dist/Recentify-<버전>-<아키텍처>.zip, 같은 이름의 .dmg 와 그 SHA-256.
# dmg는 열어서 앱을 Applications로 끌어다 놓는 디스크 이미지다. 내려받는 사람에게는 이것을 준다.
# 같은 dmg를 target/dist/Recentify.dmg 로도 둔다. 릴리스에 이 이름으로 올리면 버전이 바뀌어도
# 사이트의 다운로드 단추(releases/latest/download/Recentify.dmg)가 그대로 최신 파일을 받는다.
# 올리거나 공개하지 않는다(GitHub 릴리스는 따로 한다). Apple에 보내는 것은 공증받을 앱 묶음과 디스크 이미지뿐이다.
#
# 한 번만 준비할 것
#   1. Xcode › Settings › Accounts › 내 팀 › Manage Certificates › + › "Developer ID Application"
#   2. account.apple.com › 로그인 및 보안 › 앱 암호에서 암호를 하나 만든 뒤, 키체인에 저장:
#        xcrun notarytool store-credentials recentify-notary
#      (Apple ID, 팀 ID, 방금 만든 앱 암호를 차례로 묻는다. 암호는 키체인에만 남는다.)
#
# 환경 변수
#   RECENTIFY_SIGN_IDENTITY   인증서 이름. Developer ID 인증서가 하나면 알아서 찾는다.
#   RECENTIFY_NOTARY_PROFILE  키체인에 저장한 이름. 기본 recentify-notary.
set -e
cd "$(dirname "$0")/.."
PROFILE=${RECENTIFY_NOTARY_PROFILE:-recentify-notary}

if [ -z "$RECENTIFY_SIGN_IDENTITY" ]; then
  FOUND=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p')
  COUNT=$(printf '%s\n' "$FOUND" | grep -c . || true)
  if [ "$COUNT" = 0 ]; then
    echo "Developer ID Application 인증서가 키체인에 없습니다. 이 파일 위쪽의 준비 1번을 먼저 합니다." >&2
    exit 1
  fi
  if [ "$COUNT" != 1 ]; then
    echo "Developer ID Application 인증서가 여러 개입니다. RECENTIFY_SIGN_IDENTITY에 쓸 이름을 넣습니다:" >&2
    printf '%s\n' "$FOUND" | sed 's/^/  /' >&2
    exit 1
  fi
  RECENTIFY_SIGN_IDENTITY=$FOUND
fi
export RECENTIFY_SIGN_IDENTITY
if ! xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null 2>&1; then
  echo "공증용 로그인 정보($PROFILE)를 쓸 수 없습니다. 이 파일 위쪽의 준비 2번을 먼저 합니다." >&2
  exit 1
fi

# 개발하며 쓰는 target/Recentify.app(개발용 서명)을 덮어쓰지 않도록 배포용은 따로 만든다.
OUT=target/dist
APP=$OUT/Recentify.app
mkdir -p "$OUT"
RECENTIFY_APP=$APP sh scripts/bundle.sh
VERSION=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")
ARCH=$(lipo -archs "$APP/Contents/MacOS/recentify" | tr ' ' '-')
ZIP="$OUT/Recentify-$VERSION-$ARCH.zip"
DMG="$OUT/Recentify-$VERSION-$ARCH.dmg"
STAGE="$OUT/dmg"
rm -f "$ZIP" "$DMG"
rm -rf "$STAGE"

# 공증: zip으로 보내고, 통과하면 표를 앱에 붙인 뒤 배포용 zip을 다시 만든다(붙인 표가 들어가도록).
ditto -c -k --keepParent "$APP" "$ZIP"
xcrun notarytool submit "$ZIP" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$APP"
rm -f "$ZIP"
ditto -c -k --keepParent "$APP" "$ZIP"

# 내려받은 사람의 맥이 하는 검사와 같은 검사.
codesign --verify --strict --deep "$APP"
spctl --assess --type execute --verbose=2 "$APP"

# 디스크 이미지: 공증 표가 붙은 앱과 Applications로 가는 바로가기를 담는다. 이미지도 서명하고 공증받아 표를 붙인다.
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/Recentify.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname Recentify -srcfolder "$STAGE" -format UDZO -ov "$DMG"
rm -rf "$STAGE"
codesign --sign "$RECENTIFY_SIGN_IDENTITY" --timestamp "$DMG"
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
cp "$DMG" "$OUT/Recentify.dmg"

echo "$ZIP"
shasum -a 256 "$ZIP"
echo "$DMG"
shasum -a 256 "$DMG"
echo "$OUT/Recentify.dmg"
