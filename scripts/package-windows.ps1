param(
    [switch]$WithFake,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root

$flavor = if ($WithFake) { "demo" } else { "production" }
$name = if ($WithFake) { "s1code Demo" } else { "s1code" }
$id = if ($WithFake) { "dev.s1code.app.demo" } else { "dev.s1code.app" }
$slug = if ($WithFake) { "s1code-demo" } else { "s1code" }
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }

$version = if ($env:S1_APP_VERSION) { $env:S1_APP_VERSION } elseif ($env:S1_DAEMON_VERSION) { $env:S1_DAEMON_VERSION } else {
    $versionMatch = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"$' | Select-Object -First 1
    if (-not $versionMatch) { throw "failed to parse version from Cargo.toml" }
    $versionMatch.Matches[0].Groups[1].Value
}
$iscc = @(
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source,
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw "ISCC.exe not found: install Inno Setup 6 (winget install JRSoftware.InnoSetup)" }
$buildNum = if ($env:S1_APP_BUILD) { $env:S1_APP_BUILD } else { "1" }

$out = if ($OutDir) { $OutDir } else { Join-Path $root "target\windows" }
$build = Join-Path $out $flavor
New-Item -ItemType Directory -Force -Path $out | Out-Null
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
        $packageArgs += @("--name", $name, "--id", $id)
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

    Copy-Item -Path $daemonExe -Destination (Join-Path $bundleDir "s1-daemon.exe") -Force

    $finalDir = Join-Path $out $name
    if (Test-Path $finalDir) {
        Remove-Item -Path $finalDir -Recurse -Force
    }
    Copy-Item -Path $bundleDir -Destination $finalDir -Recurse -Force

    $script = Get-ChildItem -Path $stage -Filter "*.iss" -Recurse -File | Select-Object -First 1
    if (-not $script) { throw "nsh package wrote no Inno Setup script under $stage" }
    $installerName = "$slug-windows-$arch-setup"
    $installer = Join-Path $out "$installerName.exe"
    if (Test-Path $installer) {
        Remove-Item -Path $installer -Force
    }
    & $iscc /Q "/O$out" "/F$installerName" $script.FullName
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
    if (-not (Test-Path $installer)) { throw "ISCC wrote no $installer" }

    Write-Output $installer
} finally {
    if (Test-Path $stage) {
        Remove-Item -Path $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
