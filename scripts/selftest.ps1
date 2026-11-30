# 창 없이 녹화와 저장을 돌리고 report.json을 검사한다.
param(
    [string]$Out = "out\selftest",
    [string]$Exe = "target\release\quickcam.exe"
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$folder = (Resolve-Path $Out).Path
$run = Start-Process -FilePath $Exe -ArgumentList "--selftest", "`"$folder`"" -PassThru `
    -RedirectStandardError "$folder\stderr.txt"
if (-not $run.WaitForExit(180000)) {
    $run.Kill()
    throw "selftest가 3분 안에 끝나지 않았습니다"
}
Get-Content "$folder\stderr.txt" -Encoding UTF8
Get-Content "$folder\report.json" -Encoding UTF8
$report = Get-Content "$folder\report.json" -Raw -Encoding UTF8 | ConvertFrom-Json
if ($run.ExitCode -ne 0) { throw "selftest 실패 (종료 코드 $($run.ExitCode))" }
if (-not ($report.frames -gt 0)) { throw "프레임이 없습니다" }
if (-not ($report.files.gif.bytes -gt 0)) { throw "gif가 없습니다" }
if (-not ($report.files.mp4.duration_ms -gt 0)) { throw "mp4가 없거나 길이가 0입니다" }
