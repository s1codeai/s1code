param($launcher, $version, $releases, $applications, $purpose, $key)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = if ($env:S1_HOME) { $env:S1_HOME } else { Join-Path $env:USERPROFILE '.s1code' }
$state = Join-Path $root 'ssh'

function Say($key, $value) { [Console]::Out.WriteLine("s1-attach $key $value") }
function Fail($reason) { Say 'error' $reason; exit 0 }
function Read-State($name) { Get-Content "$state\$name" -ErrorAction SilentlyContinue }
function Test-Ours { (Read-State 'launcher') -ceq $launcher }

function Stop-Started {
  $id = [int](Read-State 'pid')
  $child = if ($id) { Get-Process -Id $id -ErrorAction SilentlyContinue }
  if ($child) {
    if ($child.StartTime.ToUniversalTime().Ticks -ne [long](Read-State 'born')) { Fail 'stop' }
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $id"
    if (!$process.CommandLine.EndsWith(('s1-daemon.exe" --home "{0}" serve' -f $root))) { Fail 'stop' }
    $child.Kill()
    if (!$child.WaitForExit(5000)) { Fail 'stop' }
  }
  Remove-Item "$state\pid", "$state\launcher", "$state\born", "$state\version" -ErrorAction SilentlyContinue
}

function Get-KeyFile {
  $user = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
  if ($user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    return Join-Path $env:ProgramData 'ssh\administrators_authorized_keys'
  }
  Join-Path $env:USERPROFILE '.ssh\authorized_keys'
}

New-Item -ItemType Directory -Force -Path $state | Out-Null
$deadline = [DateTime]::UtcNow.AddSeconds(360)
while (!$lock) {
  try { $lock = [IO.File]::Open("$state\launch.lock",'OpenOrCreate','ReadWrite','None') }
  catch [IO.IOException] {
    if ([DateTime]::UtcNow -ge $deadline) { Fail 'lock' }
    Start-Sleep -Milliseconds 200
  }
}
