param(
    [Parameter(Mandatory = $true)]
    [string]$Installer,
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Name = "s1code",
    [string]$Id = "dev.s1code.app"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$dir = Join-Path $env:LOCALAPPDATA "Programs\$Name"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$Id"
$shortcuts = @(
    (Join-Path ([Environment]::GetFolderPath("Programs")) "$Name.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "$Name.lnk")
)
$exe = Join-Path $dir "$Name.exe"
$daemon = Join-Path $dir "s1-daemon.exe"
$uninstaller = Join-Path $dir "Uninstall $Name.exe"

function Invoke-Setup([string]$Path, [string[]]$Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$Path $Arguments exited with $($process.ExitCode)" }
}

function Assert-Installed {
    foreach ($path in @($exe, $daemon, $uninstaller) + $shortcuts) {
        if (-not (Test-Path $path)) { throw "missing $path" }
    }
    $entry = Get-ItemProperty -Path $key
    if ($entry.DisplayVersion -ne $Version) { throw "DisplayVersion is $($entry.DisplayVersion), expected $Version" }
    if ($entry.InstallLocation -ne $dir) { throw "InstallLocation is $($entry.InstallLocation), expected $dir" }
    $shell = New-Object -ComObject Shell.Application
    foreach ($shortcut in $shortcuts) {
        $item = $shell.NameSpace((Split-Path $shortcut)).ParseName((Split-Path $shortcut -Leaf))
        $appId = $item.ExtendedProperty("System.AppUserModel.ID")
        if ($appId -ne $Id) { throw "$shortcut has AppUserModelID '$appId', expected $Id" }
    }
    $reported = (& $daemon --version).Trim()
    if ($reported -ne "s1-daemon $Version") { throw "unexpected daemon version: $reported" }
}

if (Test-Path $dir) { throw "$dir already exists; this test needs a machine without $Name installed" }

Invoke-Setup $Installer @("/S")
Assert-Installed
Write-Output "installed into $dir"

$data = Join-Path ([IO.Path]::GetTempPath()) ("s1i" + [IO.Path]::GetRandomFileName().Substring(0, 6))
New-Item -ItemType Directory -Path $data | Out-Null
try {
    $running = Start-Process -FilePath $daemon -ArgumentList @("--home", $data, "serve") -WindowStyle Hidden -PassThru
    $null = $running.Handle
    if ($running.HasExited) { throw "the installed daemon exited at once with $($running.ExitCode)" }
    Invoke-Setup $Installer @("/S")
    if (-not $running.WaitForExit(10000)) { throw "the upgrade left the running daemon alive" }
    if ($running.ExitCode -ne -1) { throw "the daemon exited with $($running.ExitCode) instead of being stopped by the installer" }
    Assert-Installed
    Write-Output "upgraded over a running daemon"
} finally {
    if ($running -and -not $running.HasExited) { Stop-Process -Id $running.Id -Force }
    Remove-Item -Path $data -Recurse -Force -ErrorAction SilentlyContinue
}

Invoke-Setup $uninstaller @("/S", "_?=$dir")
foreach ($path in @($exe, $daemon) + $shortcuts) {
    if (Test-Path $path) { throw "the uninstaller left $path" }
}
if (Test-Path $key) { throw "the uninstaller left $key" }
Remove-Item -Path $dir -Recurse -Force
Write-Output "uninstalled"
