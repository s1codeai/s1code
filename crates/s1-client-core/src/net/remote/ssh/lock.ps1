param($launcher, $version, $releases, $applications, $purpose)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = if ($env:S1_HOME) { $env:S1_HOME } else { Join-Path $env:USERPROFILE '.s1code' }
$state = Join-Path $root 'ssh'

function Say($key, $value) { [Console]::Out.WriteLine("s1-attach $key $value") }
function Fail($reason) { Say 'error' $reason; exit 0 }


New-Item -ItemType Directory -Force -Path $state | Out-Null
$deadline = [DateTime]::UtcNow.AddSeconds(360)
while (!$lock) {
  try { $lock = [IO.File]::Open("$state\launch.lock",'OpenOrCreate','ReadWrite','None') }
  catch [IO.IOException] {
    if ([DateTime]::UtcNow -ge $deadline) { Fail 'lock' }
    Start-Sleep -Milliseconds 200
  }
}
