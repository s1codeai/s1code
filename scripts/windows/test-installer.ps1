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
$exe = Join-Path $dir "$Name.exe"
$daemon = Join-Path $dir "s1-daemon.exe"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "$Name.lnk"
$silent = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")

function Invoke-Setup([string]$Path, [string[]]$Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$Path $Arguments exited with $($process.ExitCode)" }
}

function Get-Entry {
    Get-ChildItem -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall" |
        ForEach-Object { Get-ItemProperty -Path $_.PSPath } |
        Where-Object { $_.DisplayName -eq $Name }
}

function Assert-Installed {
    foreach ($path in @($exe, $daemon, $shortcut)) {
        if (-not (Test-Path $path)) { throw "missing $path" }
    }
    $entry = @(Get-Entry)
    if ($entry.Count -ne 1) { throw "expected one Apps & features entry named $Name, found $($entry.Count)" }
    if ($entry[0].DisplayVersion -ne $Version) { throw "DisplayVersion is $($entry[0].DisplayVersion), expected $Version" }
    if ($entry[0].InstallLocation.TrimEnd("\") -ne $dir) { throw "InstallLocation is $($entry[0].InstallLocation), expected $dir" }
    $shell = New-Object -ComObject Shell.Application
    $item = $shell.NameSpace((Split-Path $shortcut)).ParseName((Split-Path $shortcut -Leaf))
    $appId = $item.ExtendedProperty("System.AppUserModel.ID")
    if ($appId -ne $Id) { throw "$shortcut has AppUserModelID '$appId', expected $Id" }
    $reported = (& $daemon --version).Trim()
    if ($reported -ne "s1-daemon $Version") { throw "unexpected daemon version: $reported" }
}

if (Test-Path $dir) { throw "$dir already exists; this test needs a machine without $Name installed" }

Invoke-Setup $Installer $silent
Assert-Installed
Write-Output "installed into $dir"

$data = Join-Path ([IO.Path]::GetTempPath()) ("s1i" + [IO.Path]::GetRandomFileName().Substring(0, 6))
New-Item -ItemType Directory -Path $data | Out-Null
try {
    $running = Start-Process -FilePath $daemon -ArgumentList @("--home", $data, "serve") -WindowStyle Hidden -PassThru
    $null = $running.Handle
    if ($running.HasExited) { throw "the installed daemon exited at once with $($running.ExitCode)" }
    Invoke-Setup $Installer $silent
    if (-not $running.WaitForExit(10000)) { throw "the upgrade left the running daemon alive" }
    Assert-Installed
    Write-Output "upgraded over a running daemon"
} finally {
    if ($running -and -not $running.HasExited) { Stop-Process -Id $running.Id -Force }
    Remove-Item -Path $data -Recurse -Force -ErrorAction SilentlyContinue
}

$uninstaller = Get-ChildItem -Path $dir -Filter "unins*.exe" | Select-Object -First 1
if (-not $uninstaller) { throw "no uninstaller in $dir" }
Invoke-Setup $uninstaller.FullName $silent
$copies = @(Get-CimInstance -ClassName Win32_Process | Where-Object { $_.Name -like "_iu*.tmp" })
if ($copies.Count -gt 0) { Wait-Process -Id ($copies | ForEach-Object { $_.ProcessId }) -Timeout 60 }
foreach ($path in @($exe, $daemon, $shortcut)) {
    if (Test-Path $path) { throw "the uninstaller left $path" }
}
if (@(Get-Entry).Count -ne 0) { throw "the uninstaller left the Apps & features entry" }
Remove-Item -Path $dir -Recurse -Force -ErrorAction SilentlyContinue
Write-Output "uninstalled"
