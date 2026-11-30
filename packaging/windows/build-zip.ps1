#Requires -Version 5.1
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [Parameter(Mandatory = $true)]
    [string]$MihomoBinary,
    [string]$OutputDir = "dist"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $MihomoBinary -PathType Leaf)) {
    throw "Bundled Mihomo binary not found: $MihomoBinary"
}

$env:MANIS_BUILD_VERSION = $Version
Write-Host "Building Manis $Version for Windows x86_64..."
cargo build --release --locked -p manis-ui --bin manis-ui
if ($LASTEXITCODE -ne 0) {
    throw "cargo build failed with exit code $LASTEXITCODE"
}

$builtExe = Join-Path "target\release" "manis-ui.exe"
if (-not (Test-Path -LiteralPath $builtExe -PathType Leaf)) {
    throw "Expected built executable not found: $builtExe"
}

$stageRoot = Join-Path $OutputDir "windows\Manis"
if (Test-Path -LiteralPath $stageRoot) {
    Remove-Item -LiteralPath $stageRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null

Copy-Item -LiteralPath $builtExe -Destination (Join-Path $stageRoot "Manis.exe")
Copy-Item -LiteralPath $MihomoBinary -Destination (Join-Path $stageRoot "mihomo.exe")
if (Test-Path -LiteralPath "LICENSE" -PathType Leaf) {
    Copy-Item -LiteralPath "LICENSE" -Destination (Join-Path $stageRoot "LICENSE")
}

$archiveName = "Manis-$Version-windows-x86_64-unsigned.zip"
$archivePath = Join-Path $OutputDir $archiveName
if (Test-Path -LiteralPath $archivePath) {
    Remove-Item -LiteralPath $archivePath -Force
}

Compress-Archive -Path $stageRoot -DestinationPath $archivePath -CompressionLevel Optimal

$hash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
$checksumPath = "$archivePath.sha256"
[System.IO.File]::WriteAllText($checksumPath, "$hash  $archiveName`n")

Write-Host "Packaged $archivePath ($hash)"
