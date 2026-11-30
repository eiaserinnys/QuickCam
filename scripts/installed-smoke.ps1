# 설치본을 조용히 깔고, 깔린 앱이 켜져 창을 띄우는지 본다.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = "Stop"
$install = Start-Process -FilePath $Setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru -Wait
if ($install.ExitCode -ne 0) { throw "설치 실패 (종료 코드 $($install.ExitCode))" }
$app = Join-Path $env:LOCALAPPDATA "Programs\QuickCam\quickcam.exe"
$menu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\퀵캠.lnk"
if (-not (Test-Path $app)) { throw "설치한 실행 파일이 없습니다: $app" }
if (-not (Test-Path $menu)) { throw "시작 메뉴 바로 가기가 없습니다: $menu" }
$run = Start-Process -FilePath $app -PassThru
Start-Sleep -Seconds 8
$run.Refresh()
if ($run.HasExited) { throw "설치한 앱이 켜지자마자 끝났습니다 (종료 코드 $($run.ExitCode))" }
$title = $run.MainWindowTitle
# 이 스크립트가 띄운 프로세스만 PID로 끈다.
Stop-Process -Id $run.Id
$run.WaitForExit()
if ($title -ne "퀵캠") { throw "앱 창 제목이 다릅니다: '$title'" }
$remove = Join-Path $env:LOCALAPPDATA "Programs\QuickCam\unins000.exe"
if (-not (Test-Path $remove)) { throw "제거 프로그램이 없습니다" }
"설치, 시작 메뉴, 실행, 창 확인"
