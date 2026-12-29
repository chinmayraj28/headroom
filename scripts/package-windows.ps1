<#
.SYNOPSIS
    Builds Headroom for Windows and packages it.
.DESCRIPTION
    Produces, in dist/:
      Headroom-V-windows-ARCH.zip        Headroom.exe and LICENSE
      Headroom-V-windows-ARCH-setup.exe  an installer that needs no administrator
    Needs Rust with the MSVC toolchain. Inno Setup is fetched if it is not installed.
.EXAMPLE
    scripts/package-windows.ps1
.EXAMPLE
    scripts/package-windows.ps1 -Arch arm64
#>
[CmdletBinding()]
param(
    [ValidateSet('x64', 'arm64')]
    [string]$Arch = $(if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' })
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$innoVersion = '6.7.1'
$innoSha256 = '4d11e8050b6185e0d49bd9e8cc661a7a59f44959a621d31d11033124c4e8a7b0'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Stops the script when a program fails, which PowerShell does not do by itself.
function Confirm-Success([string]$What) {
    if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

function Find-InnoSetup {
    $command = Get-Command 'iscc.exe' -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, "$env:LOCALAPPDATA\Programs")) {
        if (-not $base) { continue }
        $path = Join-Path $base 'Inno Setup 6\ISCC.exe'
        if (Test-Path $path) { return $path }
    }
    return $null
}

function Install-InnoSetup {
    $work = Join-Path ([IO.Path]::GetTempPath()) "inno-$innoVersion"
    New-Item -ItemType Directory -Force $work | Out-Null
    $setup = Join-Path $work 'innosetup.exe'
    $tag = 'is-' + $innoVersion.Replace('.', '_')
    $url = "https://github.com/jrsoftware/issrc/releases/download/$tag/innosetup-$innoVersion.exe"
    Invoke-WebRequest -Uri $url -OutFile $setup -UseBasicParsing
    $hash = (Get-FileHash $setup -Algorithm SHA256).Hash
    if ($hash -ne $innoSha256) { throw "Inno Setup download has the wrong checksum: $hash" }
    $dir = Join-Path $work 'app'
    $process = Start-Process $setup -Wait -PassThru -ArgumentList @(
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/DIR=`"$dir`"")
    if ($process.ExitCode -ne 0) { throw "Installing Inno Setup failed with exit code $($process.ExitCode)" }
    return (Join-Path $dir 'ISCC.exe')
}

$match = Select-String -Path 'Cargo.toml' -Pattern '^version = "(.*)"' | Select-Object -First 1
$version = $match.Matches[0].Groups[1].Value

$triple = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }

# Link the C runtime in, so the program runs on a fresh Windows with nothing else installed.
$env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim()
rustup target add $triple
Confirm-Success 'rustup target add'
cargo build --release --locked --bin headroom --target $triple
Confirm-Success 'cargo build'

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist "windows-$Arch"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
$exe = Join-Path $stage 'Headroom.exe'
Copy-Item (Join-Path $targetDir "$triple/release/headroom.exe") $exe
Copy-Item 'LICENSE' $stage

# The build only warns when it cannot add these, so check that it did.
if ((Get-Item $exe).VersionInfo.ProductName -ne 'Headroom') {
    throw 'Headroom.exe has no version details; see the warnings from the build'
}

$zip = Join-Path $dist "Headroom-$version-windows-$Arch.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip

$iscc = Find-InnoSetup
if (-not $iscc) { $iscc = Install-InnoSetup }
& $iscc /Qp "/DAppVersion=$version" "/DArch=$Arch" "/DSourceDir=$stage" "/DOutputDir=$dist" 'packaging/windows/headroom.iss'
Confirm-Success 'Inno Setup'

Write-Output $zip
Write-Output (Join-Path $dist "Headroom-$version-windows-$Arch-setup.exe")
