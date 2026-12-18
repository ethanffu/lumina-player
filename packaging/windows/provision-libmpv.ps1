# UNVERIFIED ON WINDOWS (release-workflow provisioning helper).
#
# Provision the pinned Windows x64 libmpv runtime and MSVC import library for a
# local build or the release workflow:
#   1. download (or reuse) the pinned shinchiro/mpv-winbuild-cmake dev archive
#      and verify its SHA-256;
#   2. extract libmpv-2.dll;
#   3. generate the MSVC import library `mpv.lib` expected by
#      `cargo:rustc-link-lib=mpv` from the DLL's exported names using
#      dumpbin/lib from the installed Visual Studio C++ build tools.
#
# No secrets or signing material are involved. This script never installs tools
# or writes outside -Destination.
#
# Usage (PowerShell on Windows):
#   pwsh packaging/windows/provision-libmpv.ps1 -Destination "$env:RUNNER_TEMP\mpv"
#   $env:RUSTFLAGS = "-L native=$env:RUNNER_TEMP\mpv\lib"

[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $env:RUNNER_TEMP 'mpv'),
    [string]$ArchivePath = '',
    [string]$Url = 'https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z',
    [string]$Sha256 = '9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5'
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if (-not $Destination) {
    throw 'Destination is required'
}
$Destination = [System.IO.Path]::GetFullPath($Destination)
New-Item -ItemType Directory -Path $Destination -Force | Out-Null

if ($ArchivePath) {
    $archive = [System.IO.Path]::GetFullPath($ArchivePath)
} else {
    $archiveName = [System.IO.Path]::GetFileName(([Uri]$Url).AbsolutePath)
    $archive = Join-Path $Destination $archiveName
}

if (-not (Test-Path -LiteralPath $archive)) {
    Write-Host "Downloading pinned libmpv archive: $Url"
    $archiveParent = Split-Path -Parent $archive
    if ($archiveParent -and -not (Test-Path -LiteralPath $archiveParent)) {
        New-Item -ItemType Directory -Path $archiveParent -Force | Out-Null
    }
    $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
    if ($curl) {
        & $curl.Source -fL --retry 3 --retry-delay 2 -o $archive $Url
        if ($LASTEXITCODE -ne 0) {
            throw "libmpv archive download failed with exit code $LASTEXITCODE"
        }
    } else {
        Invoke-WebRequest -Uri $Url -OutFile $archive -UseBasicParsing
    }
} else {
    Write-Host "Using existing libmpv archive: $archive"
}

$actualHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
$expectedHash = $Sha256.ToLowerInvariant()
if ($actualHash -ne $expectedHash) {
    throw "libmpv archive SHA256 mismatch: expected $expectedHash, got $actualHash ($archive)"
}

$sevenZip = $null
$sevenZipCommand = Get-Command 7z.exe -ErrorAction SilentlyContinue
if (-not $sevenZipCommand) {
    $sevenZipCommand = Get-Command 7za.exe -ErrorAction SilentlyContinue
}
if ($sevenZipCommand) {
    $sevenZip = $sevenZipCommand.Source
}
if (-not $sevenZip) {
    $candidates = @()
    if ($env:ProgramFiles) {
        $candidates += (Join-Path $env:ProgramFiles '7-Zip\7z.exe')
    }
    $programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    if ($programFilesX86) {
        $candidates += (Join-Path $programFilesX86 '7-Zip\7z.exe')
    }
    if ($env:ProgramData) {
        $candidates += (Join-Path $env:ProgramData 'chocolatey\bin\7z.exe')
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            $sevenZip = $candidate
            break
        }
    }
}
if (-not $sevenZip) {
    throw '7z.exe not found; install 7-Zip or add it to PATH'
}

$extracted = Join-Path $Destination 'extracted'
if (Test-Path -LiteralPath $extracted) {
    Remove-Item -LiteralPath $extracted -Recurse -Force
}
New-Item -ItemType Directory -Path $extracted -Force | Out-Null
& $sevenZip x $archive "-o$extracted" -y -bso0 -bsp0
if ($LASTEXITCODE -ne 0) {
    throw "7-Zip extraction failed with exit code $LASTEXITCODE"
}

$extractedDll = Join-Path $extracted 'libmpv-2.dll'
if (-not (Test-Path -LiteralPath $extractedDll)) {
    throw "libmpv-2.dll missing from archive at $extractedDll"
}
$runtimeDll = Join-Path $Destination 'libmpv-2.dll'
Copy-Item -LiteralPath $extractedDll -Destination $runtimeDll -Force
Remove-Item -LiteralPath $extracted -Recurse -Force

$libDir = Join-Path $Destination 'lib'
New-Item -ItemType Directory -Path $libDir -Force | Out-Null
$importLib = Join-Path $libDir 'mpv.lib'

# Locate MSVC build tools to run dumpbin/lib against the runtime DLL.
$programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
if (-not $programFilesX86) {
    $programFilesX86 = $env:ProgramFiles
}
$vswhere = Join-Path $programFilesX86 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $vswhere)) {
    $vswhereCommand = Get-Command vswhere.exe -ErrorAction SilentlyContinue
    if ($vswhereCommand) {
        $vswhere = $vswhereCommand.Source
    }
}
if (-not (Test-Path -LiteralPath $vswhere)) {
    throw 'vswhere.exe not found; Visual Studio C++ build tools are required to generate mpv.lib'
}
$vsPath = (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or -not $vsPath) {
    throw 'Visual Studio C++ x64 build tools were not found via vswhere'
}
$vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path -LiteralPath $vcvars)) {
    throw "vcvars64.bat not found: $vcvars"
}

$dumpBat = Join-Path $Destination 'dumpbin-exports.cmd'
$dumpLines = @(
    '@echo off',
    "call `"$vcvars`" >nul",
    'if errorlevel 1 exit /b 1',
    "dumpbin /nologo /EXPORTS `"$runtimeDll`""
)
Set-Content -LiteralPath $dumpBat -Value $dumpLines -Encoding ascii
$dumpOutput = & cmd.exe /d /c $dumpBat
$dumpExit = $LASTEXITCODE
Remove-Item -LiteralPath $dumpBat -Force -ErrorAction SilentlyContinue
if ($dumpExit -ne 0) {
    throw "dumpbin /EXPORTS failed with exit code $dumpExit"
}

$names = New-Object System.Collections.Generic.List[string]
foreach ($line in $dumpOutput) {
    if ($line -match '^\s*\d+\s+[0-9A-Fa-f]+\s+[0-9A-Fa-f]+\s+([^\s=]+)') {
        $name = $Matches[1]
        if ($name -and -not $names.Contains($name)) {
            $names.Add($name)
        }
    }
}
if ($names.Count -eq 0) {
    throw 'dumpbin /EXPORTS produced no export names'
}
if (-not $names.Contains('mpv_create')) {
    throw 'parsed libmpv exports do not include mpv_create'
}

$defPath = Join-Path $Destination 'libmpv.def'
$defLines = New-Object System.Collections.Generic.List[string]
$defLines.Add('LIBRARY libmpv-2.dll')
$defLines.Add('EXPORTS')
foreach ($name in ($names | Sort-Object)) {
    $defLines.Add("    $name")
}
Set-Content -LiteralPath $defPath -Value $defLines -Encoding ascii

$libBat = Join-Path $Destination 'make-mpv-lib.cmd'
$libLines = @(
    '@echo off',
    "call `"$vcvars`" >nul",
    'if errorlevel 1 exit /b 1',
    "lib /nologo /def:`"$defPath`" /machine:x64 /out:`"$importLib`""
)
Set-Content -LiteralPath $libBat -Value $libLines -Encoding ascii
& cmd.exe /d /c $libBat
$libExit = $LASTEXITCODE
Remove-Item -LiteralPath $libBat -Force -ErrorAction SilentlyContinue
if ($libExit -ne 0) {
    throw "lib.exe failed with exit code $libExit"
}
if (-not (Test-Path -LiteralPath $importLib)) {
    throw "mpv.lib was not created at $importLib"
}

Write-Host "libmpv runtime: $runtimeDll"
Write-Host "MSVC import library: $importLib"
