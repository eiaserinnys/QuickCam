# CI 러너 전용. 가상 소리 장치를 설치해 기본 출력으로 만든다. 측정에만 쓰며 배포물에 넣지 않는다.
# Virtual Audio Driver(https://github.com/VirtualDrivers/Virtual-Audio-Driver, MIT, SignPath 서명).
# VB-CABLE은 이 러너에서 루프백이 조용해 쓰지 않는다.
$ErrorActionPreference = "Stop"

function Get-Pinned([string]$Url, [string]$File, [string]$Hash) {
    Invoke-WebRequest $Url -OutFile $File
    $actual = (Get-FileHash $File -Algorithm SHA256).Hash
    if ($actual -ne $Hash) { throw "$File 해시가 다릅니다: $actual" }
}

$zip = Join-Path $env:RUNNER_TEMP "virtual-audio-driver.zip"
Get-Pinned "https://github.com/VirtualDrivers/Virtual-Audio-Driver/releases/download/25.7.14/Virtual.Audio.Driver.Signed.-.25.7.14.zip" `
    $zip "DD10560994DE65A7E587FB8B93C0D7E9838292D9C3566A0976C2786D727292BD"
Expand-Archive $zip -DestinationPath (Join-Path $env:RUNNER_TEMP "virtual-audio-driver") -Force
$driver = Join-Path $env:RUNNER_TEMP "virtual-audio-driver\Virtual Audio Driver"

# 루트 장치를 만드는 devcon은 LABSN/sound-ci-helpers가 담아 둔 것을 판을 고정해 쓴다.
$devcon = Join-Path $env:RUNNER_TEMP "devcon.exe"
Get-Pinned "https://raw.githubusercontent.com/LABSN/sound-ci-helpers/9df0c7029878c4491796f328e463bb45a6e9979e/windows/devcon.exe" `
    $devcon "97CFF42F8C0FE4FBDF991273159516BF78090625A933C3983EBD6F62284E329A"

$signer = (Get-AuthenticodeSignature (Join-Path $driver "virtualaudiodriver.cat")).SignerCertificate
$certificate = Join-Path $env:RUNNER_TEMP "virtual-audio-driver.cer"
Export-Certificate -Cert $signer -FilePath $certificate | Out-Null
Import-Certificate -FilePath $certificate -CertStoreLocation Cert:\LocalMachine\TrustedPublisher | Out-Null

Start-Service audiosrv
$install = Start-Process $devcon -PassThru -NoNewWindow `
    -ArgumentList "install", "`"$driver\VirtualAudioDriver.inf`"", "ROOT\VirtualAudioDriver"
$null = $install.Handle
if (-not $install.WaitForExit(120000)) {
    $install.Kill()
    throw "드라이버 설치가 2분 안에 끝나지 않았습니다"
}
if ($install.ExitCode -ne 0) { throw "드라이버 설치 실패 ($($install.ExitCode))" }
Restart-Service audiosrv -Force
Start-Sleep -Seconds 5
$endpoints = Get-PnpDevice -Class AudioEndpoint -Status OK
$endpoints | Format-Table -AutoSize Status, FriendlyName | Out-String | Write-Host
if (-not ($endpoints | Where-Object FriendlyName -Match "Speakers")) { throw "출력 장치가 없습니다" }
