# Checks that FlacRipper starts on this PC and writes what it found to check-this-pc-result.txt
# next to this script. Run it in the extracted FlacRipper folder:
#
#   powershell -ExecutionPolicy Bypass -File check-this-pc.ps1
#
# It changes nothing on the PC: the program runs with its settings and output pointed at a
# temporary folder, which is removed afterwards. A CD in the drive is optional.
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe = Join-Path $here 'flacripper.exe'
$result = Join-Path $here 'check-this-pc-result.txt'
$lines = New-Object System.Collections.Generic.List[string]
function Add-Line($text) { $lines.Add($text); Write-Host $text }

Add-Line "FlacRipper start-up check, $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
$os = Get-CimInstance Win32_OperatingSystem
Add-Line "Windows: $($os.Caption), version $($os.Version), build $($os.BuildNumber), $($os.OSArchitecture)"

# Is the WebView2 runtime installed? (machine-wide or per-user)
$guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$wv2 = @(
    "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$guid",
    "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$guid",
    "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$guid"
) | ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).pv } | Where-Object { $_ } | Select-Object -First 1
Add-Line "WebView2 runtime: $(if ($wv2) { $wv2 } else { 'NOT FOUND' })"

# Which developer tools are on this PC (a clean PC has none)?
foreach ($tool in 'node', 'npm', 'cargo', 'rustc') {
    Add-Line "$tool on this PC: $(if (Get-Command $tool -ErrorAction SilentlyContinue) { 'yes' } else { 'no' })"
}
$drives = @(Get-CimInstance Win32_CDROMDrive)
Add-Line "Optical drives: $($drives.Count) $(($drives | ForEach-Object { $_.Drive + ' ' + $_.Caption }) -join '; ')"

if (-not (Test-Path $exe)) {
    Add-Line "RESULT: flacripper.exe is not next to this script."
    $lines | Set-Content -Path $result -Encoding utf8
    exit 1
}

$temp = Join-Path $env:TEMP "flacripper-check-$PID"
New-Item -ItemType Directory -Path $temp | Out-Null
$smoke = Join-Path $temp 'smoke.txt'
$env:FLACRIPPER_SETTINGS = Join-Path $temp 'settings.json'
$env:FLACRIPPER_SMOKE_OUT = $smoke
$errorFile = Join-Path $env:LOCALAPPDATA 'FlacRipper\error.txt'
$errorBefore = Test-Path $errorFile
$p = Start-Process -FilePath $exe -ArgumentList '--smoke' -PassThru
$done = $p.WaitForExit(60000)
if (-not $done) { $p.Kill() }
Remove-Item Env:FLACRIPPER_SETTINGS, Env:FLACRIPPER_SMOKE_OUT

Add-Line "flacripper.exe finished on its own within 60 s: $done  (exit code: $(if ($done) { $p.ExitCode } else { 'killed' }))"
$seen = if (Test-Path $smoke) { (Get-Content $smoke -Raw).Trim() } else { '' }
Add-Line "What the window's page showed: $(if ($seen) { $seen } else { '(nothing was reported)' })"
$errorNow = Test-Path $errorFile
Add-Line "Start-up error file written: $(if ($errorNow -and -not $errorBefore) { 'YES, see ' + $errorFile } else { 'no' })"
Add-Line "Settings file created by just starting it: $(Test-Path (Join-Path $temp 'settings.json'))"

$ok = $done -and $p.ExitCode -eq 0 -and $seen -match 'title\W{1,8}FlacRipper'
Add-Line ""
Add-Line "RESULT: $(if ($ok) { 'the window started, loaded its page and talked to the engine.' } else { 'the program did NOT start cleanly. Send this file back.' })"
Remove-Item -Recurse -Force $temp -ErrorAction SilentlyContinue
$lines | Set-Content -Path $result -Encoding utf8
Write-Host "Written to $result"
