$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$w64Bin = Join-Path $env:USERPROFILE "tools\w64devkit\bin"
$gitBin = "C:\Program Files\Git\usr\bin"
$pathParts = @($cargoBin)

if (Test-Path $gitBin) {
    $posixRoot = Join-Path $env:USERPROFILE "tools\anytips-msys-root"
    $posixTools = Join-Path $posixRoot "usr\bin"
    New-Item -ItemType Directory -Force -Path $posixTools | Out-Null
    $driveLink = Join-Path $posixRoot "c"
    if (-not (Test-Path $driveLink)) {
        New-Item -ItemType Junction -Path $driveLink -Target "C:\" | Out-Null
    }
    $gitTools = @(
        "cp.exe",
        "mkdir.exe",
        "chmod.exe",
        "cmp.exe",
        "mv.exe",
        "rm.exe",
        "basename.exe",
        "msys-2.0.dll",
        "msys-intl-8.dll",
        "msys-iconv-2.dll"
    )
    foreach ($name in $gitTools) {
        $source = Join-Path $gitBin $name
        $destination = Join-Path $posixTools $name
        if ((Test-Path $source) -and -not (Test-Path $destination)) {
            Copy-Item -LiteralPath $source -Destination $destination
        }
    }
    $ranlib = $w64Bin.Replace("\", "/") + "/ranlib.exe"
    $ranlibWrapper = @"
#!/bin/sh
real="$ranlib"
for arg do
  case "`$arg" in
    /[A-Za-z]/*)
      drive=`${arg#/}
      drive=`${drive%%/*}
      rest=`${arg#/?/}
      arg="`$drive:/`$rest"
      ;;
  esac
  set -- "`$@" "`$arg"
  shift
done
exec "`$real" "`$@"
"@
    Set-Content -LiteralPath (Join-Path $posixTools "ranlib") -Value $ranlibWrapper -Encoding Ascii -NoNewline
    $pathParts += $posixTools
}

$pathParts += $w64Bin
if (Test-Path $gitBin) {
    $pathParts += $gitBin
}
$pathParts += $env:PATH
$env:PATH = $pathParts -join ";"

if (Test-Path (Join-Path $w64Bin "gcc.exe")) {
    $env:CC = (Join-Path $w64Bin "gcc.exe").Replace("\", "/")
}
if (Test-Path (Join-Path $w64Bin "g++.exe")) {
    $env:CXX = (Join-Path $w64Bin "g++.exe").Replace("\", "/")
}
$perlModules = Join-Path $env:USERPROFILE "tools\perl5"
if (Test-Path $perlModules) {
    $env:PERL5LIB = "/" + $perlModules.Substring(0, 1).ToLower() + $perlModules.Substring(2).Replace("\", "/")
}
$env:MAKEFLAGS = "-j$([Math]::Min(8, [Environment]::ProcessorCount))"

Set-Location $repoRoot

