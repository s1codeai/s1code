param(
    [Parameter(Mandatory = $true)]
    [string]$Directory,
    [Parameter(Mandatory = $true)]
    [string]$App,
    [Parameter(Mandatory = $true)]
    [ValidateSet("query", "stop")]
    [string]$Mode
)

$ErrorActionPreference = "Stop"
$prefix = $Directory.TrimEnd("\") + "\"
$setup = (Get-CimInstance -ClassName Win32_Process -Filter "ProcessId = $PID").ParentProcessId

function Get-Installed {
    @(Get-CimInstance -ClassName Win32_Process | Where-Object {
        $_.ProcessId -ne $setup -and $_.ExecutablePath -and
            $_.ExecutablePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
    })
}

function Wait-Exit([object[]]$Processes, [int]$Seconds) {
    $ids = @($Processes | ForEach-Object { $_.ProcessId })
    if ($ids.Count -gt 0) {
        Wait-Process -Id $ids -Timeout $Seconds -ErrorAction SilentlyContinue
    }
}

$apps = @(Get-Installed | Where-Object { $_.Name -ieq $App })
if ($Mode -eq "query") {
    if ($apps.Count -gt 0) { [Console]::Write("running") } else { [Console]::Write("idle") }
    exit 0
}

foreach ($app in $apps) {
    $process = Get-Process -Id $app.ProcessId -ErrorAction SilentlyContinue
    if ($process) { [void]$process.CloseMainWindow() }
}
Wait-Exit $apps 5

$remaining = Get-Installed
foreach ($process in $remaining) {
    Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
}
Wait-Exit $remaining 10
