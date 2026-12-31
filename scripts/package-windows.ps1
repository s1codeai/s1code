param(
    [switch]$WithFake,
    [string]$OutDir = "",
    [string]$SignCert = "",
    [string]$SigningThumbprint = "",
    [ValidateSet("zip", "msix", "setup", "exe", "bundle")]
    [string]$Format = "zip"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
if ($Format -eq "exe") { $Format = "setup" }
if ($SigningThumbprint -and $Format -ne "setup") { throw "Use -Format exe with -SigningThumbprint" }
if ($SignCert -and $Format -ne "msix") { throw "Use -SignCert for MSIX or -SigningThumbprint for EXE" }
if ($WithFake -and $Format -eq "msix") { throw "The demo cannot be an MSIX: its manifest would declare the s1code:// scheme from app/nsh.json and take the production app's links" }

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root

$flavor = if ($WithFake) { "demo" } else { "production" }
$name = if ($WithFake) { "s1code Demo" } else { "s1code" }
$slug = if ($WithFake) { "s1code-demo" } else { "s1code" }
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }

$versionMatch = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"$' | Select-Object -First 1
if (-not $versionMatch) { throw "failed to parse version from Cargo.toml" }
$version = $versionMatch.Matches[0].Groups[1].Value
if ($env:S1_DAEMON_VERSION) { $version = $env:S1_DAEMON_VERSION }
$buildNum = if ($env:S1_APP_BUILD) { $env:S1_APP_BUILD } else { "1" }

$out = if ($OutDir) { $OutDir } else { Join-Path $root "target\windows" }
$out = (New-Item -ItemType Directory -Force -Path $out).FullName
$build = Join-Path $out $flavor
$stage = Join-Path $out (".package." + [IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Force -Path $stage | Out-Null

try {
    $daemonArgs = @("build", "--locked", "--release", "-p", "s1-daemon", "--bin", "s1-daemon", "--target-dir", $build, "--no-default-features")
    if ($WithFake) {
        $daemonArgs += @("--features", "fake-agent")
    }
    & cargo @daemonArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build s1-daemon failed with exit code $LASTEXITCODE" }

    $daemonExe = Join-Path $build "release\s1-daemon.exe"
    if (-not (Test-Path $daemonExe)) { throw "missing built daemon at $daemonExe" }

    if (-not $WithFake) {
        $daemonBytes = [IO.File]::ReadAllBytes($daemonExe)
        $daemonAscii = [Text.Encoding]::ASCII.GetString($daemonBytes)
        if ($daemonAscii.Contains("S1_FAKE_AGENT_UPDATE_EXIT_CODE")) {
            throw "the production daemon must not contain the Fake driver"
        }
    }

    $packageArgs = @("package", "app", "--out", $stage, "--target", "windows", "--app-version", $version, "--build", $buildNum)
    if ($WithFake) {
        $packageArgs += @("--name", $name, "--id", "dev.s1code.app.demo")
    }
    if ($Format -eq "msix") {
        $packageArgs += @("--format", "msix")
    }
    if ($SignCert) {
        $packageArgs += @("--sign", $SignCert)
    }

    $prevEnv = @{
        CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR
        CARGO_PROFILE_RELEASE_LTO = $env:CARGO_PROFILE_RELEASE_LTO
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS
        CARGO_PROFILE_RELEASE_STRIP = $env:CARGO_PROFILE_RELEASE_STRIP
        S1_PACKAGE_FLAVOR = $env:S1_PACKAGE_FLAVOR
        S1_WINDOWS_PACKAGE = $env:S1_WINDOWS_PACKAGE
    }
    try {
        $env:CARGO_TARGET_DIR = $build
        if (-not $env:CARGO_PROFILE_RELEASE_LTO) {
            $env:CARGO_PROFILE_RELEASE_LTO = "fat"
        }
        if (-not $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS) {
            $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "1"
        }
        $env:CARGO_PROFILE_RELEASE_STRIP = "true"
        $env:S1_PACKAGE_FLAVOR = $flavor
        $env:S1_WINDOWS_PACKAGE = $flavor
        & nsh @packageArgs
        if ($LASTEXITCODE -ne 0) { throw "nsh package windows failed with exit code $LASTEXITCODE" }
    } finally {
        foreach ($entry in $prevEnv.GetEnumerator()) {
            if ($null -eq $entry.Value) {
                Remove-Item "Env:$($entry.Key)" -ErrorAction SilentlyContinue
            } else {
                Set-Item "Env:$($entry.Key)" -Value $entry.Value
            }
        }
    }

    $exeItem = Get-ChildItem -Path $stage -Filter "$name.exe" -Recurse -File | Select-Object -First 1
    if (-not $exeItem) { throw "packaged $name.exe not found under $stage" }
    $bundleDir = $exeItem.Directory.FullName
    if ($WithFake) {
        $appJson = Join-Path $bundleDir "nsh\app.json"
        $app = Get-Content -LiteralPath $appJson -Raw -Encoding UTF8 | ConvertFrom-Json
        $app.PSObject.Properties.Remove("schemes")
        [IO.File]::WriteAllText($appJson, ($app | ConvertTo-Json -Depth 100 -Compress))
    }

    Copy-Item -Path $daemonExe -Destination (Join-Path $bundleDir "s1-daemon.exe") -Force

    Copy-Item -LiteralPath "$root\LICENSE" -Destination "$bundleDir\LICENSE.txt" -Force
    Copy-Item -LiteralPath "$root\THIRD_PARTY_NOTICES.md" -Destination "$bundleDir\THIRD_PARTY_NOTICES.txt" -Force
    $finalDir = Join-Path $out $name
    if (Test-Path $finalDir) {
        Remove-Item -Path $finalDir -Recurse -Force
    }
    Copy-Item -Path $bundleDir -Destination $finalDir -Recurse -Force

    if ($Format -in "setup", "bundle") {
        if ($WithFake -or $arch -ne "x64") { throw "Setup requires a production x64 build" }
        if ($Format -eq "bundle") { return }
        & "$PSScriptRoot\windows-setup.ps1" -Bundle $finalDir -Version $version -SigningThumbprint $SigningThumbprint
        return
    }

    $archive = Join-Path $out "$slug-windows-$arch.zip"
    if (Test-Path $archive) {
        Remove-Item -Path $archive -Force
    }
    Compress-Archive -Path $finalDir -DestinationPath $archive -Force

    if ($Format -eq "msix") {
        $msix = Get-ChildItem -Path $stage -Filter "*.msix" -Recurse -File | Select-Object -First 1
        if ($msix) {
            Copy-Item -Path $msix.FullName -Destination (Join-Path $out "$slug-windows-$arch.msix") -Force
        }
    }

    Write-Output $archive
} finally {
    if (Test-Path $stage) {
        Remove-Item -Path $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
