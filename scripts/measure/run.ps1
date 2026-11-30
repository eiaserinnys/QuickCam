# CI의 windows-latest 전용. 화면 설정을 바꾸고 가상 장치로 퀵캠의 녹화와 저장을 잰다.
# 먼저 audio.ps1로 가상 소리 장치를 설치하고 ffmpeg가 있어야 한다. scripts/measure/README.md 참고.
param(
    [string]$Out = "out\measure",
    [string]$Exe = "target\release\quickcam.exe"
)
$ErrorActionPreference = "Stop"
$env:PYTHONUTF8 = "1"
New-Item -ItemType Directory -Force $Out | Out-Null
$folder = (Resolve-Path $Out).Path
$displayCases = @()
$dragCases = @()

function Measure-QuickCam([string]$Name, [string[]]$Arguments, [int]$TimeoutSec) {
    Write-Host "== $Name"
    $list = @("--measure", "`"$folder`"") + $Arguments
    $run = Start-Process -FilePath $Exe -ArgumentList $list -PassThru `
        -RedirectStandardError "$folder\$Name.stderr.txt"
    # PowerShell은 핸들을 먼저 잡아 두지 않으면 종료 코드를 잃는다.
    $null = $run.Handle
    if (-not $run.WaitForExit($TimeoutSec * 1000)) {
        $run.Kill()
        Write-Host "$Name 이(가) ${TimeoutSec}초 안에 끝나지 않았습니다"
    }
    Get-Content "$folder\$Name.stderr.txt" -Encoding UTF8 -ErrorAction SilentlyContinue
    Write-Host "exit $($run.ExitCode)"
    Get-Content "$folder\$Name.json" -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
}

function Set-Screens([string]$Config, [int]$Primary, [int]$Second, [string]$Side) {
    & (Join-Path $PSScriptRoot "displays.ps1") -PrimaryScale $Primary -SecondScale $Second `
        -SecondSide $Side -Out $folder
    Copy-Item "$folder\screens.json" "$folder\screens-$Config.json"
}

function Measure-Display([string]$Config, [string]$Monitor, [string]$Kind) {
    $name = "display-$Config-$Monitor-$Kind"
    $script:displayCases += $name
    Measure-QuickCam $name @("display", $Config, $Monitor, $Kind) 90
}

function Measure-Drag([string]$Config, [string]$Monitor) {
    $name = "drag-$Config-$Monitor"
    $script:dragCases += $name
    Measure-QuickCam $name @("drag", $Config, $Monitor) 120
}

# A: 주 모니터 100%, 두 번째 모니터 150%(오른쪽).
Set-Screens "A" 100 150 "right"
@{
    os = [System.Environment]::OSVersion.VersionString
    audio = @(Get-PnpDevice -Class AudioEndpoint -Status OK | ForEach-Object FriendlyName)
    displays = @(Get-PnpDevice -Class Display -Status OK | ForEach-Object FriendlyName)
    cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    logical_processors = [System.Environment]::ProcessorCount
    memory_mb = [int]((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1MB)
} | ConvertTo-Json | Set-Content "$folder\setup.json" -Encoding utf8

Measure-QuickCam "sound" @("sound") 90
Measure-QuickCam "memory-20" @("memory", "20") 300
Measure-QuickCam "memory-60" @("memory", "60") 600
$encodeCases = @("3840x2160", "5120x1440", "7680x2160")
foreach ($size in $encodeCases) {
    Measure-QuickCam "encode-$size" (@("encode") + $size.Split("x")) 300
}
$encodeCases | Set-Content "$folder\encode-cases.txt" -Encoding utf8
Measure-Display "A" "primary" "region"
Measure-Display "A" "second" "region"
Measure-Display "A" "second" "window"
Measure-Drag "A" "primary"
Measure-Drag "A" "second"

# B: 주 모니터 150%, 두 번째 모니터 100%(왼쪽, 음수 좌표).
Set-Screens "B" 150 100 "left"
Measure-Display "B" "primary" "region"
Measure-Display "B" "second" "region"
Measure-Drag "B" "primary"
Measure-Drag "B" "second"

$displayCases | Set-Content "$folder\display-cases.txt" -Encoding utf8
$dragCases | Set-Content "$folder\drag-cases.txt" -Encoding utf8
python (Join-Path $PSScriptRoot "analyze.py") $folder
if ($LASTEXITCODE -ne 0) { throw "측정 판정 실패 (report.json의 failures)" }
