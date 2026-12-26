$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (-not (Test-Path (Join-Path $cargoBin "cargo.exe"))) {
    $portableRust = "D:\app_install\rust"
    if (Test-Path (Join-Path $portableRust "cargo\bin\cargo.exe")) {
        $cargoBin = Join-Path $portableRust "cargo\bin"
        $env:CARGO_HOME = Join-Path $portableRust "cargo"
        $env:RUSTUP_HOME = Join-Path $portableRust "rustup"
    }
}
$w64Bin = Join-Path $env:USERPROFILE "tools\w64devkit\bin"
if (-not (Test-Path (Join-Path $w64Bin "gcc.exe"))) {
    foreach ($candidate in @("D:\app_install\w64devkit\w64devkit\bin", "D:\app_install\w64devkit\bin")) {
        if (Test-Path (Join-Path $candidate "gcc.exe")) {
            $w64Bin = $candidate
            break
        }
    }
}
$gitBin = "C:\Program Files\Git\usr\bin"
if (-not (Test-Path (Join-Path $gitBin "perl.exe"))) {
    foreach ($candidate in @("D:\app_install\git\usr\bin", "D:\tools\git\usr\bin")) {
        if (Test-Path (Join-Path $candidate "perl.exe")) {
            $gitBin = $candidate
            break
        }
    }
}
$pathParts = @($cargoBin)
if ((Test-Path "D:\app_install\node\npm.cmd") -and -not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) {
    $pathParts += "D:\app_install\node"
}

if (Test-Path $gitBin) {
    $posixRoot = Join-Path $env:USERPROFILE "tools\anytips-msys-root"
    $posixTools = Join-Path $posixRoot "usr\bin"
    New-Item -ItemType Directory -Force -Path $posixTools | Out-Null
    $driveLink = Join-Path $posixRoot "c"
    if (-not (Test-Path $driveLink)) {
        New-Item -ItemType Junction -Path $driveLink -Target "C:\" | Out-Null
    }
    # OpenSSL's install step passes DESTDIR as an MSYS path such as /D/...;
    # expose the drive that holds the repository inside the MSYS root too.
    $repoDrive = $repoRoot.Substring(0, 1).ToLowerInvariant()
    if ($repoDrive -ne "c") {
        $repoDriveLink = Join-Path $posixRoot $repoDrive
        if (-not (Test-Path $repoDriveLink)) {
            New-Item -ItemType Junction -Path $repoDriveLink -Target ($repoRoot.Substring(0, 2) + "\") | Out-Null
        }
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
# Git's bundled Perl lacks modules OpenSSL's Configure needs (for example
# Locale::Maketext::Simple). Extra modules live here; values must use
# MSYS-style paths because Git's Perl is a Cygwin build.
$perlModules = $null
foreach ($candidate in @((Join-Path $env:USERPROFILE "tools\perl5"), "D:\app_install\perl5")) {
    if (Test-Path $candidate) {
        $perlModules = $candidate
        break
    }
}
if ($perlModules) {
    $env:PERL5LIB = "/" + $perlModules.Substring(0, 1).ToLower() + $perlModules.Substring(2).Replace("\", "/")
}
$env:MAKEFLAGS = "-j$([Math]::Min(8, [Environment]::ProcessorCount))"

Set-Location $repoRoot

