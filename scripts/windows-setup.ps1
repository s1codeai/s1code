param(
    [Parameter(Mandatory)][string]$Bundle,
    [Parameter(Mandatory)][string]$Version,
    [string]$SigningThumbprint
)
$ErrorActionPreference = "Stop"
$out = Split-Path -Parent $Bundle
$setup = Join-Path $out "s1code-windows-x64-setup.exe"
$archive = Join-Path $out "s1code-$Version-windows-x86_64.zip"

function Set-ReleaseSignature([string]$Path) {
    & $signTool sign /sha1 $SigningThumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $Path
    if ($LASTEXITCODE -ne 0) { throw "Signing failed for $Path" }
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
        $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint) {
        throw "Invalid Authenticode signature or missing timestamp for $Path"
    }
}

if ($SigningThumbprint) {
    if ($SigningThumbprint -notmatch '^[0-9a-f]{40}$') { throw "Invalid signing certificate thumbprint" }
    $signTool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
    if (!$signTool) { throw "Windows SDK SignTool not found" }
    Set-ReleaseSignature "$Bundle\s1code.exe"
    Set-ReleaseSignature "$Bundle\s1-daemon.exe"
} else {
    Write-Warning "Building without Authenticode signing"
}

$compiler = Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"
& $compiler "/DAppVersion=$Version" "/DBundleDir=$Bundle" "/O$out" "$PSScriptRoot\windows-installer.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with exit code $LASTEXITCODE" }
if ($SigningThumbprint) { Set-ReleaseSignature $setup }

# NSH's original ZIP predates the bundled daemon and Authenticode signing.
Compress-Archive -LiteralPath $Bundle -DestinationPath $archive -Force
Write-Output $setup
