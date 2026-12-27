<#
.SYNOPSIS
Verify Authenticode files or check a packaged release on a fresh Windows runner.

.DESCRIPTION
-Install executes the installer and helper binaries. Run it on a disposable runner
without signing credentials. NSIS and its uninstaller may be 32-bit even though
the application and speaker worker must be x64.
#>
[CmdletBinding(DefaultParameterSetName = 'Files')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Files')][string[]]$Files,
    [Parameter(ParameterSetName = 'Files')][switch]$RequireX64,
    [Parameter(Mandatory, ParameterSetName = 'Installer')][string]$Installer,
    [Parameter(ParameterSetName = 'Installer')][switch]$Install,
    [switch]$Unsigned,
    [string]$ExpectedSubject = $env:TULDMI_SIGN_EXPECTED_SUBJECT
)
$ErrorActionPreference = 'Stop'

function Assert-WindowsBinary([string]$Path, [bool]$X64) {
    if ($X64) {
        $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
        try {
            if ($reader.ReadUInt16() -ne 0x5a4d) { throw "Missing DOS signature in $Path" }
            [void]$reader.BaseStream.Seek(0x3c, [IO.SeekOrigin]::Begin)
            $header = $reader.ReadUInt32()
            [void]$reader.BaseStream.Seek($header, [IO.SeekOrigin]::Begin)
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
                throw "$Path is not an x64 PE executable"
            }
        } finally { $reader.Dispose() }
    }

    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    Write-Host ("{0}: {1} | {2} | timestamp: {3}" -f (Split-Path $Path -Leaf), $sig.Status, $sig.SignerCertificate.Subject, [bool]$sig.TimeStamperCertificate)
    if ($Unsigned) {
        if ($sig.Status -ne 'NotSigned') { throw "Unexpected signature on $Path" }
        return
    }
    if ($sig.Status -ne 'Valid' -or $sig.SignatureType -ne 'Authenticode' -or -not $sig.TimeStamperCertificate) {
        throw "$Path needs a valid, timestamped Authenticode signature"
    }
    if ($ExpectedSubject) {
        # Accept an exact distinguished name or a single exact CN. Never match a
        # substring of a different publisher's name or of an organization field.
        $subject = $sig.SignerCertificate.Subject
        if ($ExpectedSubject -match '^CN=[^,\r\n]+$') {
            $fields = $sig.SignerCertificate.SubjectName.Decode('UseNewLines') -split '\r?\n'
            $names = @($fields -match '^CN=')
            if ($names.Count -ne 1) { throw "Ambiguous publisher for $Path" }
            $subject = $names[0]
        }
        if ($subject -cne $ExpectedSubject) { throw "Unexpected publisher for $Path" }
    }
}

if (-not $Unsigned -and ($env:TULDMI_SIGN_CI -eq '1' -or $Installer) -and [string]::IsNullOrWhiteSpace($ExpectedSubject)) {
    throw 'Set TULDMI_SIGN_EXPECTED_SUBJECT to the expected signing certificate subject or CN.'
}
if ($PSCmdlet.ParameterSetName -eq 'Files') {
    foreach ($file in $Files) { Assert-WindowsBinary (Get-Item -LiteralPath $file).FullName $RequireX64.IsPresent }
    return
}

$Installer = (Get-Item -LiteralPath $Installer).FullName
$hash = (Get-FileHash -LiteralPath $Installer -Algorithm SHA256).Hash
$checksum = (Get-Content -LiteralPath "$Installer.sha256" -Raw).TrimEnd()
if ($checksum -ne "$hash  $(Split-Path $Installer -Leaf)") { throw 'Installer checksum or filename mismatch' }
Assert-WindowsBinary $Installer $false
if (-not $Install) { return }
if ($env:TULDMI_SIGN_CI -eq '1') { throw 'Run installation checks on a separate, unprivileged runner.' }
$directory = Join-Path $env:LOCALAPPDATA 'tuldMi'
if (Test-Path -LiteralPath $directory) { throw 'Use a clean Windows account without an existing tuldMi installation.' }
$process = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru -Wait
if ($process.ExitCode -ne 0) { throw "Installer exited $($process.ExitCode)" }
Assert-WindowsBinary (Join-Path $directory 'uninstall.exe') $false
foreach ($binary in @('tuldmi.exe', 'tuldmi-speakers.exe')) {
    Assert-WindowsBinary (Join-Path $directory $binary) $true
}
$version = (Get-Content -LiteralPath "$PSScriptRoot/../package.json" -Raw | ConvertFrom-Json).version
$actual = & (Join-Path $directory 'tuldmi-speakers.exe') --version
if ($LASTEXITCODE -ne 0 -or $actual -ne "tuldmi-speakers $version") { throw 'Speaker worker version check failed' }
if (Test-Path -LiteralPath (Join-Path $directory 'tuldmi-mcp.exe')) { throw 'Obsolete MCP helper installed' }
& "$PSScriptRoot/verify-windows-mcp.ps1" -Executable (Join-Path $directory 'tuldmi.exe') -Version $version
