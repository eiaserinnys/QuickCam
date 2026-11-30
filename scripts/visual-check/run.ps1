# 화면을 PNG로 남기고 조작을 잰다. 로그인한 윈도우 데스크톱에서 돈다.
# 저장소 루트에서: pwsh scripts/visual-check/run.ps1 -Out out\shots
param(
    [string]$Out = "out\shots",
    [string]$Exe = "target\release\quickcam.exe"
)
$ErrorActionPreference = "Stop"
if (-not (Test-Path $Exe)) { cargo build --release --locked -p quickcam }
New-Item -ItemType Directory -Force $Out | Out-Null
$folder = (Resolve-Path $Out).Path
$run = Start-Process -FilePath $Exe -ArgumentList "--visual-check", "`"$folder`"" -PassThru `
    -RedirectStandardError "$folder\stderr.txt"
if (-not $run.WaitForExit(300000)) {
    $run.Kill()
    throw "visual-check가 5분 안에 끝나지 않았습니다"
}
Get-Content "$folder\checks.md" -Encoding UTF8 -ErrorAction SilentlyContinue
Get-Content "$folder\stderr.txt" -Encoding UTF8
if ($run.ExitCode -ne 0) { throw "visual-check 실패 (종료 코드 $($run.ExitCode))" }
