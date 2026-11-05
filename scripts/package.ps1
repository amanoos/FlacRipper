# Builds the portable FlacRipper package: the page, the release executables, a README and a zip.
#
#   powershell -ExecutionPolicy Bypass -File scripts\package.ps1
#
# Needs Node (for the page) and Rust (for the executables) on the machine that builds it; the
# package itself needs neither. Writes only under dist\.
param([switch]$Force)   # -Force replaces an existing package of the same version
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

$version = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw 'Cannot read the version from Cargo.toml' }

if (-not (Test-Path 'frontend\node_modules')) {
    npm --prefix frontend install --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) { throw 'npm install failed' }
}
npm --prefix frontend run build
if ($LASTEXITCODE -ne 0) { throw 'the page did not build' }
npm --prefix frontend test
if ($LASTEXITCODE -ne 0) { throw 'the page tests failed' }

cargo build --release -p desktop -p discovery-app
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$name = "FlacRipper-$version"
$folder = Join-Path 'dist' $name
$zip = Join-Path 'dist' "$name.zip"
if ($Force) {
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
    if (Test-Path $zip) { Remove-Item -Force $zip }
}
if (Test-Path $folder) { throw "$folder already exists; use -Force or change the version" }
New-Item -ItemType Directory -Path $folder | Out-Null

Copy-Item 'target\release\flacripper.exe' $folder
Copy-Item 'target\release\discovery.exe' $folder
Copy-Item 'desktop\package\README.txt' (Join-Path $folder 'README.txt')
Copy-Item 'desktop\package\check-this-pc.ps1' (Join-Path $folder 'check-this-pc.ps1')

$sums = Get-ChildItem $folder -File | Sort-Object Name | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower()
    "$hash  $($_.Name)"
}
Set-Content -Path (Join-Path $folder 'SHA256SUMS.txt') -Value $sums -Encoding ascii

if (Test-Path $zip) { throw "$zip already exists; use -Force" }
Compress-Archive -Path $folder -DestinationPath $zip

Write-Host "Built $zip"
Get-ChildItem $folder | Select-Object Name, Length | Format-Table -AutoSize
