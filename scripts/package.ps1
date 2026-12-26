$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

$exe = Join-Path $repoRoot "target\release\anytips.exe"
$dll = Join-Path $repoRoot "target\release\WebView2Loader.dll"
$readme = Join-Path $repoRoot "README.md"

foreach ($required in @($exe, $dll, $readme)) {
    if (-not (Test-Path -LiteralPath $required)) {
        throw "Missing required file: $required"
    }
}

$releaseDir = [IO.Path]::GetFullPath((Join-Path $repoRoot "release"))
$packageName = "AnyTips-0.2.2-win64"
$staging = [IO.Path]::GetFullPath((Join-Path $releaseDir $packageName))
$zip = Join-Path $releaseDir "$packageName.zip"

$expectedPrefix = $releaseDir.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
if (-not $staging.StartsWith($expectedPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to package outside release directory: $staging"
}

if (Test-Path -LiteralPath $staging) {
    Remove-Item -LiteralPath $staging -Recurse -Force
}
if (Test-Path -LiteralPath $zip) {
    Remove-Item -LiteralPath $zip -Force
}

New-Item -ItemType Directory -Force -Path $staging | Out-Null
Copy-Item -LiteralPath $exe -Destination $staging
Copy-Item -LiteralPath $dll -Destination $staging
Copy-Item -LiteralPath $readme -Destination $staging

Compress-Archive -Path $staging -DestinationPath $zip -CompressionLevel Optimal

Write-Host "Portable folder: $staging"
Write-Host "Portable archive: $zip"
