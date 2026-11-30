# 시각 검수

로그인한 윈도우 데스크톱에서 돌립니다. 도는 동안 마우스와 키보드를 건드리지 않습니다.

```powershell
pwsh scripts/visual-check/run.ps1 -Out out\shots
```

`quickcam.exe --visual-check <폴더>`가 하는 일은 다음과 같습니다.

| 남기는 것 | 방법 |
|---|---|
| 조작 막대, 저장 창의 상태별 PNG(100%, `@150`)와 초점 고리(`focus-*.png`) | `egui_kittest`로 그림 |
| `editor-*.png`(100%, `@150`) | 만든 프로젝트로 편집기를 `egui_kittest`에 띄우고 누르기, 끌기, 키로 상태를 만듦 |
| `checks.md`의 「설계 1」~「설계 9」 | 글 세로 가운데, 간격, 세그먼트 폭, 막대 모서리, 상태가 바뀌어도 같은 자리, 이동 커서(`egui_kittest` 화소와 요소 자리), 실제 앱의 조작 막대 끌기 |
| `frame*.png`, `overlay-*.png` | 녹화 틀과 고르기 덮개를 실제로 띄우고 마우스와 키 입력을 넣어 화면을 찍음 |
| `app-*.png`, `app-saved.mp4` | 실제 앱을 녹화, 일시정지, 정지, 편집(실제 키 입력), mp4 저장, 「편집」으로 돌아가기, 창 크기 바꾸기까지 몰고 가며 찍음 |
| `checks.md` | 초점, Tab, Esc, 넘침과 겹침, 끌기, 실패 상태, 편집기 목록의 화소를 잰 결과. 하나라도 실패하면 종료 코드 1 |

CI의 windows-latest가 같은 명령을 돌리고 산출물 `shots`로 올립니다.
