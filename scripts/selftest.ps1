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

# 편집 결과대로 담겼는지: 남은 프레임, 자른 크기, 편집 뒤 계획 길이.
$edit = $report.edit
if ($edit.frames -ne $report.frames - 3) { throw "편집 뒤 프레임 수가 다릅니다: $($edit.frames)" }
function Assert-Size($name, $actual, $wanted) {
    if ("$actual" -ne "$wanted") { throw "$name 크기가 다릅니다: $actual (기대 $wanted)" }
}
Assert-Size "gif" $report.files.gif.size $edit.output_size
# gif 지연은 10ms 단위다. mp4는 마지막 프레임과 AAC 묶음만큼(프레임 두 장 안) 어긋날 수 있다.
function Assert-Length($name, $actual, $wanted, $allowed) {
    if ([Math]::Abs($actual - $wanted) -gt $allowed) { throw "$name 길이가 다릅니다: ${actual}ms (기대 ${wanted}ms)" }
}
Assert-Length "gif" $report.files.gif.duration_ms $edit.planned_ms 30
$slack = [Math]::Ceiling(2000 / $report.fps)
foreach ($name in "mp4", "mp4_synthetic_audio") {
    $file = $report.files.$name
    if (-not $file) { continue }
    Assert-Size $name $file.size $edit.mp4_size
    Assert-Length $name $file.duration_ms $edit.planned_ms $slack
    Assert-Length "$name 영상" $file.video_ms $edit.planned_ms $slack
    if ($file.audio_ms -gt 0) { Assert-Length "$name 소리" $file.audio_ms $file.video_ms $slack }
}
