param(
    [switch]$WithFake,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

function New-Icon([string]$Png, [string]$Ico) {
    Add-Type -AssemblyName System.Drawing
    $source = [Drawing.Image]::FromFile($Png)
    $images = [Collections.Generic.List[byte[]]]::new()
    $sizes = @(16, 20, 24, 32, 40, 48, 64, 256)
    try {
        foreach ($size in $sizes) {
            $bitmap = [Drawing.Bitmap]::new($size, $size)
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
            $graphics.DrawImage($source, 0, 0, $size, $size)
            $graphics.Dispose()
            $stream = [IO.MemoryStream]::new()
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            $bitmap.Dispose()
            $images.Add($stream.ToArray())
        }
    } finally {
        $source.Dispose()
    }
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($Ico))
    try {
        $writer.Write([UInt16]0)
        $writer.Write([UInt16]1)
        $writer.Write([UInt16]$sizes.Count)
        $offset = 6 + 16 * $sizes.Count
        for ($i = 0; $i -lt $sizes.Count; $i++) {
            $writer.Write([byte]($sizes[$i] % 256))
            $writer.Write([byte]($sizes[$i] % 256))
            $writer.Write([UInt16]0)
            $writer.Write([UInt16]1)
            $writer.Write([UInt16]32)
            $writer.Write([UInt32]$images[$i].Length)
            $writer.Write([UInt32]$offset)
            $offset += $images[$i].Length
        }
        foreach ($image in $images) { $writer.Write($image) }
    } finally {
        $writer.Dispose()
    }
}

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
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "unexpected version $version" }
$fileVersion = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
$manifest = Get-Content -Raw -Path (Join-Path $root "app\nsh.json") | ConvertFrom-Json
$appIcon = Join-Path $root (Join-Path "app" $manifest.icon)
$scheme = @($manifest.schemes)[0]
if (-not $scheme) { throw "app/nsh.json names no URL scheme" }
$makensis = Get-Command makensis -ErrorAction SilentlyContinue
$makensis = if ($makensis) { $makensis.Source } else { Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe" }
if (-not (Test-Path $makensis)) { throw "makensis not found; install NSIS 3 (choco install nsis)" }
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

    $icon = Join-Path $stage "installer.ico"
    New-Icon -Png $appIcon -Ico $icon

    $installer = Join-Path $out "$slug-windows-$arch-setup.exe"
    if (Test-Path $installer) {
        Remove-Item -Path $installer -Force
    }
    $nsisArgs = @(
        "/V2", "/WX", "/INPUTCHARSET", "UTF8",
        "/DAPP_NAME=$name",
        "/DAPP_ID=$id",
        "/DAPP_VERSION=$version",
        "/DVI_VERSION=$fileVersion",
        "/DURL_SCHEME=$scheme",
        "/DSOURCE_DIR=$finalDir",
        "/DICON=$icon",
        "/DPROCESSES_SCRIPT=$(Join-Path $PSScriptRoot "windows\processes.ps1")",
        "/DOUT_FILE=$installer",
        (Join-Path $PSScriptRoot "windows\installer.nsi")
    )
    & $makensis @nsisArgs
    if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }

    Write-Output $installer
} finally {
    if (Test-Path $stage) {
        Remove-Item -Path $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
