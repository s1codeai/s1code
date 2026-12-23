# The second argument is the expected environment ID for a release.
try {
  if ((Get-Content "$state\launcher" -ErrorAction SilentlyContinue) -cne $launcher) { exit 0 }
  if ($version -and (Get-Content "$root\environment-id") -ne $version) { exit 0 }
  $id = [int](Get-Content "$state\pid")
  $child = Get-Process -Id $id -ErrorAction SilentlyContinue
  if ($child -and $child.StartTime.ToUniversalTime().Ticks -eq [long](Get-Content "$state\born")) {
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $id"
    if (!$process.CommandLine.EndsWith(('s1-daemon.exe" --home "{0}" serve' -f $root))) { Fail 'stop' }
    $child.Kill()
    if (!$child.WaitForExit(2000)) { Fail 'stop' }
  }
  Remove-Item "$state\pid", "$state\launcher", "$state\born"
} catch { Fail 'stop' }
finally { $lock.Dispose() }
exit 0
