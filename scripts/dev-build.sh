#!/bin/sh
# 개발용 빌드. 앱 꾸러미(target/Recentify.app)를 만들고 이 Mac의 개발용 인증서로 서명한다.
# 서명하지 않은 빌드는 다시 빌드할 때마다 macOS가 다른 프로그램으로 보아 손쉬운 사용 권한을 다시 줘야 한다.
# 인증서가 없으면 임시 서명 그대로 둔다. 다른 인증서를 쓰려면 RECENTIFY_DEV_IDENTITY에 이름이나 해시를 넣는다.
# 실행: open target/Recentify.app
set -eu
cd "$(dirname "$0")/.."
RECENTIFY_SIGN_IDENTITY= ./scripts/bundle.sh
identity="${RECENTIFY_DEV_IDENTITY:-$(security find-identity -v -p codesigning 2>/dev/null | awk '/Apple Development/ {print $2; exit}')}"
if [ -n "$identity" ]; then
    codesign --force --sign "$identity" target/Recentify.app
    codesign --verify --strict target/Recentify.app
    echo "signed: target/Recentify.app"
else
    echo "no development certificate found; the bundle keeps its ad-hoc signature" >&2
fi
