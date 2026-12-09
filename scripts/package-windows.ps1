param(
    [switch]$WithFake,
    [string]$WebDir = "",
    [string]$OutDir = "",
    [string]$SignCert = "",
    [ValidateSet("zip", "msix")]
    [string]$Format = "zip"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root

$flavor = if ($WithFake) { "demo" } else { "production" }
$name = if ($WithFake) { "s1code Demo" } else { "s1code" }
$slug = if ($WithFake) { "s1code-demo" } else { "s1code" }
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "aarch64" } else { "x86_64" }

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

    $packageArgs = @("package", "app", "--out", $stage, "--target", "windows")
    if ($WithFake) {
        $packageArgs += @("--name", $name, "--id", "dev.s1code.app.demo")
    }
    if ($Format -eq "msix") {
        $packageArgs += @("--format", "msix")
    }
    if ($SignCert) {
        $packageArgs += @("--sign", $SignCert)
    }

    $prevTargetDir = $env:CARGO_TARGET_DIR
    $prevFlavor = $env:S1_PACKAGE_FLAVOR
    $prevWinPkg = $env:S1_WINDOWS_PACKAGE
    try {
        $env:CARGO_TARGET_DIR = $build
        $env:S1_PACKAGE_FLAVOR = $flavor
        $env:S1_WINDOWS_PACKAGE = $flavor
        & nsh @packageArgs
        if ($LASTEXITCODE -ne 0) { throw "nsh package windows failed with exit code $LASTEXITCODE" }
    } finally {
        $env:CARGO_TARGET_DIR = $prevTargetDir
        $env:S1_PACKAGE_FLAVOR = $prevFlavor
        $env:S1_WINDOWS_PACKAGE = $prevWinPkg
    }

    $exeItem = Get-ChildItem -Path $stage -Filter "$name.exe" -Recurse -File | Select-Object -First 1
    if (-not $exeItem) { throw "packaged $name.exe not found under $stage" }
    $bundleDir = $exeItem.Directory.FullName

    Copy-Item -Path $daemonExe -Destination (Join-Path $bundleDir "s1-daemon.exe") -Force

    $webDest = Join-Path $bundleDir "web"
    if (Test-Path $webDest) {
        Remove-Item -Path $webDest -Recurse -Force
    }
    if ($WebDir) {
        if (-not (Test-Path (Join-Path $WebDir "index.html"))) {
            throw "WebDir missing index.html: $WebDir"
        }
        Copy-Item -Path $WebDir -Destination $webDest -Recurse -Force
    } else {
        $siteStage = Join-Path $stage "site"
        New-Item -ItemType Directory -Force -Path $siteStage | Out-Null
        $prevTargetDir2 = $env:CARGO_TARGET_DIR
        try {
            $env:CARGO_TARGET_DIR = $build
            & nsh package app --target web --out $siteStage
            if ($LASTEXITCODE -ne 0) { throw "nsh package web failed with exit code $LASTEXITCODE" }
        } finally {
            $env:CARGO_TARGET_DIR = $prevTargetDir2
        }
        Move-Item -Path (Join-Path $siteStage "s1code") -Destination $webDest
    }

    $finalDir = Join-Path $out $name
    if (Test-Path $finalDir) {
        Remove-Item -Path $finalDir -Recurse -Force
    }
    Copy-Item -Path $bundleDir -Destination $finalDir -Recurse -Force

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
