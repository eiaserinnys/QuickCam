# 퀵캠

윈도우에서 창이나 화면 영역을 골라 PC에서 들리는 소리와 함께 녹화하고 mp4(소리 포함)나 gif로 저장합니다.

Windows 10 2004 이상. 녹화 영역의 노란 테두리는 Windows 11에서만 끌 수 있습니다.

## 설치

[Releases](https://github.com/eiaserinnys/QuickCam/releases)에서 `QuickCam-Setup-<판>.exe`를 받아 실행합니다.
관리자 권한 없이 사용자 폴더에 깔리고, 시작 메뉴의 「퀵캠」으로 켭니다. 설치하지 않으려면 `portable.zip`을 풀어 `quickcam.exe`를 실행합니다.

서명하지 않은 앱이라 SmartScreen 안내가 뜨면 「추가 정보」에서 「실행」을 누릅니다.

## 쓰는 법

1. 켜면 녹화 틀과 조작 막대가 뜹니다.
2. 녹화할 곳을 정합니다.
   - 틀의 가장자리를 끌어 옮기고, 모서리와 변 가운데 손잡이를 끌어 크기를 바꿉니다.
   - 「영역」을 눌러 화면에서 끌어 고르거나, 「창」을 눌러 녹화할 창을 누릅니다. 취소는 Esc.
   - 크기 칸에 가로와 세로를 직접 적을 수도 있습니다.
3. FPS와 「PC 소리」를 정하고 「녹화」를 누릅니다. 녹화 중에는 일시정지, 계속, 정지를 씁니다.
4. 정지하면 저장 창에서 형식(MP4, GIF)과 화질을 고르고 「저장」합니다. GIF에는 소리가 담기지 않습니다.

## 개발

| 폴더 | 내용 |
|---|---|
| `crates/quickcam-core` | 프로젝트 형식, 소리 트랙, 저장 계획, gif. 모든 OS에서 `cargo test -p quickcam-core` |
| `crates/quickcam-win` | Windows Graphics Capture, WASAPI 루프백, Media Foundation, 녹화 틀, 고르기 덮개 |
| `app` | egui 화면, `--selftest <폴더>`, `--visual-check <폴더>`([설명](scripts/visual-check/README.md)) |

서드파티 고지는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있습니다.
