<#
Exercise the installed Windows GUI binary as a real stdio client would. Run only
on an unsigned/signed verification runner or a fresh test account, never in the
signing job. The desktop stays in onboarding, with capture and MCP access off.
#>
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
$Executable = (Get-Item -LiteralPath $Executable).FullName
$library = Join-Path $env:APPDATA 'com.spillerstech.tuldmi'
if ($env:TULDMI_SIGN_CI -eq '1' -or (Test-Path -LiteralPath $library) -or (Get-Process -Name tuldmi -ErrorAction SilentlyContinue)) {
    throw 'MCP installation tests require a fresh, unprivileged Windows test account.'
}

# Process.MainWindowHandle can be cached. Check visible windows owned by the
# process directly, including pop-ups, while the real desktop stays running.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class McpTestWindows {
    private delegate bool Visitor(IntPtr window, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr arg);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr window, int command);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, System.Text.StringBuilder text, int max);

    public static bool Visible(int processId) {
        bool visible = false;
        if (!EnumWindows((window, arg) => {
            GetWindowThreadProcessId(window, out uint owner);
            if (owner == processId && IsWindowVisible(window)) {
                var title = new System.Text.StringBuilder(256);
                var type = new System.Text.StringBuilder(256);
                GetWindowText(window, title, 256);
                GetClassName(window, type, 256);
                Console.WriteLine("Window: " + window + " " + title + " / " + type);
                visible = true;
            }
            return true;
        }, IntPtr.Zero)) throw new InvalidOperationException("Could not enumerate windows");
        return visible;
    }
}
'@

function Get-MicrophoneUse {
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged\' + $Executable.Replace('\', '#')
    if (Test-Path -LiteralPath $key) {
        $entry = Get-ItemProperty -LiteralPath $key
        return "$($entry.LastUsedTimeStart)/$($entry.LastUsedTimeStop)"
    }
    return 'no record'
}

function Read-Reply($Process, [int]$Id) {
    $read = $Process.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(15000) -or -not $read.Result) { throw "Missing MCP response $Id" }
    $reply = $read.Result | ConvertFrom-Json
    if ($reply.jsonrpc -ne '2.0' -or $reply.id -ne $Id -or $reply.error) { throw "Invalid MCP response $Id" }
    return $reply.result
}

function Test-ConnectionOverPipes {
    $config = New-Object System.Diagnostics.ProcessStartInfo
    $config.FileName = $Executable
    $config.Arguments = 'mcp'
    $config.UseShellExecute = $false
    $config.RedirectStandardInput = $true
    $config.RedirectStandardOutput = $true
    $config.RedirectStandardError = $true
    $child = [System.Diagnostics.Process]::Start($config)
    try {
        $stderr = $child.StandardError.ReadToEndAsync()
        $writer = $child.StandardInput
        $writer.AutoFlush = $true
        $writer.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}')
        $hello = Read-Reply $child 1
        if ($hello.serverInfo.name -ne 'tuldmi' -or $hello.serverInfo.version -ne $Version) { throw 'Incorrect MCP identity' }
        $writer.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
        $writer.WriteLine('{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}')
        $listing = Read-Reply $child 2
        if ($listing.tools.Count -ne 1 -or $listing.tools[0].name -ne 'get_status') { throw 'MCP should be off' }
        $writer.WriteLine('{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search","arguments":{"query":"never-log-this-fixture"}}}')
        $result = Read-Reply $child 3
        if ($result.isError -ne $true) { throw 'Unconsented search succeeded' }
        $child.Refresh()
        if ($child.HasExited -or [McpTestWindows]::Visible($child.Id)) { throw 'Unexpected GUI or early exit in MCP mode' }
        $writer.Close()
        if (-not $child.WaitForExit(10000) -or $child.ExitCode -ne 0) { throw 'MCP did not exit cleanly at EOF' }
        if ($child.StandardOutput.ReadToEnd().Length -ne 0) { throw 'Non-protocol stdout from MCP' }
        if (-not $stderr.Wait(5000) -or $stderr.Result -match 'never-log-this-fixture') { throw 'Invalid MCP audit log' }
    } finally {
        if (-not $child.HasExited) { $child.Kill() }
        $child.Dispose()
    }
}

$before = Get-MicrophoneUse
Test-ConnectionOverPipes
if (Test-Path -LiteralPath $library) { throw 'Headless startup created desktop state' }
if ((Get-MicrophoneUse) -ne $before) { throw 'Microphone use during standalone MCP' }
$pause = Start-Process -FilePath $Executable -ArgumentList '--pause' -PassThru
if (-not $pause.WaitForExit(15000) -or $pause.ExitCode -ne 3) { throw 'Unexpected --pause behavior without desktop' }
Write-Host 'Installed MCP passed standalone stdio, disabled access, quiet stdout, EOF and --pause.'

$desktop = Start-Process -FilePath $Executable -PassThru
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    do {
        Start-Sleep -Milliseconds 400
        $desktop.Refresh()
        if ($desktop.HasExited) { throw "Desktop exited with $($desktop.ExitCode)" }
        $ready = $false
        if (Test-Path -LiteralPath "$library\logs") {
            $ready = Get-ChildItem -LiteralPath "$library\logs" -File -Filter 'tuldmi.log*' |
                Select-String -SimpleMatch 'tuldMi ready' -Quiet
        }
    } until (($ready -and $desktop.MainWindowHandle -ne [IntPtr]::Zero) -or [DateTime]::UtcNow -gt $deadline)
    if (-not $ready -or -not [McpTestWindows]::Visible($desktop.Id)) { throw 'Desktop did not initialize a window' }
    # Hide the window without closing the desktop. An accidental single-instance
    # handoff would make that window visible again.
    Write-Host "Main handle $($desktop.MainWindowHandle)"
    [void][McpTestWindows]::ShowWindowAsync($desktop.MainWindowHandle, 0)
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 1000
        if ($desktop.HasExited) { throw 'Desktop exited while hiding' }
        $visible = [McpTestWindows]::Visible($desktop.Id)
    } until (-not $visible -or [DateTime]::UtcNow -gt $deadline)
    if ($visible) { throw 'Desktop did not hide' }
    $before = Get-MicrophoneUse
    Test-ConnectionOverPipes
    Start-Sleep -Milliseconds 500
    $desktop.Refresh()
    if ($desktop.HasExited -or [McpTestWindows]::Visible($desktop.Id)) { throw 'MCP interrupted the running desktop' }
    if ((Get-MicrophoneUse) -ne $before) { throw 'Microphone use during concurrent MCP' }
    Write-Host 'Installed MCP passed with the same desktop process hidden. No new microphone usage recorded by Windows.'
} finally {
    # This process was created here on a fresh account and never completed onboarding.
    if (-not $desktop.HasExited) { $desktop.Kill() }
    $desktop.Dispose()
}
