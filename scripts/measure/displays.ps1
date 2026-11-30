# CI 러너 전용. 주 화면을 1920x1080으로 맞추고, 가상 두 번째 모니터를 붙이고, 두 화면의 배율을 정한다.
# 두 번째 모니터는 처음 한 번만 설치하며, 다시 부르면 위치와 배율만 바꾼다.
param(
    [int]$PrimaryScale = 100,
    [int]$SecondScale = 150,
    [ValidateSet("right", "left")][string]$SecondSide = "right",
    [string]$Out = "out\measure"
)
$ErrorActionPreference = "Stop"
Add-Type -Path (Join-Path $PSScriptRoot "Display.cs")
[Display]::Aware()
New-Item -ItemType Directory -Force $Out | Out-Null

function Show-Screens([string]$Label) {
    Write-Host "== $Label"
    [Display]::List() | ForEach-Object { Write-Host $_.ToString() }
}

function Attached { @([Display]::List() | Where-Object { $_.Attached }) }

Show-Screens "before"
if ((Attached).Count -lt 2) {
    # Amyuni usbmmidd: 서명된 IDD 드라이버. 측정에만 쓰며 배포물에 넣지 않는다.
    $zip = Join-Path $env:RUNNER_TEMP "usbmmidd_v2.zip"
    Invoke-WebRequest "https://www.amyuni.com/downloads/usbmmidd_v2.zip" -OutFile $zip
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($hash -ne "629B51E9944762BAE73948171C65D09A79595CF4C771A82EBC003FBBA5B24F51") {
        throw "usbmmidd_v2.zip 해시가 다릅니다: $hash"
    }
    Expand-Archive $zip -DestinationPath (Join-Path $env:RUNNER_TEMP "usbmmidd") -Force
    $driver = Join-Path $env:RUNNER_TEMP "usbmmidd\usbmmidd_v2"
    $signer = (Get-AuthenticodeSignature (Join-Path $driver "usbmmidd.cat")).SignerCertificate
    $certificate = Join-Path $env:RUNNER_TEMP "usbmmidd.cer"
    Export-Certificate -Cert $signer -FilePath $certificate | Out-Null
    Import-Certificate -FilePath $certificate -CertStoreLocation Cert:\LocalMachine\TrustedPublisher | Out-Null
    Push-Location $driver
    .\deviceinstaller64.exe install usbmmidd.inf usbmmidd | Out-Host
    .\deviceinstaller64.exe enableidd 1 | Out-Host
    Pop-Location
    Start-Sleep -Seconds 5
}

$primary = [Display]::List() | Where-Object { $_.Primary } | Select-Object -First 1
Write-Host "primary place: $([Display]::Place($primary.Name, 0, 0, 1920, 1080))"
Start-Sleep -Seconds 2

Show-Screens "after install"
$second = [Display]::List() |
    Where-Object { -not $_.Primary -and ($_.Attached -or $_.Adapter -match "Mobile Monitor|usbmmidd|USB") } |
    Sort-Object { -not $_.Attached } | Select-Object -First 1
if (-not $second) { throw "두 번째 화면이 없습니다" }
$x = if ($SecondSide -eq "right") { 1920 } else { -1920 }
Write-Host "second place: $([Display]::Place($second.Name, $x, 0, 1920, 1080))"
Start-Sleep -Seconds 3

Write-Host "primary scale ${PrimaryScale}: $([Display]::SetScale($primary.Name, $PrimaryScale))"
Write-Host "second scale ${SecondScale}: $([Display]::SetScale($second.Name, $SecondScale))"
Start-Sleep -Seconds 3

Show-Screens "ready"
$screens = Attached
$screens | ConvertTo-Json | Set-Content (Join-Path $Out "screens.json")
if ($screens.Count -lt 2) { throw "화면이 두 개가 아닙니다" }
foreach ($screen in $screens) {
    $wanted = if ($screen.Primary) { $PrimaryScale } else { $SecondScale }
    if ($screen.Width -ne 1920 -or $screen.Height -ne 1080 -or $screen.Scale -ne $wanted) {
        throw "화면 설정이 다릅니다: $($screen.ToString())"
    }
}
