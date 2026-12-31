$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
# EnumWindows visits top-level windows in Z order, including multiple windows per browser.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class BrowserWindows {
    delegate bool Visitor(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visitor visit, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static List<uint> Owners() {
        var owners = new List<uint>();
        EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
            uint pid;
            if (IsWindowVisible(hwnd) && GetWindowThreadProcessId(hwnd, out pid) != 0)
                owners.Add(pid);
            return true;
        }, IntPtr.Zero);
        return owners;
    }
}
'@
$names = 'msedge','chrome','firefox','brave','vivaldi','opera','arc','zen','chromium'
$browsers = @{}
foreach ($process in Get-Process -Name $names -ErrorAction SilentlyContinue) {
    if ($process.Path) { $browsers[[uint32]$process.Id] = $process.Path }
}
foreach ($owner in [BrowserWindows]::Owners()) {
    $path = $browsers[$owner]
    if (!$path) { continue }
    # Never hand a login URL to an unrelated executable with a browser's filename.
    $exe = [IO.Path]::GetFileName($path)
    foreach ($root in 'HKCU:', 'HKLM:') {
        $key = Get-Item -LiteralPath "$root\Software\Microsoft\Windows\CurrentVersion\App Paths\$exe" -ErrorAction SilentlyContinue
        if ($key -and ([string]$key.GetValue('')).Trim('"') -eq $path) {
            Write-Output $path
            return
        }
    }
}
