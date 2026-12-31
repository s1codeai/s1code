# Runs only on disposable CI machines, where installing a protocol handler is safe.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference = "Stop"
$install = Join-Path $env:RUNNER_TEMP "s1code install"
$unpacked = Join-Path $env:RUNNER_TEMP "s1code update"
$scheme = "HKCU:\Software\Classes\s1code"
if (Test-Path $scheme) { throw "Refusing to replace a registered protocol in a test" }
Expand-Archive -LiteralPath $Archive -DestinationPath $unpacked
$app = Get-Content -Raw -LiteralPath "$unpacked\s1code\nsh\app.json" | ConvertFrom-Json
if ($app.id -cne "dev.s1code.app" -or $app.singleInstance -isnot [bool] -or !$app.singleInstance -or
    $app.schemes -isnot [array] -or $app.schemes -cnotcontains "s1code") {
    throw "Windows app metadata must forward s1code:// links to the running instance"
}
$silent = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")
$result = Start-Process $Setup -ArgumentList ($silent + ('/DIR="' + $install + '"')) -Wait -PassThru
if ($result.ExitCode -ne 0) { throw "Installation failed: $($result.ExitCode)" }
try {
    foreach ($file in "s1code.exe", "s1-daemon.exe", "LICENSE.txt", "THIRD_PARTY_NOTICES.txt", "nsh\app.json", "nsh\assets\nsh-updater.json", "nsh\bundle.nshc") {
        if ((Get-FileHash "$install\$file").Hash -ne (Get-FileHash "$unpacked\s1code\$file").Hash) {
            throw "Installer and update disagree on $file"
        }
    }
    $command = (Get-Item "$scheme\shell\open\command").GetValue("")
    if ($null -eq (Get-Item $scheme).GetValue("URL Protocol") -or $command -ne ('"' + $install + '\s1code.exe" "%1"')) {
        throw "Incorrect s1code URL registration"
    }
} finally {
    $remove = Start-Process "$install\unins000.exe" -ArgumentList $silent -Wait -PassThru
    if ($remove.ExitCode -ne 0 -or (Test-Path "$install\s1code.exe") -or (Test-Path "$install\s1-daemon.exe") -or (Test-Path $scheme)) {
        throw "Uninstall failed: $($remove.ExitCode)"
    }
}
