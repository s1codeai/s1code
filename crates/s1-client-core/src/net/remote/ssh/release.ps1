$mode = $releases
$key = $applications

function Remove-Key {
  $file = Get-KeyFile
  $lines = @(Get-Content $file -ErrorAction SilentlyContinue)
  if ($lines -ccontains $key) {
    [IO.File]::WriteAllLines($file, [string[]]@($lines | Where-Object { $_ -cne $key }))
  }
}

function Test-UsedElsewhere {
  $ErrorActionPreference = 'Continue'
  $daemon = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\s1code\s1-daemon.exe'),
    (Get-Item "$state\versions\*\s1-daemon.exe" -ErrorAction SilentlyContinue).FullName
  ) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
  if (!$daemon) { return $false }
  $devices = & $daemon --home $root devices list 2>$null
  if ($LASTEXITCODE -ne 0) { return $false }
  if (@($devices | ForEach-Object { ($_ -split "`t")[1] }) -contains 'paired') { return $true }
  $connect = [string](& $daemon --home $root connect status 2>$null)
  $connect -and !$connect.Contains('"tunnel":"unlinked"')
}

try {
  if ($key) { Remove-Key }
  if ($mode -eq 'keep') { Say 'release' 'kept'; exit 0 }
  if (!(Test-Ours)) { Say 'release' 'borrowed'; exit 0 }
  if ($version -and (Get-Content "$root\environment-id") -ne $version) { Fail 'stop' }
  if (Test-UsedElsewhere) { Say 'release' 'borrowed'; exit 0 }
  Stop-Started
  Remove-Item -Recurse -Force "$state\versions" -ErrorAction SilentlyContinue
  Say 'release' 'stopped'
} catch { Fail 'stop' }
finally { $lock.Dispose() }
exit 0
