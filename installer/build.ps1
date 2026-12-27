# Builds dist\UnlizardX-Setup-<version>.exe
# Requires Rust and Inno Setup 6 (winget install JRSoftware.InnoSetup)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 not found. Run: winget install JRSoftware.InnoSetup' }

# ViGEmBus is retired, so this is its final release. The hash is from the winget manifest.
$vigemName = 'ViGEmBus_1.22.0_x64_x86_arm64.exe'
$vigemHash = '89220A7865076B342892F98865F3499FB7C4CFD673159E89D352C360FD014C6A'
$vigem = Join-Path $PSScriptRoot "redist\$vigemName"
if (-not (Test-Path $vigem)) {
    New-Item -ItemType Directory -Force (Split-Path $vigem) | Out-Null
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/$vigemName" -OutFile $vigem
}
if ((Get-FileHash $vigem -Algorithm SHA256).Hash -ne $vigemHash) {
    throw "$vigem does not match the expected SHA256. Delete it and try again."
}

$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $version) { throw 'Could not read the version from Cargo.toml' }

Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    & $iscc /Qp "/DAppVersion=$version" "$PSScriptRoot\unlizardx.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup failed' }
} finally {
    Pop-Location
}
Get-Item "$root\dist\UnlizardX-Setup-$version.exe"
