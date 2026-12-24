Say 'step' 'check'
$versions = Join-Path $state 'versions'
$asset = 's1-daemon-windows-x64.zip'
function First-Runnable($candidates) {
  $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}

function Install-Daemon($source, $name) {
  Say 'step' 'install'
  New-Item -ItemType Directory -Force -Path $versions | Out-Null
  $work = Join-Path $versions ".new.$([Guid]::NewGuid().ToString('N'))"
  New-Item -ItemType Directory -Path $work | Out-Null
  try {
    try {
      Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 "$source/SHA256SUMS" -OutFile "$work\sums"
    } catch {
      return $null
    }
    try {
      Invoke-WebRequest -UseBasicParsing "$source/$asset" -OutFile "$work\archive.zip"
    } catch {
      Fail 'download'
    }
    $line = Get-Content "$work\sums" | Where-Object { ($_ -split '\s+')[1] -in $asset, "*$asset" } | Select-Object -First 1
    if (-not $line -or (Get-FileHash "$work\archive.zip" -Algorithm SHA256).Hash -ne ($line -split '\s+')[0]) {
      Fail 'checksum'
    }
    $installed = Join-Path $versions $name
    Expand-Archive "$work\archive.zip" "$work\files"
    if (-not (Test-Path "$installed\s1-daemon.exe")) {
      if (Test-Path $installed) { Remove-Item -Recurse -Force $installed }
      Move-Item "$work\files" $installed
    }
    return "$installed\s1-daemon.exe"
  } finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
  }
}

function Answer {
  $ErrorActionPreference = 'Continue'
  if ($purpose -ne 'pair') {
    & $daemon --home $root devices list *> $null
    return ($LASTEXITCODE -eq 0)
  }
  foreach ($options in @('--owner'), @()) {
    $lines = & $daemon --home $root pair @options 2>$null
    if ($LASTEXITCODE -eq 0) { return , @($lines) }
  }
  $null
}

function Test-Outdated {
  $running = Read-State 'version'
  if (!$running -or !(Test-Ours)) { return $false }
  $number = { param($text) [Version]($text -replace '[-+].*$', '') }
  (& $number $running) -lt (& $number $version)
}

function Save-Key {
  $file = Get-KeyFile
  New-Item -ItemType Directory -Force -Path (Split-Path $file) | Out-Null
  if (@(Get-Content $file -ErrorAction SilentlyContinue) -cnotcontains $key) {
    $text = [string](Get-Content $file -Raw -ErrorAction SilentlyContinue)
    if ($text -and !$text.EndsWith("`n")) { $text += "`r`n" }
    [IO.File]::WriteAllText($file, "$text$key`r`n")
  }
  if ($file.StartsWith($env:ProgramData)) {
    icacls $file /inheritance:r /grant '*S-1-5-32-544:F' /grant '*S-1-5-18:F' | Out-Null
  }
  Say 'key' 'saved'
}

function Reserve-Launch {
  $path = Join-Path $root '@daemon-lock@'
  try {
    if ([IO.File]::Exists($path)) { [IO.File]::Open($path,'Open','Read','None').Dispose() }
    $script:launch = [IO.File]::Open((Join-Path $root '@client-lock@'),'OpenOrCreate','ReadWrite','None')
    return $true
  } catch [IO.IOException] { return $false }
}

function Resume-Daemon {
  $id = Get-Content "$state\pid" -ErrorAction SilentlyContinue
  $born = Get-Content "$state\born" -ErrorAction SilentlyContinue
  $until = [DateTime]::UtcNow.AddSeconds(60)
  foreach ($tick in 1..300) {
    $proc = if ($id -and $born) { Get-Process -Id $id -ErrorAction SilentlyContinue }
    if ((!$proc -or $proc.StartTime.ToUniversalTime().Ticks -ne [long]$born) -and (Reserve-Launch)) { return $null }
    $reply = Answer
    if ($reply) { return $reply }
    if ([DateTime]::UtcNow -ge $until) { break }
    Start-Sleep -Milliseconds 200
  }
  Fail 'start'
}

function Start-Daemon {
  Say 'step' 'start'
  Remove-Item "$state\legacy-listener" -ErrorAction SilentlyContinue
  $command = '"{0}" --home "{1}" serve' -f $daemon, $root
  $startup = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{ ShowWindow = [uint16]0 }
  $started = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
    CommandLine = $command; CurrentDirectory = $env:USERPROFILE; ProcessStartupInformation = $startup
  }
  if ($started.ReturnValue -ne 0) { Fail 'start' }
  $child = Get-Process -Id $started.ProcessId -ErrorAction Stop
  $child.StartTime.ToUniversalTime().Ticks | Set-Content "$state\born"
  $started.ProcessId | Set-Content "$state\pid"
  $launcher | Set-Content "$state\launcher"
  $version | Set-Content "$state\version"
  foreach ($attempt in 1..300) {
    $answer = Answer
    if ($answer) {
      return $answer
    }
    if (-not (Get-Process -Id $started.ProcessId -ErrorAction SilentlyContinue)) { Fail 'start' }
    Start-Sleep -Milliseconds 200
  }
  Fail 'start'
}

try {
  if (Test-Outdated) { Stop-Started }
  $onPath = (Get-Command s1-daemon.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
  $daemon = First-Runnable @(
    (Join-Path $env:LOCALAPPDATA 'Programs\s1code\s1-daemon.exe'), $onPath, "$versions\$version\s1-daemon.exe"
  )
  if (-not $daemon) {
    if (-not [Environment]::Is64BitOperatingSystem) { Fail 'platform' }
    $daemon = Install-Daemon "$releases/download/v$version" $version
    if (-not $daemon) { $daemon = First-Runnable (Get-ChildItem "$versions\*\s1-daemon.exe").FullName }
    if (-not $daemon) { $daemon = Install-Daemon "$releases/latest/download" 'latest' }
    if (-not $daemon) { Fail 'download' }
  }
  $grant = Answer
  if (-not $grant) { $grant = Resume-Daemon }
  if (-not $grant) { $grant = Start-Daemon }
  $address = Get-Content "$root\remote-listener" -ErrorAction SilentlyContinue
  if (!$address) {
    if ($purpose -eq 'pair') {
      $address = $grant | Where-Object { $_ -like 'Origin: http://*' } | Select-Object -First 1
      $address = ([string]$address -replace '^Origin: http://','').TrimEnd('/')
      $address | Set-Content "$state\legacy-listener"
    } else { $address = Get-Content "$state\legacy-listener" -ErrorAction SilentlyContinue }
  }
  if ($address) { Say 'listener' $address.Trim() }
  else { Say 'port' (Get-Content "$root\remote-port") }
  Say 'environment' (Get-Content "$root\environment-id")
  if ($key) { Save-Key }
  if ($purpose -eq 'pair') {
    Say 'code' (($grant | Where-Object { $_ -like 'Token: *' } | Select-Object -First 1) -replace '^Token: ', '')
  }
} catch {
  Say 'error' 'start'
} finally {
  if ($script:launch) { $script:launch.Dispose() }
  $lock.Dispose()
}
exit 0
