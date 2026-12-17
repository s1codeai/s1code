param([Parameter(Mandatory)][string]$Bundle)
$ErrorActionPreference = "Stop"

# NSH 0.9.0 omits schemes from the app.json that the Windows runner reads before starting JS.
$source = Get-Content -LiteralPath "$PSScriptRoot\..\app\nsh.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$path = Join-Path $Bundle "nsh\app.json"
$app = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
if ($app.id -cne $source.id) { throw "Unexpected Windows application ID in $path" }
$app | Add-Member -NotePropertyName schemes -NotePropertyValue $source.schemes -Force
$app | Add-Member -NotePropertyName singleInstance -NotePropertyValue $source.singleInstance -Force
# Windows PowerShell's UTF8 encoding adds a BOM that serde_json rejects.
[IO.File]::WriteAllText($path, ($app | ConvertTo-Json -Depth 100 -Compress))
