# 설치본을 조용히 깔고, 깔린 앱이 켜져 창을 띄우는지 본다.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = "Stop"
$windowLimitSeconds = 60
$staySeconds = 8
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Desktop {
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int most);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int most);
    public static string[] VisibleWindows(int process) {
        var found = new List<string>();
        EnumWindows((window, data) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner == process && IsWindowVisible(window)) {
                var name = new StringBuilder(256);
                var title = new StringBuilder(256);
                GetClassNameW(window, name, name.Capacity);
                GetWindowTextW(window, title, title.Capacity);
                found.Add(name + "|" + title);
            }
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
}
"@
$clock = [Diagnostics.Stopwatch]::StartNew()
function Log([string]$message) { Write-Host ("[{0,5:N1}s] {1}" -f $clock.Elapsed.TotalSeconds, $message) }

$install = Start-Process -FilePath $Setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru -Wait
if ($install.ExitCode -ne 0) { throw "설치 실패 (종료 코드 $($install.ExitCode))" }
Log "설치 끝"
$app = Join-Path $env:LOCALAPPDATA "Programs\QuickCam\quickcam.exe"
$menu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\퀵캠.lnk"
if (-not (Test-Path $app)) { throw "설치한 실행 파일이 없습니다: $app" }
if (-not (Test-Path $menu)) { throw "시작 메뉴 바로 가기가 없습니다: $menu" }

$run = Start-Process -FilePath $app -PassThru
# 핸들을 먼저 잡아 두어야 끝난 뒤에 종료 코드를 읽을 수 있다.
$null = $run.Handle
$launched = [Diagnostics.Stopwatch]::StartNew()
Log "앱 띄움 (PID $($run.Id))"
try {
    $windows = ""
    $shown = $false
    while (-not $shown -and -not $run.HasExited -and $launched.Elapsed.TotalSeconds -lt $windowLimitSeconds) {
        Start-Sleep -Milliseconds 100
        $now = [Desktop]::VisibleWindows($run.Id)
        if (($now -join ", ") -ne $windows) {
            $windows = $now -join ", "
            Log "보이는 창: $windows"
        }
        # 앱을 열지 못하면 같은 제목의 대화 상자(#32770)가 뜬다.
        $shown = @($now | Where-Object { $_ -like "*|퀵캠" -and $_ -notlike "#32770|*" }).Count -gt 0
    }
    $waited = "{0:N1}초" -f $launched.Elapsed.TotalSeconds
    if ($shown) {
        Log "앱 창이 $waited 만에 떴습니다"
        Start-Sleep -Seconds $staySeconds
    }
    if (-not $shown -or $run.HasExited) {
        $problem = if ($shown) { "앱이 창을 띄운 뒤 끝났습니다" } else { "앱 창이 뜨지 않았습니다" }
        $state = if ($run.HasExited) { "프로세스 끝남, 종료 코드 $($run.ExitCode)" } else { "프로세스 살아 있음" }
        throw "$problem (기다린 시간 $waited, $state, 마지막으로 본 창: [$windows])"
    }
}
finally {
    if (-not $run.HasExited) {
        # 이 스크립트가 띄운 프로세스만 PID로 끈다.
        Stop-Process -Id $run.Id
        if ($run.WaitForExit(30000)) { Log "앱 끔" } else { Log "앱이 30초 안에 꺼지지 않았습니다" }
    }
}
$remove = Join-Path $env:LOCALAPPDATA "Programs\QuickCam\unins000.exe"
if (-not (Test-Path $remove)) { throw "제거 프로그램이 없습니다" }
"설치, 시작 메뉴, 실행, 창 확인"
