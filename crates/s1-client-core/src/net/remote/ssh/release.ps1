try {
  if ((Get-Content "$state\launcher" -ErrorAction SilentlyContinue) -cne $launcher) { Say 'release' 'borrowed'; exit 0 }
  if ($version -and (Get-Content "$root\environment-id") -ne $version) { Fail 'stop' }
  $id = [int](Get-Content "$state\pid")
  $child = Get-Process -Id $id -ErrorAction SilentlyContinue
  if ($child) {
    if ($child.StartTime.ToUniversalTime().Ticks -ne [long](Get-Content "$state\born")) { Fail 'stop' }
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $id"
    if (!$process.CommandLine.EndsWith(('s1-daemon.exe" --home "{0}" serve' -f $root))) { Fail 'stop' }
    $child.Kill()
    if (!$child.WaitForExit(2000)) { Fail 'stop' }
  }
  Remove-Item "$state\pid", "$state\launcher", "$state\born"
  Say 'release' 'stopped'
} catch { Fail 'stop' }
finally { $lock.Dispose() }
exit 0
