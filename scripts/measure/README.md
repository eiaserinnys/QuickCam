# 실제 조건 측정

GitHub Actions의 `measure` 잡이 돌립니다. 화면 해상도와 배율을 바꾸고 가상 장치 드라이버를 설치하므로 일상으로 쓰는 PC에서는 돌리지 않습니다.

```powershell
pwsh scripts/measure/audio.ps1
python scripts/measure/analyze_check.py
pwsh scripts/measure/run.ps1 -Out out\measure
```

## 러너에 갖추는 것

| 것 | 방법 |
|---|---|
| 가상 소리 장치(기본 출력) | `audio.ps1`: Virtual Audio Driver(MIT). VB-CABLE은 이 러너에서 루프백이 조용합니다 |
| 1920x1080, 두 번째 모니터 | `displays.ps1`: `ChangeDisplaySettingsEx`, Amyuni `usbmmidd` |
| 모니터별 150% 배율 | `Display.cs`: 설정 앱이 쓰는 `DisplayConfigSetDeviceInfo` 형식. 로그오프 없이 적용됩니다 |
| `ffmpeg`, `ffprobe` | 측정에만 씁니다. 앱과 배포물에는 넣지 않습니다 |

## 재는 것

`quickcam.exe --measure <폴더> ...`가 앱의 `Recorder`, 고르기 덮개, mp4 저장을 그대로 써서 남기고, `analyze.py`가 `report.json`과 판정을 씁니다. 하나라도 기준을 넘으면 종료 코드 1입니다.

| 측정 | 내용 | 기준 |
|---|---|---|
| `sound` | 번쩍임과 시험음을 1초마다 내는 창을 PC 소리를 켜고 녹화(중간에 2초 일시정지), mp4 저장 | 소리 트랙 있음, 소리와 번쩍임 어긋남 80ms 이하, 일시정지 중의 소리 없음, 녹화 시계가 화면보다 80ms 넘게 먼저 시작하지 않음 |
| `memory 20`, `memory 60` | 1920x1080 전체를 매 프레임 바뀌는 무늬로 녹화, mp4 「높음」 저장 중 메모리 표본 | 60초 저장 2GB 이하, 20초보다 300MB 넘게 늘지 않음 |
| `encode <가로> <세로>` | 번쩍임 3번과 소리를 담은 3초 합성 프로젝트를 3840x2160, 5120x1440, 7680x2160으로 만들어 mp4 「높음」 저장 | 앞 둘은 저장됨, ffprobe의 크기와 소리 트랙, 번쩍임 3번, 길이 어긋남 200ms 이내. 7680x2160은 CPU 인코더가 열지 않으며 저장 창의 까닭이 그대로 나옴 |
| `drag <구성> <모니터>` | 대기 중 조작 막대를 실제 마우스로 끌고 누름(빈 곳, 「fps」, 「녹화」, 가로 칸, 화면 위쪽과 아래쪽 끝, 창 녹화, 녹화 중). 두 모니터를 100%와 150%(음수 좌표 포함)에서 | 녹화할 곳과 틀은 커서만큼(0px), 막대는 1px 안에서 같이 움직임. 끌기는 녹화를 시작하지 않고, 3px 흔든 누르기는 시작함 |
| `display ...` | 표식 창을 100%와 150% 모니터, 두 번째 모니터(음수 좌표 포함)에 두고 실제 덮개를 마우스로 써서 고른 뒤 녹화 | 고른 좌표, 녹화 틀, 막대, 첫 프레임의 표식이 2px 이내 |
