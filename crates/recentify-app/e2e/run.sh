#!/bin/sh
# Recentify 앱 E2E 테스트. 합성 파일과 전용 수신 창만 쓴다. 손쉬운 사용 권한이 있는 터미널에서 실행한다.
# 실행 중 팝업과 테스트 창이 뜨고 클립보드를 잠깐 쓴다(끝나면 원래 내용으로 되돌아왔는지 해시로 확인).
set -e
cd "$(dirname "$0")"
ROOT=$(cd ../../.. && pwd)
mkdir -p build
swiftc -O -swift-version 5 receiver.swift -o build/receiver 2>/dev/null
swiftc -O -swift-version 5 pbstate.swift -o build/pbstate 2>/dev/null
clang -O2 -framework ApplicationServices keys.c -o build/keys
(cd "$ROOT" && cargo build -q --release -p recentify-app)
Recentify="$ROOT/target/release/recentify"

D=$(mktemp -d); F="$D/inbox"; mkdir -p "$F"
printf x > "$F/old.txt"; sleep 0.1
printf x > "$F/연구 자료.pdf"; sleep 0.1
printf x > "$F/a \"b\".png"
FRONT=$(osascript -e 'tell application "System Events" to get bundle identifier of first process whose frontmost is true' 2>/dev/null || true)

RECENTIFY_FOLDERS="$F" "$Recentify" 2>"$D/recentify.log" & RPID=$!
trap 'kill $RPID 2>/dev/null; wait $RPID 2>/dev/null; [ -n "$FRONT" ] && osascript -e "tell application id \"$FRONT\" to activate" >/dev/null 2>&1' EXIT
sleep 0.8
PASS=0; FAIL=0
check() { # 이름 기대값 실제값
  if [ "$2" = "$3" ]; then PASS=$((PASS+1)); echo "PASS $1"; else FAIL=$((FAIL+1)); echo "FAIL $1"; echo "  want: $2"; echo "  got:  $3"; fi
}
scenario() { # 이름 키... → 수신 창의 최종 내용을 출력
  name=$1; shift
  rm -f "$D/$name.txt"
  build/receiver "$D/$name.txt" 4 > "$D/$name.ready" & R=$!
  sleep 1.2
  build/keys hotkey >/dev/null; sleep 0.5
  build/keys pid $RPID "$@"
  wait $R 2>/dev/null || true
  if [ -f "$D/$name.txt" ]; then cat "$D/$name.txt"; else printf '앞[]뒤'; fi
}

sha() { build/pbstate | sed 's/.*sha=//'; }   # 변경 횟수는 붙여넣을 때마다 늘어나므로 내용 해시만 비교한다
PB0=$(sha)
check "A5 강조한 파일 하나를 커서 위치에" "앞[\"$F/연구 자료.pdf\"]뒤" "$(scenario one down return)"
check "A4 표시한 순서대로 여러 개(역순 선택, 따옴표 이스케이프)" "앞[\"$F/연구 자료.pdf\" \"$F/a \\\"b\\\".png\"]뒤" "$(scenario multi down tab up up tab return)"
check "표시한 행에서 Tab을 다시 눌러 표시 해제" "앞[\"$F/연구 자료.pdf\"]뒤" "$(scenario unmark down tab up up tab up tab return)"
check "⌘T 추가된 날짜 기준에서도 같은 첫 파일" "앞[\"$F/a \\\"b\\\".png\"]뒤" "$(scenario sort cmd-t return)"
check "A5 Esc는 아무것도 넣지 않음" "앞[]뒤" "$(scenario cancel down esc)"
sleep 0.6
check "넣은 뒤 클립보드가 원래 내용으로" "$PB0" "$(sha)"

# ⌘C(파일로)와 ⌘⇧C(경로 글자만)는 넣지 않고 클립보드에 남긴다. 검증 뒤 원래 클립보드는 되돌릴 수 없으므로 이 항목은 RECENTIFY_E2E_COPY=1일 때만 돈다.
if [ "$RECENTIFY_E2E_COPY" = 1 ]; then
  check "⌘C는 입력창을 바꾸지 않음" "앞[]뒤" "$(scenario copy cmd-c)"
  check "⌘C는 파일 주소 하나를 클립보드에 남김" "1" "$(build/pbstate files)"
  check "⌘C는 경로 글자도 함께 남김" "\"$F/a \\\"b\\\".png\"" "$(build/pbstate string)"
  check "⌘⇧C는 입력창을 바꾸지 않음" "앞[]뒤" "$(scenario copypath cmd-shift-c)"
  check "⌘⇧C는 파일 주소를 남기지 않음" "0" "$(build/pbstate files)"
  check "⌘⇧C는 경로 글자를 남김" "\"$F/a \\\"b\\\".png\"" "$(build/pbstate string)"
fi
echo "passed=$PASS failed=$FAIL"
[ $FAIL = 0 ]
