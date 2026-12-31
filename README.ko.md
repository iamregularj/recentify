# Recentify

[![English](https://img.shields.io/badge/English-8c877d)](README.md) [![한국어](https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-e04a1b)](README.ko.md) [![日本語](https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-8c877d)](README.ja.md)

폴더만 정해 두면, 방금 생긴 파일을 단축키 한 번으로 프롬프트에 넣는 macOS 도구입니다.

[![Download for macOS](https://img.shields.io/badge/Download%20for%20macOS-161614?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg) [![Website & demo](https://img.shields.io/badge/Website%20%26%20demo-e04a1b?style=for-the-badge)](https://iamregularj.github.io/recentify/?lang=ko)

다운로드, 데스크톱, 프로젝트 폴더처럼 지켜볼 폴더를 고릅니다. `⌥R`을 누르면 그 폴더들의 최근 파일이 한 목록에 뜨고, `↩`를 누르면 쓰던 자리에 들어갑니다. Claude Code, Codex 같은 코딩 에이전트는 물론 글을 입력할 수 있는 앱이면 어디서나 됩니다.

- **볼 폴더는 내가 정합니다.** 프로젝트 폴더, 받은 파일 폴더, 에이전트가 결과물을 쓰는 폴더까지 원하는 만큼 추가하고, 하위 폴더를 포함하거나 `node_modules` 같은 폴더를 제외합니다. 폴더는 9개 그룹까지 나눌 수 있습니다.
- **받는 앱에 맞게 들어갑니다.** 터미널에는 경로로, 메신저·메일·채팅 웹에는 첨부 파일로 들어갑니다.
- **여러 파일을 한 번에.** `tab`으로 표시해 함께 넣습니다.
- **클립보드는 그대로.** 넣은 뒤 원래 복사해 둔 내용을 되돌립니다.
- **내 Mac 안에서만.** 네트워크를 쓰지 않고, 파일을 바꾸지 않고, 프롬프트를 대신 보내지 않습니다.

## 설치

1. [Recentify.dmg](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg)를 내려받아 엽니다.
2. Recentify를 응용 프로그램 폴더로 끌어다 놓고 켭니다.
3. 처음 켜면 macOS가 **손쉬운 사용** 권한을 묻습니다. **시스템 설정 열기**를 눌러 Recentify를 켭니다.

이 권한이 없으면 `↩`로 넣을 수 없고, `⌘C` 복사는 됩니다. Apple Silicon Mac이 필요하고, macOS 26에서 확인했습니다.

## 키

| 키 | 동작 |
|---|---|
| `⌥R` | 팝업 열기 |
| 글자 입력 | 파일 이름으로 검색 |
| `↩` | 쓰던 자리에 넣기 |
| `tab` | 파일 표시(여러 개 넣기) |
| `⌘1` ~ `⌘9` | 폴더 그룹 바꾸기 |
| `⌘C` | 파일로 복사(`⌘⇧C`는 경로 글자만 복사) |
| `⌘↩` | 파일 열기 |
| `⌘R` | Finder에서 보기 |
| `⌘T` | 정렬 기준 바꾸기 |
| `⌘,` | 설정 |

모든 키는 설정에서 바꿀 수 있습니다. 설정에서는 추적 폴더, 폴더 그룹, 정렬, 언어(English, 한국어, 日本語)도 정합니다. 폴더는 명령줄로도 바꿉니다.

```sh
recentify folders add ~/dev/my-project
```

## 소스에서 빌드

[Rust](https://rustup.rs)가 필요합니다.

```sh
git clone https://github.com/iamregularj/recentify.git
cd recentify
./scripts/dev-build.sh
open target/Recentify.app
```

## 라이선스

[MIT](LICENSE)
