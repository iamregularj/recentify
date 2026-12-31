# 아이콘

회오리감자입니다. 감자 하나를 나선으로 깎아 꼬치를 따라 늘인 모양을 Blender로 만들어 렌더링합니다.

| 파일 | 용도 |
|---|---|
| `potato.py` | 모양과 그림체를 정하는 Blender 스크립트. 화면 없이 돌립니다 |
| `potato.png` | `toon` 그림체로 렌더링한 감자(1024 px, 투명 바탕). 납작한 노랑·주황에 갈색 외곽선, 9바퀴 |
| `app-icon.svg` | 앱 아이콘 원본. 크림색 바탕에 `potato.png`를 얹음 |
| `app-icon-1024.png`, `AppIcon.icns` | 원본에서 만든 결과물. `scripts/bundle.sh`가 `AppIcon.icns`를 앱 번들에 넣음 |
| `menubar.png`, `menubar@2x.png` | 메뉴 막대용 18 px, 36 px. `mono` 그림체(윗면만 검정, 틈은 투명, 5바퀴, 작은 크기에서 눈에 띄도록 앱 아이콘보다 넓게)로 렌더링해 줄인 템플릿 이미지. 앱이 `menubar@2x.png`를 실행 파일에 포함 |
| `preview.png` | 크기별·배경별 미리 보기 |

다시 만드는 순서:

```sh
blender -b -P potato.py -- "$PWD/potato.png" 1024 64 9 22 toon
blender -b -P potato.py -- /tmp/mono.png 576 256 5 22 mono
sips -z 36 36 /tmp/mono.png --out menubar@2x.png
sips -z 18 18 /tmp/mono.png --out menubar.png
```

앱 아이콘은 `app-icon.svg`를 1024 px, 투명 바탕으로 렌더링한 뒤(헤드리스 Chrome이면 `--default-background-color=00000000`) `sips -z`로 16·32·128·256·512 px와 각 2배 크기를 만들어 `iconutil -c icns`로 묶습니다. SVG가 `potato.png`를 불러오므로 `<img>`로 넣지 말고 SVG 내용을 페이지 안에 직접 넣어 렌더링합니다(`<img>`로 넣으면 감자가 빠집니다).
